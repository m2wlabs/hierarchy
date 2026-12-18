//! Merge gate: approved task branches merge into the integration branch from
//! the dedicated integration worktree. The user's checkout is never involved.

use std::path::{Path, PathBuf};

use serde_json::json;

use crate::Hub;
use crate::actor::Actor;
use crate::error::{HubError, HubResult};
use crate::git;
use crate::git::worktree;
use crate::ids::{ProjectId, TaskId};
use crate::settings::{self, Scope};
use crate::state::{EventInput, TaskEvent};
use crate::task::{Task, repo as task_repo};

/// Context handed to pre-merge checks.
pub struct MergeContext<'a> {
    pub hub: &'a Hub,
    pub task: &'a Task,
    pub integration_worktree: &'a Path,
}

/// A pre-merge check. Phase 2 ships the clean-worktree check; Phase 3 can add
/// test runs and hooks without touching the merge code.
pub trait MergeCheck: Send + Sync {
    fn name(&self) -> &'static str;
    fn check(&self, context: &MergeContext<'_>) -> HubResult<()>;
}

/// The integration worktree must have no uncommitted changes.
pub struct IntegrationClean;

impl MergeCheck for IntegrationClean {
    fn name(&self) -> &'static str {
        "integration_clean"
    }

    fn check(&self, context: &MergeContext<'_>) -> HubResult<()> {
        let status = git::run(context.integration_worktree, &["status", "--porcelain"])?;
        if !status.stdout.is_empty() {
            return Err(HubError::MergeFailed {
                reason: "the integration worktree has uncommitted changes".into(),
            });
        }
        Ok(())
    }
}

/// Re-run blocking hooks on the final diff before merging.
pub struct HookMergeCheck;

impl MergeCheck for HookMergeCheck {
    fn name(&self) -> &'static str {
        "hooks"
    }

    fn check(&self, context: &MergeContext<'_>) -> HubResult<()> {
        let evidence = context
            .hub
            .db()
            .read(|conn| crate::evidence::store::latest_for_task(conn, context.task.id))?;
        let diff = crate::evidence::diff::task_diff_data(context.hub, context.task)?;
        let mut blocked_findings = Vec::new();
        for boundary in [
            crate::hooks::HookBoundary::BeforeComplete,
            crate::hooks::HookBoundary::BeforeReview,
        ] {
            let report = crate::hooks::evaluate_hooks(
                context.hub,
                &crate::hooks::EvaluationInput {
                    task: context.task,
                    attempt_id: None,
                    boundary,
                    diff: diff.as_ref(),
                    evidence: &evidence,
                },
                false,
            )?;
            if report.blocked {
                blocked_findings.extend(report.findings);
            }
        }
        if !blocked_findings.is_empty() {
            let message = blocked_findings
                .first()
                .map(|finding| finding.message.clone())
                .unwrap_or_else(|| "a hook blocked the merge".into());
            return Err(HubError::HookBlocked {
                task_id: context.task.id.to_string(),
                findings: blocked_findings,
                message,
            });
        }
        Ok(())
    }
}

pub const VERIFY_COMMAND_KEY: &str = "project.verify_command";
pub const VERIFY_TIMEOUT_KEY: &str = "project.verify_command_timeout_seconds";
pub const DEFAULT_VERIFY_TIMEOUT_SECONDS: u64 = 120;

/// Optional human-configured verify command (P3-8): argv-only, no shell,
/// timeout, scrubbed environment, runs in the task worktree before merge.
pub struct VerifyCommandCheck;

