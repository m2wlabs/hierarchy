//! Thin, safe wrapper around the `git` executable.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use wait_timeout::ChildExt;

use crate::error::{HubError, HubResult};

/// Minimum supported git version (decision D3).
pub const MIN_GIT_VERSION: (u32, u32) = (2, 30);

/// How long a single git command may run before it is killed.
pub const GIT_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone)]
pub struct GitOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i32>,
}

impl GitOutput {
    pub fn success(&self) -> bool {
        self.exit_code == Some(0)
    }
}

/// Build a git command: no shell, no credential prompts, no console window.
fn command(repo: Option<&Path>) -> Command {
    let mut cmd = Command::new("git");
    if let Some(repo) = repo {
        cmd.arg("-C").arg(repo);
    }
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn spawn_error(err: std::io::Error) -> HubError {
    if err.kind() == std::io::ErrorKind::NotFound {
        HubError::GitUnavailable {
            message: "the 'git' executable was not found on PATH".into(),
        }
    } else {
        HubError::GitUnavailable {
            message: format!("could not run git: {err}"),
        }
    }
}

/// Run git in `repo` and return its raw stdout/stderr without trimming
/// leading or trailing whitespace (required for porcelain status and diffs).
pub fn run_raw(repo: &Path, args: &[&str]) -> HubResult<GitOutput> {
    let mut child = command(Some(repo))
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(spawn_error)?;
    let stdout_pipe = child.stdout.take().expect("stdout is piped");
    let stderr_pipe = child.stderr.take().expect("stderr is piped");
    let stdout_reader = std::thread::spawn(move || read_all(stdout_pipe));
    let stderr_reader = std::thread::spawn(move || read_all(stderr_pipe));

    let status = match child.wait_timeout(GIT_TIMEOUT) {
        Ok(Some(status)) => status,
        Ok(None) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(HubError::GitTimeout {
                command: format!("git {}", args.join(" ")),
            });
        }
        Err(err) => {
            let _ = child.kill();
            return Err(HubError::GitUnavailable {
                message: format!("waiting for git failed: {err}"),
            });
        }
    };

    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();
    Ok(GitOutput {
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).trim().to_string(),
        exit_code: status.code(),
    })
}

/// Run git in `repo` and return its output without judging the exit status.
///
/// The child is killed after [`GIT_TIMEOUT`]. stdout/stderr are drained by
/// reader threads so a chatty command cannot deadlock on a full pipe.
pub fn run(repo: &Path, args: &[&str]) -> HubResult<GitOutput> {
    let mut out = run_raw(repo, args)?;
    out.stdout = out.stdout.trim().to_string();
    Ok(out)
}

fn read_all(mut pipe: impl Read) -> Vec<u8> {
    let mut buffer = Vec::new();
    let _ = pipe.read_to_end(&mut buffer);
    buffer
}

/// An empty directory used as `core.hooksPath` for Hub-authored commits and
/// merges, so repository hooks can never run for them.
pub fn hooks_bypass_dir(data_dir: &Path) -> HubResult<PathBuf> {
    let dir = data_dir.join("no-hooks");
    std::fs::create_dir_all(&dir)
        .map_err(|err| HubError::internal(format!("cannot create hooks bypass dir: {err}")))?;
    Ok(dir)
}

/// Config overrides for commits and merges authored by the Hub: a fixed
/// identity, no GPG signing, no signature verification and no hooks. The
/// user's git config is never modified; these apply to one command only.
pub fn hub_authored_args(hooks_dir: &Path) -> Vec<String> {
    vec![
        "-c".into(),
        "user.name=Hierarchy".into(),
        "-c".into(),
        "user.email=hub@hierarchy.local".into(),
        "-c".into(),
        "commit.gpgsign=false".into(),
        "-c".into(),
        "merge.verifySignatures=false".into(),
        "-c".into(),
        format!("core.hooksPath={}", hooks_dir.display()),
    ]
}

/// Run a Hub-authored git command (commit, merge) with the overrides above.
pub fn run_hub_authored(repo: &Path, hooks_dir: &Path, args: &[&str]) -> HubResult<GitOutput> {
    let prefix = hub_authored_args(hooks_dir);
    let mut full: Vec<&str> = prefix.iter().map(String::as_str).collect();
    full.extend_from_slice(args);
    run(repo, &full)
}

/// Run git and turn a non-zero exit into [`HubError::GitFailed`].
pub fn run_checked(repo: &Path, args: &[&str]) -> HubResult<GitOutput> {
    let output = run(repo, args)?;
    if !output.success() {
        return Err(HubError::GitFailed {
            command: format!("git {}", args.join(" ")),
            exit_code: output.exit_code,
            stderr: output.stderr,
        });
    }
    Ok(output)
}

/// Parse `git --version` into `(major, minor)`.
pub fn git_version() -> HubResult<(u32, u32)> {
    let output = command(None)
        .arg("--version")
        .output()
        .map_err(spawn_error)?;
    if !output.status.success() {
        return Err(HubError::GitUnavailable {
            message: "git --version failed".into(),
        });
    }
    let text = String::from_utf8_lossy(&output.stdout);
    parse_version(&text).ok_or_else(|| HubError::GitUnavailable {
        message: format!("cannot parse git version from '{text}'"),
    })
}

/// Fail if git is missing or older than [`MIN_GIT_VERSION`].
pub fn ensure_supported_version() -> HubResult<(u32, u32)> {
    let version = git_version()?;
    if version < MIN_GIT_VERSION {
        return Err(HubError::GitUnavailable {
            message: format!(
                "git {}.{} or newer is required, found {}.{}",
                MIN_GIT_VERSION.0, MIN_GIT_VERSION.1, version.0, version.1
            ),
        });
    }
    Ok(version)
}

/// Resolve the repository root containing `path`.
pub fn toplevel(path: &Path) -> HubResult<PathBuf> {
    let output = run(path, &["rev-parse", "--show-toplevel"])?;
    if !output.success() {
        return Err(HubError::GitNotARepo {
            path: path.display().to_string(),
        });
    }
    Ok(PathBuf::from(output.stdout))
}

/// Current branch name, or an error on a detached HEAD.
pub fn current_branch(repo: &Path) -> HubResult<String> {
    let output = run_checked(repo, &["symbolic-ref", "--quiet", "--short", "HEAD"])?;
    Ok(output.stdout)
}

/// Whether a branch (or any rev) resolves to a commit.
pub fn rev_exists(repo: &Path, rev: &str) -> HubResult<bool> {
    let output = run(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{rev}^{{commit}}"),
        ],
    )?;
    Ok(output.success())
}

fn parse_version(text: &str) -> Option<(u32, u32)> {
    // "git version 2.53.0.windows.3"
    let rest = text.trim().strip_prefix("git version ")?;
    let mut parts = rest.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    Some((major, minor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_git_version_strings() {
        assert_eq!(parse_version("git version 2.53.0.windows.3"), Some((2, 53)));
        assert_eq!(parse_version("git version 2.30.1"), Some((2, 30)));
        assert_eq!(parse_version("nonsense"), None);
    }

    #[test]
    fn local_git_is_supported() {
        let version = ensure_supported_version().expect("git must be installed for the test suite");
        assert!(version >= MIN_GIT_VERSION);
    }
}
