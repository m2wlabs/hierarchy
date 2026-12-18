//! Sandboxed, cancellable project terminal. Commands always run with
//! `cwd = project.repo_path`, a scrubbed environment, a timeout guard, streamed
//! `terminal.output` events and an audit row per run/kill.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::oneshot;

use crate::Hub;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::hooks::secrets;
use crate::ids::{ProjectId, WorkspaceId};

pub const DEFAULT_TERMINAL_TIMEOUT_SECONDS: u64 = 120;

static RUNNING: LazyLock<Mutex<HashMap<String, oneshot::Sender<()>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct TerminalRunResult {
    pub run_id: String,
    pub exit_code: Option<i32>,
    pub duration_ms: i64,
    pub killed: bool,
    pub timed_out: bool,
}

#[derive(Debug, Clone)]
pub struct TerminalOutputChunk {
    pub run_id: String,
    pub stream: String,
    pub text: String,
    pub done: bool,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<i64>,
    pub killed: bool,
    pub timed_out: bool,
}

fn chunk_json(chunk: &TerminalOutputChunk) -> serde_json::Value {
    json!({
        "run_id": chunk.run_id,
        "stream": chunk.stream,
        "text": chunk.text,
        "done": chunk.done,
        "exit_code": chunk.exit_code,
        "duration_ms": chunk.duration_ms,
        "killed": chunk.killed,
        "timed_out": chunk.timed_out,
    })
}

fn build_shell_command(shell: &str, raw: &str) -> HubResult<Command> {
    match shell {
        "pwsh" | "powershell" => {
            #[cfg(windows)]
            let mut command = Command::new("powershell.exe");
            #[cfg(not(windows))]
            let mut command = Command::new("pwsh");
            command.args(["-NoProfile", "-NonInteractive", "-Command", raw]);
            Ok(command)
        }
        "cmd" => {
            let mut command = Command::new("cmd.exe");
            command.args(["/C", raw]);
            Ok(command)
        }
        "bash" => {
            let mut command = Command::new("bash");
            command.args(["-lc", raw]);
            Ok(command)
        }
        "bun" => {
            let mut command = Command::new("bun");
            command.args(["-e", raw]);
            Ok(command)
        }
        other => Err(HubError::InvalidInput {
            field: Some("shell".into()),
            message: format!("unsupported shell '{other}'; use pwsh, powershell, cmd, bash or bun"),
        }),
    }
}

fn scrub_environment(command: &mut Command) {
    const ALLOW: &[&str] = &[
        "PATH",
        "SystemRoot",
        "windir",
        "COMSPEC",
        "PATHEXT",
        "HOME",
        "USERPROFILE",
        "TEMP",
        "TMP",
        "SHELL",
        "LANG",
        "TERM",
        "PSModulePath",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
        "APPDATA",
        "NUMBER_OF_PROCESSORS",
        "OS",
    ];
    command.env_clear();
    for key in ALLOW {
        if let Ok(value) = std::env::var(key) {
            command.env(key, value);
        }
    }
}

async fn pump<R: AsyncRead + Unpin>(
    reader: Option<R>,
    stream: &'static str,
    hub: std::sync::Arc<Hub>,
    run_id: String,
    workspace_id: Option<WorkspaceId>,
    project_id: ProjectId,
) {
    let Some(mut reader) = reader else {
        return;
    };
    let mut buffer = [0u8; 4096];
    loop {
        match reader.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                let text = String::from_utf8_lossy(&buffer[..read]);
                let redacted = secrets::redact(&text);
                if redacted.is_empty() {
                    continue;
                }
                let ts = hub.clock().now_ms();
                let chunk = TerminalOutputChunk {
                    run_id: run_id.clone(),
                    stream: stream.to_string(),
                    text: redacted,
                    done: false,
                    exit_code: None,
                    duration_ms: None,
                    killed: false,
                    timed_out: false,
                };
                let mut event = HubEvent::new(
                    ts,
                    "terminal.output",
                    EntityRef::new("terminal", run_id.clone()),
                    chunk_json(&chunk),
                )
                .project(project_id.to_string());
                if let Some(ws) = workspace_id {
                    event = event.workspace(ws.to_string());
                }
                hub.events().publish(event);
            }
        }
    }
}