impl MergeCheck for VerifyCommandCheck {
    fn name(&self) -> &'static str {
        "verify_command"
    }

    fn check(&self, context: &MergeContext<'_>) -> HubResult<()> {
        let project_id = context
            .hub
            .db()
            .read(|conn| task_repo::project_of_task(conn, context.task.id))?
            .map(|(id, _)| id)
            .ok_or_else(|| HubError::MergeFailed {
                reason: "task has no project".into(),
            })?;
        let (argv, timeout_seconds) = context.hub.db().read(|conn| {
            let argv: Option<Vec<String>> = match settings::get_in_conn(
                conn,
                Scope::Project,
                Some(&project_id.to_string()),
                VERIFY_COMMAND_KEY,
            )? {
                None | Some(serde_json::Value::Null) => None,
                Some(serde_json::Value::Array(items)) => {
                    let mut argv = Vec::new();
                    for item in items {
                        let Some(part) = item.as_str() else {
                            return Err(HubError::InvalidInput {
                                field: Some(VERIFY_COMMAND_KEY.into()),
                                message: "verify command must be an argv list of strings".into(),
                            });
                        };
                        argv.push(part.to_string());
                    }
                    Some(argv)
                }
                Some(_) => {
                    return Err(HubError::InvalidInput {
                        field: Some(VERIFY_COMMAND_KEY.into()),
                        message: "verify command must be an argv list of strings".into(),
                    });
                }
            };
            let timeout = match settings::get_in_conn(
                conn,
                Scope::Project,
                Some(&project_id.to_string()),
                VERIFY_TIMEOUT_KEY,
            )? {
                Some(serde_json::Value::Number(number)) => number
                    .as_u64()
                    .unwrap_or(DEFAULT_VERIFY_TIMEOUT_SECONDS)
                    .clamp(1, 3_600),
                _ => DEFAULT_VERIFY_TIMEOUT_SECONDS,
            };
            Ok((argv, timeout))
        })?;
        let Some(argv) = argv else {
            return Ok(());
        };
        if argv.is_empty() || argv[0].trim().is_empty() {
            return Err(HubError::InvalidInput {
                field: Some(VERIFY_COMMAND_KEY.into()),
                message: "verify command argv must not be empty".into(),
            });
        }
        let worktree = context
            .task
            .worktree_path
            .as_deref()
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
            .ok_or_else(|| HubError::MergeCheckFailed {
                reason: "task has no worktree to run the verify command in".into(),
            })?;
        run_verify_command(&argv, &worktree, timeout_seconds)
    }
}

fn run_verify_command(argv: &[String], worktree: &Path, timeout_seconds: u64) -> HubResult<()> {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let mut command = Command::new(&argv[0]);
    command
        .args(&argv[1..])
        .current_dir(worktree)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Scrubbed environment: only the minimal variables needed to find tools.
    command.env_clear();
    for key in [
        "PATH",
        "HOME",
        "USERPROFILE",
        "SystemRoot",
        "WINDIR",
        "TMP",
        "TEMP",
        "TMPDIR",
        "LANG",
        "LC_ALL",
        "PATHEXT",
        "COMSPEC",
    ] {
        if let Ok(value) = std::env::var(key) {
            command.env(key, value);
        }
    }
    let mut child = command.spawn().map_err(|err| HubError::MergeCheckFailed {
        reason: format!("verify command '{}' could not start: {err}", argv[0]),
    })?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = Vec::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = Vec::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + Duration::from_secs(timeout_seconds);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_reader.join();
                    let _ = stderr_reader.join();
                    return Err(HubError::MergeCheckFailed {
                        reason: format!("verify command timed out after {timeout_seconds}s"),
                    });
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(err) => {
                let _ = child.kill();
                return Err(HubError::MergeCheckFailed {
                    reason: format!("verify command wait failed: {err}"),
                });
            }
        }
    };
    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();
    if !status.success() {
        let tail = |bytes: &[u8]| -> String {
            let text = String::from_utf8_lossy(bytes);
            let trimmed: String = text
                .chars()
                .rev()
                .take(800)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            trimmed.trim().to_string()
        };
        return Err(HubError::MergeCheckFailed {
            reason: format!(
                "verify command exited with {}: {}",
                status
                    .code()
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "signal".into()),
                if tail(&stderr).is_empty() {
                    tail(&stdout)
                } else {
                    tail(&stderr)
                }
            ),
        });
    }
    Ok(())
}

/// Phase 4 Track C: always hard-block merge when live edges or changed paths
/// violate the locked Architecture Plan.
pub struct ArchitectureDriftCheck;