async fn kill_process_tree(child: &mut tokio::process::Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    let _ = child.kill().await;
}

pub async fn terminal_run(
    hub: std::sync::Arc<Hub>,
    project_id: ProjectId,
    shell: String,
    command: String,
) -> HubResult<TerminalRunResult> {
    terminal_run_with_timeout(
        hub,
        project_id,
        shell,
        command,
        Duration::from_secs(DEFAULT_TERMINAL_TIMEOUT_SECONDS),
    )
    .await
}

pub async fn terminal_run_with_timeout(
    hub: std::sync::Arc<Hub>,
    project_id: ProjectId,
    shell: String,
    command: String,
    timeout: Duration,
) -> HubResult<TerminalRunResult> {
    let shell = shell.trim().to_lowercase();
    let raw_command = command.trim().to_string();
    if raw_command.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("command".into()),
            message: "terminal command must not be empty".into(),
        });
    }
    // Validate the shell before spawning anything.
    let mut child_command = build_shell_command(&shell, &raw_command)?;

    let (repo_path, workspace_id) = crate::blocking(hub.clone(), move |hub| {
        let row: Option<(Option<String>, String)> = hub.db().read(|conn| {
            Ok(conn
                .query_row(
                    "SELECT repo_path, workspace_id FROM projects WHERE id = ?1",
                    [project_id.to_string()],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .ok())
        })?;
        let Some((repo_path, workspace_id)) = row else {
            return Err(HubError::ProjectNotFound {
                id: project_id.to_string(),
            });
        };
        let repo_path = repo_path.ok_or_else(|| HubError::InvalidInput {
            field: Some("project_id".into()),
            message: "project has no repository path".into(),
        })?;
        if !std::path::Path::new(&repo_path).is_dir() {
            return Err(HubError::InvalidInput {
                field: Some("project_id".into()),
                message: "project repository folder does not exist".into(),
            });
        }
        Ok((repo_path, workspace_id.parse::<WorkspaceId>().ok()))
    })
    .await?;

    let run_id = uuid::Uuid::now_v7().to_string();
    let started = Instant::now();
    let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
    RUNNING.lock().unwrap().insert(run_id.clone(), cancel_tx);

    child_command
        .current_dir(&repo_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    scrub_environment(&mut child_command);
    #[cfg(windows)]
    {
        child_command.creation_flags(0x0800_0000);
    }

    let mut child = match child_command.spawn() {
        Ok(child) => child,
        Err(err) => {
            RUNNING.lock().unwrap().remove(&run_id);
            return Err(HubError::InvalidInput {
                field: Some("command".into()),
                message: format!("failed to start terminal command: {err}"),
            });
        }
    };
    // Tell the UI the run id immediately so Stop can kill a silent command.
    let started_chunk = TerminalOutputChunk {
        run_id: run_id.clone(),
        stream: "meta".into(),
        text: String::new(),
        done: false,
        exit_code: None,
        duration_ms: None,
        killed: false,
        timed_out: false,
    };
    let mut started_event = HubEvent::new(
        hub.clock().now_ms(),
        "terminal.output",
        EntityRef::new("terminal", run_id.clone()),
        chunk_json(&started_chunk),
    )
    .project(project_id.to_string());
    if let Some(ws) = workspace_id {
        started_event = started_event.workspace(ws.to_string());
    }
    hub.events().publish(started_event);

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_task = tokio::spawn(pump(
        stdout,
        "stdout",
        hub.clone(),
        run_id.clone(),
        workspace_id,
        project_id,
    ));
    let stderr_task = tokio::spawn(pump(
        stderr,
        "stderr",
        hub.clone(),
        run_id.clone(),
        workspace_id,
        project_id,
    ));

    let mut cancel_rx = cancel_rx;
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);
    let mut killed = false;
    let mut timed_out = false;
    let status = tokio::select! {
        status = child.wait() => status,
        _ = &mut cancel_rx => {
            killed = true;
            kill_process_tree(&mut child).await;
            child.wait().await
        }
        _ = &mut deadline => {
            killed = true;
            timed_out = true;
            kill_process_tree(&mut child).await;
            child.wait().await
        }
    };
    RUNNING.lock().unwrap().remove(&run_id);
    let _ = stdout_task.await;
    let _ = stderr_task.await;
    let exit_code = status.ok().and_then(|status| status.code());
    let duration_ms = started.elapsed().as_millis().min(i64::MAX as u128) as i64;

    let result = TerminalRunResult {
        run_id: run_id.clone(),
        exit_code,
        duration_ms,
        killed,
        timed_out,
    };
    let done_chunk = TerminalOutputChunk {
        run_id: run_id.clone(),
        stream: "meta".into(),
        text: String::new(),
        done: true,
        exit_code,
        duration_ms: Some(duration_ms),
        killed,
        timed_out,
    };
    let ts = hub.clock().now_ms();
    let mut event = HubEvent::new(
        ts,
        "terminal.output",
        EntityRef::new("terminal", run_id.clone()),
        chunk_json(&done_chunk),
    )
    .project(project_id.to_string());
    if let Some(ws) = workspace_id {
        event = event.workspace(ws.to_string());
    }
    hub.events().publish(event);

    let audit_command = secrets::redact(&raw_command);
    let audit_run_id = run_id.clone();
    let audit_shell = shell.clone();
    crate::blocking(hub, move |hub| {
        hub.db().write(|tx| {
            let mut entry = AuditEntry::new(ts, ActorType::Human, "terminal.run", "terminal")
                .entity_id(&audit_run_id)
                .project(project_id)
                .payload(json!({
                    "run_id": audit_run_id,
                    "project_id": project_id.to_string(),
                    "shell": audit_shell,
                    "command": audit_command,
                    "exit_code": exit_code,
                    "duration_ms": duration_ms,
                    "killed": killed,
                    "timed_out": timed_out,
                }));
            if let Some(ws) = workspace_id {
                entry = entry.workspace(ws);
            }
            audit::append(tx, entry)?;
            Ok(())
        })
    })
    .await?;
    Ok(result)
}