impl MergeCheck for ArchitectureDriftCheck {
    fn name(&self) -> &'static str {
        "architecture_drift"
    }

    fn check(&self, context: &MergeContext<'_>) -> HubResult<()> {
        let project_id = context
            .hub
            .db()
            .read(|conn| task_repo::project_of_task(conn, context.task.id))?
            .map(|(id, _)| id)
            .ok_or_else(|| HubError::MergeFailed {
                reason: "task has no project".into(),
            })?;
        let paths = context.task.touches_paths();
        crate::graph::drift::ensure_merge_allowed(context.hub, project_id, context.task.id, &paths)
    }
}

/// Checks run before every merge.
pub fn default_checks() -> Vec<Box<dyn MergeCheck>> {
    vec![
        Box::new(IntegrationClean),
        Box::new(HookMergeCheck),
        Box::new(VerifyCommandCheck),
        Box::new(ArchitectureDriftCheck),
    ]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeOutcome {
    pub merged: bool,
    pub merge_commit: Option<String>,
    pub changed_files: Vec<String>,
    pub conflict_files: Vec<String>,
    pub message: String,
}

/// Perform the git merge for an approved task. Does not change task state.
pub fn merge_task(hub: &Hub, task_id: TaskId) -> HubResult<MergeOutcome> {
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    if !matches!(
        task.merge_status,
        crate::task::MergeStatus::Pending | crate::task::MergeStatus::Failed
    ) {
        return Err(HubError::MergeFailed {
            reason: format!(
                "task is not waiting for a merge (merge status: {})",
                task.merge_status.as_str()
            ),
        });
    }
    let branch = task
        .branch_name
        .clone()
        .ok_or_else(|| HubError::MergeFailed {
            reason: "task has no branch; start it first".into(),
        })?;
    let project_id = hub
        .db()
        .read(|conn| task_repo::project_of_task(conn, task_id))?
        .map(|(id, _)| id)
        .ok_or_else(|| HubError::ProjectNotFound {
            id: "unknown".into(),
        })?;
    let project = crate::project::get(hub, project_id)?;
    // A paused project does not merge: approved tasks wait, and resuming the
    // project retries their merges.
    if project.status == crate::project::ProjectStatus::Paused {
        return Err(HubError::ProjectPaused {
            project_id: project_id.to_string(),
        });
    }
    let repo = PathBuf::from(
        project
            .repo_path
            .clone()
            .ok_or_else(|| HubError::MergeFailed {
                reason: "project has no repository".into(),
            })?,
    );

    let integration = worktree::project_init_integration(hub, project_id)?;
    let integration_worktree = PathBuf::from(&integration.worktree_path);

    for check in default_checks() {
        check.check(&MergeContext {
            hub,
            task: &task,
            integration_worktree: &integration_worktree,
        })?;
        tracing::debug!(check = check.name(), task = %task_id, "merge pre-check passed");
    }

    let hooks_dir = git::hooks_bypass_dir(hub.data_dir())?;
    worktree::with_repo_lock(&repo, || {
        let before = git::run_checked(&integration_worktree, &["rev-parse", "HEAD"])?.stdout;

        // Crash idempotency: if the task branch is already part of the
        // integration history (the process died between `git merge` and the
        // `merge_ok` transition), report the existing merge instead of
        // re-merging and recording the unchanged HEAD as the merge commit.
        let ancestor = git::run(
            &integration_worktree,
            &["merge-base", "--is-ancestor", &branch, "HEAD"],
        )?;
        if ancestor.success() {
            let (merge_commit, changed) =
                match existing_merge_commit(&integration_worktree, &branch)? {
                    Some(commit) => {
                        let changed = git::run_checked(
                            &integration_worktree,
                            &["diff", "--name-status", &format!("{commit}^1..{commit}")],
                        )?
                        .stdout;
                        (commit, changed)
                    }
                    None => {
                        let base = task.base_commit.clone().unwrap_or_else(|| branch.clone());
                        let changed = git::run_checked(
                            &integration_worktree,
                            &["diff", "--name-status", &format!("{base}..{branch}")],
                        )?
                        .stdout;
                        (
                            git::run_checked(&integration_worktree, &["rev-parse", &branch])?
                                .stdout,
                            changed,
                        )
                    }
                };
            return Ok(MergeOutcome {
                merged: true,
                merge_commit: Some(merge_commit),
                changed_files: changed.lines().map(str::to_string).collect(),
                conflict_files: vec![],
                message: "already merged".into(),
            });
        }

        // Hub-authored merge commits use a fixed identity and ignore the
        // user's signing and hook configuration; never touch user config.
        let merge = git::run_hub_authored(
            &integration_worktree,
            &hooks_dir,
            &["merge", "--no-ff", "--no-edit", "--no-verify", &branch],
        )?;

        if merge.success() {
            let after = git::run_checked(&integration_worktree, &["rev-parse", "HEAD"])?.stdout;
            let changed = git::run_checked(
                &integration_worktree,
                &["diff", "--name-status", &format!("{before}..{after}")],
            )?
            .stdout;
            Ok(MergeOutcome {
                merged: true,
                merge_commit: Some(after),
                changed_files: changed.lines().map(str::to_string).collect(),
                conflict_files: vec![],
                message: "merged".into(),
            })
        } else {
            let conflicts: Vec<String> = git::run(
                &integration_worktree,
                &["diff", "--name-only", "--diff-filter=U"],
            )
            .map(|output| output.stdout.lines().map(str::to_string).collect())
            .unwrap_or_default();
            let _ = git::run(&integration_worktree, &["merge", "--abort"]);
            // A failure without conflicts is not a conflict: surface it as a
            // merge failure so it is persisted and can be retried.
            if conflicts.is_empty() && !merge.stderr.contains("CONFLICT") {
                return Err(HubError::MergeFailed {
                    reason: if merge.stderr.is_empty() {
                        "merge failed".into()
                    } else {
                        merge.stderr
                    },
                });
            }
            Ok(MergeOutcome {
                merged: false,
                merge_commit: None,
                changed_files: vec![],
                conflict_files: conflicts,
                message: if merge.stderr.is_empty() {
                    "merge failed".into()
                } else {
                    merge.stderr
                },
            })
        }
    })
}

/// The merge commit that first brought `branch` into the integration history.
fn existing_merge_commit(worktree: &Path, branch: &str) -> HubResult<Option<String>> {
    let range = format!("{branch}..HEAD");
    let merges = git::run_checked(
        worktree,
        &[
            "rev-list",
            "--merges",
            "--reverse",
            "--ancestry-path",
            &range,
        ],
    )?
    .stdout;
    Ok(merges
        .lines()
        .next()
        .filter(|line| !line.is_empty())
        .map(str::to_string))
}

/// Merge an approved task and apply the resulting state transition.
///
/// On success the task is `merged` and (by default) its worktree is removed;
/// on conflict it returns to `in_progress` for a rebase and re-review.
pub fn merge_approved_task(hub: &Hub, task_id: TaskId) -> HubResult<MergeOutcome> {
    let outcome = match merge_task(hub, task_id) {
        Ok(outcome) => outcome,
        Err(err) => {
            // Pre-merge check failures send the task back to `in_progress` so
            // the worker can fix the issue and re-submit.
            if matches!(
                err,
                HubError::MergeCheckFailed { .. } | HubError::HookBlocked { .. }
            ) && let Ok(Some(task)) = hub.db().read(|conn| task_repo::get(conn, task_id))
                && task.state == crate::state::TaskState::Approved
            {
                let reason = err.to_string();
                if let Err(apply_err) = hub.apply_event(
                    task_id,
                    TaskEvent::MergeCheckFailed,
                    &Actor::system(),
                    EventInput {
                        reason: Some(reason),
                        ..Default::default()
                    },
                ) {
                    tracing::warn!(task = %task_id, error = %apply_err, "merge check failure transition failed");
                }
                return Err(err);
            }
            // Persist the failure so the UI can show it and recovery/retry can
            // pick it up. Only approved tasks waiting for a merge are marked;
            // a paused project is a deferral, not a failure.
            if !matches!(err, HubError::ProjectPaused { .. })
                && let Ok(Some(task)) = hub.db().read(|conn| task_repo::get(conn, task_id))
                && task.state == crate::state::TaskState::Approved
                && matches!(
                    task.merge_status,
                    crate::task::MergeStatus::Pending | crate::task::MergeStatus::Failed
                )
            {
                record_merge_failure(hub, task_id, &err)?;
            }
            return Err(err);
        }
    };
    let system = Actor::system();

    if outcome.merged {
        hub.apply_event(
            task_id,
            TaskEvent::MergeOk,
            &system,
            EventInput {
                merge_commit: outcome.merge_commit.clone(),
                changed_files: outcome.changed_files.clone(),
                ..Default::default()
            },
        )?;
        // C3: auto-track merged files in the live codebase map. This never
        // fails the merge; unmapped files are gated at phase close.
        if let Err(err) = crate::graph::sync::sync_merged_task(hub, task_id, &outcome.changed_files)
        {
            tracing::warn!(task = %task_id, error = %err, "live map auto-sync failed");
        }

        let task = hub.db().read(|conn| task_repo::get(conn, task_id))?;
        if let Some(task) = task
            && auto_cleanup(hub, &task)
            && let Err(err) = worktree::worktree_remove(hub, task_id)
        {
            tracing::warn!(task = %task_id, error = %err, "worktree cleanup failed");
        }
    } else {
        hub.apply_event(
            task_id,
            TaskEvent::MergeConflict,
            &system,
            EventInput {
                reason: Some("merge_conflict".into()),
                ..Default::default()
            },
        )?;
    }

    Ok(outcome)
}

/// Persist a failed merge attempt: `merge_status = 'failed'`, the reason in
/// `merge_error`, an audit row and a `task.merge_failed` event.
pub fn record_merge_failure(hub: &Hub, task_id: TaskId, err: &HubError) -> HubResult<()> {
    let now = hub.clock().now_ms();
    let reason = err.to_string();
    let project_id = hub.db().write(|tx| {
        let project_id = task_repo::project_of_task(tx, task_id)?.map(|(id, _)| id);
        tx.execute(
            "UPDATE tasks SET merge_status = 'failed', merge_error = ?2, updated_at = ?3
             WHERE id = ?1 AND state = 'approved' AND merge_status IN ('pending', 'failed')",
            rusqlite::params![task_id.to_string(), reason, now],
        )?;
        let mut entry = crate::audit::AuditEntry::new(
            now,
            crate::audit::ActorType::System,
            "task.merge_failed",
            "task",
        )
        .entity_id(task_id.to_string())
        .payload(json!({ "code": err.code(), "reason": reason }));
        if let Some(project_id) = project_id {
            entry = entry.project(project_id);
        }
        crate::audit::append(tx, entry)?;
        Ok(project_id)
    })?;
    let mut event = crate::events::HubEvent::new(
        now,
        "task.merge_failed",
        crate::events::EntityRef::new("task", task_id.to_string()),
        json!({ "code": err.code(), "reason": reason }),
    );
    if let Some(project_id) = project_id {
        event = event.project(project_id.to_string());
    }
    hub.events().publish(event);
    Ok(())
}

/// Retry the merge of an approved task whose merge is pending or failed.
/// Human-only; startup recovery calls [`merge_approved_task`] directly.
pub fn merge_retry(hub: &Hub, task_id: TaskId, actor: &Actor) -> HubResult<MergeOutcome> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "retry merge".into(),
            actor: actor.kind.as_str().into(),
        });
    }
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    if task.state != crate::state::TaskState::Approved
        || !matches!(
            task.merge_status,
            crate::task::MergeStatus::Pending | crate::task::MergeStatus::Failed
        )
    {
        return Err(HubError::MergeFailed {
            reason: format!(
                "task is not waiting for a merge (state: {}, merge status: {})",
                task.state.as_str(),
                task.merge_status.as_str()
            ),
        });
    }
    merge_approved_task(hub, task_id)
}