/// Request cancellation of a running terminal command. Returns true when the
/// run id was found and signalled.
pub fn terminal_kill(hub: &Hub, run_id: &str) -> HubResult<bool> {
    let sender = RUNNING.lock().unwrap().remove(run_id);
    let found = if let Some(sender) = sender {
        let _ = sender.send(());
        true
    } else {
        false
    };
    if found {
        let now = hub.clock().now_ms();
        hub.db().write(|tx| {
            audit::append(
                tx,
                AuditEntry::new(now, ActorType::Human, "terminal.killed", "terminal")
                    .entity_id(run_id)
                    .payload(json!({ "run_id": run_id })),
            )?;
            Ok(())
        })?;
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::FakeClock;
    use crate::db::Db;
    use crate::project::{self, NewProject};
    use crate::security::{MemoryStore, Secret};
    use crate::workspace::{self, CreateWorkspace};
    use std::sync::Arc;

    fn setup_hub() -> (tempfile::TempDir, tempfile::TempDir, Arc<Hub>, ProjectId) {
        let data = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        for args in [
            vec!["init", "-q", "-b", "main"],
            vec![
                "-c",
                "user.email=t@example.com",
                "-c",
                "user.name=T",
                "commit",
                "--allow-empty",
                "-m",
                "init",
            ],
        ] {
            let out = std::process::Command::new("git")
                .current_dir(repo.path())
                .args(&args)
                .output()
                .unwrap();
            assert!(out.status.success());
        }
        let db = Db::open_in_memory(&Secret::new([51u8; 32])).unwrap();
        db.migrate(1_000).unwrap();
        let hub = Arc::new(Hub::new(
            db,
            Arc::new(FakeClock::new(10_000)),
            Box::new(MemoryStore::new()),
            data.path().to_path_buf(),
        ));
        let ws = workspace::create(
            &hub,
            CreateWorkspace {
                name: "ws".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let project = project::create(
            &hub,
            NewProject {
                workspace_id: ws.id,
                name: "proj".into(),
                repo_path: repo.path().to_string_lossy().into_owned(),
                base_branch: None,
            },
        )
        .unwrap();
        (data, repo, hub, project.id)
    }

    #[tokio::test]
    async fn runs_in_project_repo_cwd_and_audits() {
        let (_data, repo, hub, project_id) = setup_hub();
        #[cfg(windows)]
        let (shell, command) = ("cmd", "cd");
        #[cfg(not(windows))]
        let (shell, command) = ("bash", "pwd");
        let mut rx = hub.events().subscribe();
        let result = terminal_run(hub.clone(), project_id, shell.into(), command.into())
            .await
            .unwrap();
        assert_eq!(result.exit_code, Some(0));
        assert!(!result.killed);

        let mut output = String::new();
        let mut saw_done = false;
        while let Ok(event) = rx.try_recv() {
            if event.kind == "terminal.output" {
                let text = event.data["text"].as_str().unwrap_or_default().to_string();
                output.push_str(&text);
                if event.data["done"] == true {
                    saw_done = true;
                }
            }
        }
        assert!(saw_done, "expected a done terminal.output event");
        let expected = std::fs::canonicalize(repo.path()).unwrap();
        let got = std::fs::canonicalize(output.trim()).unwrap();
        assert_eq!(
            got, expected,
            "terminal must run in the project repo folder"
        );

        let audit_count: i64 = hub
            .db()
            .read(|conn| {
                Ok(conn.query_row(
                    "SELECT count(*) FROM audit_log WHERE action = 'terminal.run'",
                    [],
                    |row| row.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(audit_count, 1);
    }

    #[tokio::test]
    async fn kill_and_timeout_stop_running_commands() {
        let (_data, _repo, hub, project_id) = setup_hub();
        #[cfg(windows)]
        let (shell, command) = ("cmd", "ping -n 10 127.0.0.1");
        #[cfg(not(windows))]
        let (shell, command) = ("bash", "sleep 10");
        let mut rx = hub.events().subscribe();
        let hub_task = hub.clone();
        let run = tokio::spawn(async move {
            terminal_run_with_timeout(
                hub_task,
                project_id,
                shell.into(),
                command.into(),
                Duration::from_secs(30),
            )
            .await
        });
        // Wait for the first output chunk to learn the run id.
        let run_id = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let event = rx.recv().await.unwrap();
                if event.kind == "terminal.output"
                    && let Some(run_id) = event.data["run_id"].as_str()
                {
                    return run_id.to_string();
                }
            }
        })
        .await
        .unwrap();
        assert!(terminal_kill(&hub, &run_id).unwrap());
        let result = run.await.unwrap().unwrap();
        assert!(result.killed);
        assert!(!result.timed_out);

        // Timeout guard kills a long command on its own.
        #[cfg(windows)]
        let (shell2, command2) = ("cmd", "ping -n 10 127.0.0.1");
        #[cfg(not(windows))]
        let (shell2, command2) = ("bash", "sleep 10");
        let timed = terminal_run_with_timeout(
            hub.clone(),
            project_id,
            shell2.into(),
            command2.into(),
            Duration::from_millis(250),
        )
        .await
        .unwrap();
        assert!(timed.killed);
        assert!(timed.timed_out);
    }

    #[tokio::test]
    async fn rejects_unknown_shell_and_empty_command() {
        let (_data, _repo, hub, project_id) = setup_hub();
        let err = terminal_run(hub.clone(), project_id, "fish".into(), "ls".into())
            .await
            .unwrap_err();
        assert_eq!(err.code(), "input.invalid");
        let err = terminal_run(hub, project_id, "cmd".into(), "   ".into())
            .await
            .unwrap_err();
        assert_eq!(err.code(), "input.invalid");
    }
}