/// Retry every approved task whose merge is pending or failed, optionally
/// limited to one project. Returns the task ids that were attempted; failures
/// are logged and recorded again by `merge_approved_task`.
pub fn retry_pending_merges(hub: &Hub, project_id: Option<ProjectId>) -> Vec<String> {
    let pending: Vec<String> = hub
        .db()
        .read(|conn| {
            let sql = "SELECT t.id FROM tasks t
                 JOIN phases ph ON ph.id = t.phase_id
                 JOIN stages s ON s.id = ph.stage_id
                 JOIN plan_versions pv ON pv.id = s.plan_version_id
                 WHERE t.state = 'approved' AND t.merge_status IN ('pending', 'failed')
                   AND t.branch_name IS NOT NULL
                   AND (?1 IS NULL OR pv.project_id = ?1)
                 ORDER BY t.updated_at, t.id";
            let mut stmt = conn.prepare(sql)?;
            let rows = stmt
                .query_map([project_id.map(|id| id.to_string())], |row| {
                    row.get::<_, String>(0)
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .unwrap_or_default();
    let mut retried = Vec::new();
    for raw in pending {
        let Ok(task_id) = raw.parse::<TaskId>() else {
            continue;
        };
        match merge_approved_task(hub, task_id) {
            Ok(outcome) => {
                tracing::info!(task = %task_id, merged = outcome.merged, "retried pending merge");
            }
            Err(err) => {
                tracing::warn!(task = %task_id, error = %err, "pending merge retry failed");
            }
        }
        retried.push(task_id.to_string());
    }
    retried
}

/// Whether to remove the task worktree after a successful merge.
pub fn auto_cleanup(hub: &Hub, task: &Task) -> bool {
    let project_id = hub
        .db()
        .read(|conn| task_repo::project_of_task(conn, task.id))
        .ok()
        .flatten()
        .map(|(id, _)| id);
    let workspace_id =
        project_id.and_then(|id| crate::project::get(hub, id).ok().map(|p| p.workspace_id));

    let read = |scope: Scope, scope_id: Option<&str>| {
        hub.db()
            .read(|conn| settings::get_in_conn(conn, scope, scope_id, worktree::AUTO_CLEANUP_KEY))
            .ok()
            .flatten()
    };
    let value = workspace_id
        .and_then(|id| read(Scope::Workspace, Some(&id.to_string())))
        .or_else(|| read(Scope::Computer, None));
    match value {
        Some(serde_json::Value::Bool(enabled)) => enabled,
        _ => true,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskDiff {
    pub stat: String,
    pub diff: String,
    pub truncated: bool,
}

pub const MAX_DIFF_BYTES: usize = 256 * 1024;

/// Stat + unified diff of a task branch against its base (size capped).
pub fn task_diff(hub: &Hub, task_id: TaskId) -> HubResult<TaskDiff> {
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    let path = task
        .worktree_path
        .clone()
        .ok_or_else(|| HubError::MergeFailed {
            reason: "task has no worktree".into(),
        })?;
    let path = PathBuf::from(path);
    let base = task
        .base_commit
        .clone()
        .ok_or_else(|| HubError::MergeFailed {
            reason: "task has no base commit".into(),
        })?;

    let stat = git::run_checked(&path, &["diff", "--stat", &format!("{base}..HEAD")])?.stdout;
    let full = git::run_checked(&path, &["diff", &format!("{base}..HEAD")])?.stdout;
    let truncated = full.len() > MAX_DIFF_BYTES;
    let diff = if truncated {
        let mut end = MAX_DIFF_BYTES;
        while end > 0 && !full.is_char_boundary(end) {
            end -= 1;
        }
        format!(
            "{}\n\n[diff truncated at {MAX_DIFF_BYTES} bytes]",
            &full[..end]
        )
    } else {
        full
    };
    Ok(TaskDiff {
        stat,
        diff,
        truncated,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeStatus {
    pub clean: bool,
    pub entries: Vec<String>,
    pub head: Option<String>,
}

/// Short status of a task worktree for the UI.
pub fn worktree_status(hub: &Hub, task_id: TaskId) -> HubResult<WorktreeStatus> {
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    let path = task
        .worktree_path
        .clone()
        .ok_or_else(|| HubError::MergeFailed {
            reason: "task has no worktree".into(),
        })?;
    let path = PathBuf::from(path);
    let entries: Vec<String> = git::run_checked(&path, &["status", "--porcelain"])?
        .stdout
        .lines()
        .map(str::to_string)
        .collect();
    let head = git::run_checked(&path, &["rev-parse", "HEAD"])
        .ok()
        .map(|output| output.stdout);
    Ok(WorktreeStatus {
        clean: entries.is_empty(),
        entries,
        head,
    })
}

#[cfg(test)]
mod tests;
