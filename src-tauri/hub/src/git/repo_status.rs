//! Live repository git status, per-file diffs, branches, and commits for the
//! active project repository (`project.repo_path`).

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use serde_json::json;

use crate::Hub;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::ProjectId;
use crate::project;

use super::cli;

const MAX_DIFF_BYTES: usize = 256 * 1024;
const MAX_UNTRACKED_COUNT_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone)]
pub struct RepoFileStatus {
    pub path: String,
    pub file_name: String,
    pub directory: String,
    pub status: String,
    pub staged: bool,
    pub unstaged: bool,
    pub additions: usize,
    pub deletions: usize,
    pub is_binary: bool,
}

#[derive(Debug, Clone)]
pub struct RepoStatus {
    pub branch: String,
    pub upstream: Option<String>,
    pub repo_path: String,
    pub scope: String,
    pub clean: bool,
    pub total_additions: usize,
    pub total_deletions: usize,
    pub files: Vec<RepoFileStatus>,
}

#[derive(Debug, Clone)]
pub struct RepoFileDiff {
    pub path: String,
    pub status: String,
    pub diff: String,
    pub truncated: bool,
    pub is_binary: bool,
}

#[derive(Debug, Clone)]
pub struct RepoBranches {
    pub current: String,
    pub branches: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct RepoCommitOutcome {
    pub commit_sha: String,
    pub branch: String,
    pub message: String,
}

fn project_repo_path(hub: &Hub, project_id: ProjectId) -> HubResult<(project::Project, PathBuf)> {
    let proj = project::get(hub, project_id)?;
    let Some(raw_repo) = proj
        .repo_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(HubError::GitNotARepo {
            path: "(no repository path configured)".into(),
        });
    };
    let path = PathBuf::from(raw_repo);
    if !path.exists() {
        return Err(HubError::GitNotARepo {
            path: raw_repo.to_string(),
        });
    }
    Ok((proj, path))
}

fn validate_rel_path(raw: &str) -> HubResult<String> {
    let trimmed = raw.trim().replace('\\', "/");
    if trimmed.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("path".into()),
            message: "file path is required".into(),
        });
    }
    let path = Path::new(&trimmed);
    if path.is_absolute() {
        return Err(HubError::InvalidInput {
            field: Some("path".into()),
            message: "file path must be repository-relative".into(),
        });
    }
    for comp in path.components() {
        if matches!(comp, Component::ParentDir | Component::Prefix(_)) {
            return Err(HubError::InvalidInput {
                field: Some("path".into()),
                message: "file path must not escape the repository".into(),
            });
        }
    }
    Ok(trimmed)
}

fn split_name_dir(rel_path: &str) -> (String, String) {
    let normalized = rel_path.replace('\\', "/");
    match normalized.rsplit_once('/') {
        Some((dir, name)) => (name.to_string(), dir.to_string()),
        None => (normalized, ".".to_string()),
    }
}

fn parse_numstat(output: &str, stats: &mut HashMap<String, (usize, usize, bool)>) {
    for line in output.lines() {
        let mut parts = line.splitn(3, '\t');
        let Some(add_raw) = parts.next() else {
            continue;
        };
        let Some(del_raw) = parts.next() else {
            continue;
        };
        let Some(path_raw) = parts.next() else {
            continue;
        };
        let path = path_raw.trim().replace('\\', "/");
        if path.is_empty() {
            continue;
        }
        let binary = add_raw == "-" || del_raw == "-";
        let add = add_raw.parse::<usize>().unwrap_or(0);
        let del = del_raw.parse::<usize>().unwrap_or(0);
        let entry = stats.entry(path).or_insert((0, 0, false));
        entry.0 += add;
        entry.1 += del;
        entry.2 = entry.2 || binary;
    }
}

fn count_untracked_file(repo: &Path, rel_path: &str) -> (usize, bool) {
    let full = repo.join(rel_path);
    let Ok(meta) = std::fs::metadata(&full) else {
        return (0, false);
    };
    if !meta.is_file() {
        return (0, false);
    }
    let Ok(bytes) = std::fs::read(&full) else {
        return (0, false);
    };
    let sample_len = bytes.len().min(4096);
    if bytes[..sample_len].contains(&0) {
        return (0, true);
    }
    if bytes.len() > MAX_UNTRACKED_COUNT_BYTES {
        let approx = bytes[..MAX_UNTRACKED_COUNT_BYTES]
            .iter()
            .filter(|&&b| b == b'\n')
            .count();
        return (approx.max(1), false);
    }
    let text = String::from_utf8_lossy(&bytes);
    let lines = if text.is_empty() {
        0
    } else {
        text.lines().count()
    };
    (lines, false)
}

fn classify_porcelain(x: char, y: char) -> (&'static str, bool, bool) {
    if x == '?' && y == '?' {
        return ("untracked", false, true);
    }
    if x == 'U' || y == 'U' || (x == 'A' && y == 'A') || (x == 'D' && y == 'D') {
        return ("conflicted", x != ' ', y != ' ');
    }
    let staged = x != ' ' && x != '?';
    let unstaged = y != ' ' && y != '?';
    let primary = if y != ' ' { y } else { x };
    let status = match primary {
        'A' => "added",
        'D' => "deleted",
        'R' => "renamed",
        'C' => "added",
        _ => "modified",
    };
    (status, staged, unstaged)
}

fn resolve_branch_label(repo: &Path) -> String {
    if let Ok(branch) = cli::current_branch(repo)
        && !branch.is_empty()
    {
        return branch;
    }
    if let Ok(out) = cli::run(repo, &["rev-parse", "--short", "HEAD"])
        && out.success()
        && !out.stdout.is_empty()
    {
        return format!("detached@{}", out.stdout);
    }
    "HEAD".to_string()
}

fn resolve_upstream_ref(repo: &Path, branch: &str, base_branch: Option<&str>) -> Option<String> {
    if let Ok(out) = cli::run(
        repo,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
    ) && out.success()
        && !out.stdout.is_empty()
    {
        return Some(out.stdout);
    }
    let origin_branch = format!("origin/{branch}");
    if cli::rev_exists(repo, &origin_branch).unwrap_or(false) {
        return Some(origin_branch);
    }
    if let Some(base) = base_branch.map(str::trim).filter(|s| !s.is_empty()) {
        let origin_base = format!("origin/{base}");
        if cli::rev_exists(repo, &origin_base).unwrap_or(false) {
            return Some(origin_base);
        }
        if base != branch && cli::rev_exists(repo, base).unwrap_or(false) {
            return Some(base.to_string());
        }
    }
    None
}

fn classify_diff_status(code: &str) -> &'static str {
    match code.chars().next().unwrap_or('M') {
        'A' => "added",
        'D' => "deleted",
        'R' => "renamed",
        'C' => "added",
        'U' => "conflicted",
        _ => "modified",
    }
}

/// Inspect real `git status` (uncommitted/staged) or branch diff since upstream
/// (`origin/<branch>`) for the project's live repository.
pub fn repo_status(hub: &Hub, project_id: ProjectId, scope: Option<&str>) -> HubResult<RepoStatus> {
    let (proj, repo) = project_repo_path(hub, project_id)?;
    let branch = resolve_branch_label(&repo);
    let upstream = resolve_upstream_ref(&repo, &branch, proj.base_branch.as_deref());
    let repo_path_str = repo.to_string_lossy().into_owned();
    let mode = match scope.map(str::trim).unwrap_or("uncommitted") {
        "last-commit" => "last-commit",
        "branch" => "branch",
        "staged" => "staged",
        _ => "uncommitted",
    };

    // Without a comparison ref, show local changes instead of assuming a clean tree.
    let committed = mode == "last-commit";
    let comparison = match mode {
        "last-commit" if cli::rev_exists(&repo, "HEAD")? => Some("HEAD"),
        "branch" => upstream.as_deref(),
        _ => None,
    };
    if let Some(base_ref) = comparison {
        let list = |format: &str| {
            let mut args = vec!["-c", "core.quotepath=false"];
            if committed {
                args.extend(["show", "--format=", "--first-parent"]);
            } else {
                args.push("diff");
            }
            args.extend([format, base_ref, "--"]);
            cli::run_checked(&repo, &args)
        };
        let mut numstats = HashMap::new();
        parse_numstat(&list("--numstat")?.stdout, &mut numstats);
        let name_status_out = list("--name-status")?;

        let mut files: Vec<RepoFileStatus> = Vec::new();
        for raw_line in name_status_out.stdout.lines() {
            let line = raw_line.trim_end_matches('\r');
            if line.is_empty() {
                continue;
            }
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() < 2 {
                continue;
            }
            let status_code = parts[0];
            let path_raw = if parts.len() >= 3
                && (status_code.starts_with('R') || status_code.starts_with('C'))
            {
                parts[2]
            } else {
                parts[1]
            };
            let path_str = path_raw.trim().trim_matches('"').replace('\\', "/");
            if path_str.is_empty() {
                continue;
            }
            let (file_name, directory) = split_name_dir(&path_str);
            let (additions, deletions, is_binary) =
                numstats.get(&path_str).copied().unwrap_or((0, 0, false));
            files.push(RepoFileStatus {
                path: path_str,
                file_name,
                directory,
                status: classify_diff_status(status_code).to_string(),
                staged: false,
                unstaged: !committed,
                additions,
                deletions,
                is_binary,
            });
        }

        // Also include untracked working-tree files so "All changes since origin/<branch>" is complete.
        if !committed {
            let untracked_out = cli::run_checked(
                &repo,
                &[
                    "-c",
                    "core.quotepath=false",
                    "ls-files",
                    "--others",
                    "--exclude-standard",
                ],
            )?;
            for raw_path in untracked_out.stdout.lines() {
                let path_str = raw_path.trim().trim_matches('"').replace('\\', "/");
                if path_str.is_empty() || files.iter().any(|f| f.path == path_str) {
                    continue;
                }
                let (file_name, directory) = split_name_dir(&path_str);
                let (additions, is_binary) = count_untracked_file(&repo, &path_str);
                files.push(RepoFileStatus {
                    path: path_str,
                    file_name,
                    directory,
                    status: "untracked".to_string(),
                    staged: false,
                    unstaged: true,
                    additions,
                    deletions: 0,
                    is_binary,
                });
            }
        }

        files.sort_by(|a, b| a.path.cmp(&b.path));
        let total_additions = files.iter().map(|f| f.additions).sum();
        let total_deletions = files.iter().map(|f| f.deletions).sum();
        let clean = files.is_empty();
        return Ok(RepoStatus {
            branch,
            upstream,
            repo_path: repo_path_str,
            scope: mode.to_string(),
            clean,
            total_additions,
            total_deletions,
            files,
        });
    }

    if committed {
        return Ok(RepoStatus {
            branch,
            upstream,
            repo_path: repo_path_str,
            scope: mode.to_string(),
            clean: true,
            total_additions: 0,
            total_deletions: 0,
            files: Vec::new(),
        });
    }

    let status_out = cli::run_raw(
        &repo,
        &[
            "-c",
            "core.quotepath=false",
            "status",
            "--porcelain=v1",
            "-uall",
        ],
    )?;
    if !status_out.success() {
        return Err(HubError::GitFailed {
            command: "git status --porcelain=v1 -uall".into(),
            exit_code: status_out.exit_code,
            stderr: status_out.stderr,
        });
    }

    let mut unstaged_stats: HashMap<String, (usize, usize, bool)> = HashMap::new();
    let mut staged_stats: HashMap<String, (usize, usize, bool)> = HashMap::new();
    if let Ok(out) = cli::run_raw(&repo, &["-c", "core.quotepath=false", "diff", "--numstat"])
        && out.success()
    {
        parse_numstat(&out.stdout, &mut unstaged_stats);
    }
    if let Ok(out) = cli::run_raw(
        &repo,
        &[
            "-c",
            "core.quotepath=false",
            "diff",
            "--cached",
            "--numstat",
        ],
    ) && out.success()
    {
        parse_numstat(&out.stdout, &mut staged_stats);
    }

    let mut files: Vec<RepoFileStatus> = Vec::new();
    for raw_line in status_out.stdout.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.len() < 4 {
            continue;
        }
        let mut chars = line.chars();
        let x = chars.next().unwrap_or(' ');
        let y = chars.next().unwrap_or(' ');
        let rest = line[3..].trim();
        if rest.is_empty() {
            continue;
        }
        // Renames appear as "old -> new"; display the destination path.
        let path_str = match rest.rsplit_once(" -> ") {
            Some((_, new_path)) => new_path.trim(),
            None => rest,
        }
        .trim_matches('"')
        .replace('\\', "/");

        let (status, staged, unstaged) = classify_porcelain(x, y);
        if mode == "staged" && !staged {
            continue;
        }
        let (file_name, directory) = split_name_dir(&path_str);
        let (additions, deletions, is_binary) = if status == "untracked" {
            let (lines, binary) = count_untracked_file(&repo, &path_str);
            (lines, 0, binary)
        } else if mode == "staged" {
            staged_stats
                .get(&path_str)
                .copied()
                .unwrap_or((0, 0, false))
        } else {
            let u = unstaged_stats
                .get(&path_str)
                .copied()
                .unwrap_or((0, 0, false));
            let s = staged_stats
                .get(&path_str)
                .copied()
                .unwrap_or((0, 0, false));
            (u.0 + s.0, u.1 + s.1, u.2 || s.2)
        };

        files.push(RepoFileStatus {
            path: path_str,
            file_name,
            directory,
            status: status.to_string(),
            staged,
            unstaged,
            additions,
            deletions,
            is_binary,
        });
    }

    files.sort_by(|a, b| a.path.cmp(&b.path));
    let total_additions = files.iter().map(|f| f.additions).sum();
    let total_deletions = files.iter().map(|f| f.deletions).sum();
    let clean = files.is_empty();

    Ok(RepoStatus {
        branch,
        upstream,
        repo_path: repo_path_str,
        scope: mode.to_string(),
        clean,
        total_additions,
        total_deletions,
        files,
    })
}

fn cap_diff(raw: String) -> (String, bool) {
    if raw.len() <= MAX_DIFF_BYTES {
        return (raw, false);
    }
    let mut end = MAX_DIFF_BYTES;
    while !raw.is_char_boundary(end) {
        end -= 1;
    }
    (raw[..end].to_string(), true)
}

/// Read the unified diff for one repository-relative file (tracked or untracked).
pub fn repo_file_diff(
    hub: &Hub,
    project_id: ProjectId,
    rel_path: &str,
    scope: Option<&str>,
) -> HubResult<RepoFileDiff> {
    let (proj, repo) = project_repo_path(hub, project_id)?;
    let path = validate_rel_path(rel_path)?;
    let mode = scope.map(str::trim).unwrap_or("uncommitted");

    let out = if mode == "last-commit" {
        cli::run_raw(
            &repo,
            &[
                "show",
                "--format=",
                "--first-parent",
                "--no-color",
                "HEAD",
                "--",
                &path,
            ],
        )?
    } else if mode == "staged" {
        cli::run_raw(
            &repo,
            &[
                "-c",
                "core.quotepath=false",
                "diff",
                "--cached",
                "--no-color",
                "--",
                &path,
            ],
        )?
    } else if mode == "branch"
        && let Some(base_ref) = resolve_upstream_ref(
            &repo,
            &resolve_branch_label(&repo),
            proj.base_branch.as_deref(),
        )
    {
        cli::run_raw(&repo, &["diff", "--no-color", &base_ref, "--", &path])?
    } else if cli::rev_exists(&repo, "HEAD").unwrap_or(false) {
        cli::run_raw(
            &repo,
            &[
                "-c",
                "core.quotepath=false",
                "diff",
                "--no-color",
                "HEAD",
                "--",
                &path,
            ],
        )?
    } else {
        cli::run_raw(
            &repo,
            &[
                "-c",
                "core.quotepath=false",
                "diff",
                "--no-color",
                "--",
                &path,
            ],
        )?
    };

    if mode == "last-commit" && !out.success() {
        return Err(HubError::GitFailed {
            command: "git show HEAD".into(),
            exit_code: out.exit_code,
            stderr: out.stderr,
        });
    }
    if mode == "last-commit" || (out.success() && !out.stdout.trim().is_empty()) {
        let is_binary = out.stdout.contains("Binary files ") && out.stdout.contains(" differ");
        let (diff, truncated) = cap_diff(out.stdout);
        return Ok(RepoFileDiff {
            path,
            status: "modified".into(),
            diff,
            truncated,
            is_binary,
        });
    }

    // Fallback for untracked files: read file directly and render as added lines.
    let full = repo.join(&path);
    if full.is_file() {
        let bytes = std::fs::read(&full).map_err(|err| {
            HubError::internal(format!("could not read untracked file '{path}': {err}"))
        })?;
        let sample = bytes.len().min(4096);
        if bytes[..sample].contains(&0) {
            return Ok(RepoFileDiff {
                path,
                status: "untracked".into(),
                diff: "Binary file (untracked)".into(),
                truncated: false,
                is_binary: true,
            });
        }
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        let mut synthetic = format!(
            "diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{} @@\n",
            lines.len()
        );
        for line in lines {
            synthetic.push('+');
            synthetic.push_str(line);
            synthetic.push('\n');
            if synthetic.len() > MAX_DIFF_BYTES {
                break;
            }
        }
        let (diff, truncated) = cap_diff(synthetic);
        return Ok(RepoFileDiff {
            path,
            status: "untracked".into(),
            diff,
            truncated,
            is_binary: false,
        });
    }

    Ok(RepoFileDiff {
        path,
        status: "clean".into(),
        diff: String::new(),
        truncated: false,
        is_binary: false,
    })
}

/// List local branches for the project repository.
pub fn repo_branches(hub: &Hub, project_id: ProjectId) -> HubResult<RepoBranches> {
    let (_proj, repo) = project_repo_path(hub, project_id)?;
    let current = resolve_branch_label(&repo);
    let out = cli::run(&repo, &["branch", "--format=%(refname:short)"])?;
    let mut branches: Vec<String> = if out.success() {
        out.stdout
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect()
    } else {
        Vec::new()
    };
    if !current.is_empty() && !branches.iter().any(|b| b == &current) {
        branches.insert(0, current.clone());
    }
    Ok(RepoBranches { current, branches })
}

/// Switch the project repository to an existing local branch.
pub fn repo_checkout(hub: &Hub, project_id: ProjectId, branch: &str) -> HubResult<RepoBranches> {
    let (proj, repo) = project_repo_path(hub, project_id)?;
    let branch = branch.trim();
    if branch.is_empty() || branch.starts_with('-') {
        return Err(HubError::InvalidInput {
            field: Some("branch".into()),
            message: "invalid branch name".into(),
        });
    }
    cli::run_checked(&repo, &["checkout", branch])?;
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "git.repo_checkout", "project")
                .entity_id(project_id.to_string())
                .workspace(proj.workspace_id)
                .project(project_id)
                .payload(json!({ "branch": branch })),
        )?;
        Ok(())
    })?;
    hub.events().publish(
        HubEvent::new(
            now,
            "git.branch_changed",
            EntityRef::new("project", project_id.to_string()),
            json!({ "project_id": project_id.to_string(), "branch": branch }),
        )
        .workspace(proj.workspace_id.to_string())
        .project(project_id.to_string()),
    );
    repo_branches(hub, project_id)
}

/// Stage selected paths (or all changes if empty) and create a commit in the
/// project repository.
pub fn repo_commit(
    hub: &Hub,
    project_id: ProjectId,
    message: &str,
    paths: Option<Vec<String>>,
) -> HubResult<RepoCommitOutcome> {
    let (proj, repo) = project_repo_path(hub, project_id)?;
    let message = message.trim();
    if message.is_empty() || message.chars().count() > 4000 {
        return Err(HubError::InvalidInput {
            field: Some("message".into()),
            message: "commit message must be 1–4000 characters".into(),
        });
    }

    if let Some(paths) = paths.filter(|items| !items.is_empty()) {
        let mut validated = Vec::with_capacity(paths.len());
        for raw in paths {
            validated.push(validate_rel_path(&raw)?);
        }
        let mut args: Vec<&str> = vec!["add", "--"];
        for p in &validated {
            args.push(p.as_str());
        }
        cli::run_checked(&repo, &args)?;
    } else {
        cli::run_checked(&repo, &["add", "-A"])?;
    }

    let mut commit_out = cli::run(&repo, &["commit", "-m", message])?;
    if !commit_out.success()
        && (commit_out.stderr.contains("Author identity unknown")
            || commit_out.stderr.contains("Please tell me who you are"))
    {
        commit_out = cli::run(
            &repo,
            &[
                "-c",
                "user.name=Hierarchy",
                "-c",
                "user.email=hub@hierarchy.local",
                "commit",
                "-m",
                message,
            ],
        )?;
    }
    if !commit_out.success() {
        return Err(HubError::GitFailed {
            command: "git commit".into(),
            exit_code: commit_out.exit_code,
            stderr: if commit_out.stderr.is_empty() {
                commit_out.stdout
            } else {
                commit_out.stderr
            },
        });
    }

    let sha = cli::run(&repo, &["rev-parse", "--short", "HEAD"])
        .ok()
        .filter(|out| out.success())
        .map(|out| out.stdout)
        .unwrap_or_default();
    let branch = resolve_branch_label(&repo);
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "git.repo_committed", "project")
                .entity_id(project_id.to_string())
                .workspace(proj.workspace_id)
                .project(project_id)
                .payload(json!({ "commit_sha": sha, "branch": branch })),
        )?;
        Ok(())
    })?;
    hub.events().publish(
        HubEvent::new(
            now,
            "git.committed",
            EntityRef::new("project", project_id.to_string()),
            json!({
                "project_id": project_id.to_string(),
                "commit_sha": sha,
                "branch": branch,
            }),
        )
        .workspace(proj.workspace_id.to_string())
        .project(project_id.to_string()),
    );

    Ok(RepoCommitOutcome {
        commit_sha: sha,
        branch,
        message: message.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::clock::FakeClock;
    use crate::db::Db;
    use crate::project::NewProject;
    use crate::security::{MemoryStore, Secret};
    use crate::workspace::{self, CreateWorkspace};

    fn test_hub_with_repo() -> (tempfile::TempDir, tempfile::TempDir, Hub, ProjectId) {
        let data = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let db = Db::open_in_memory(&Secret::new([77u8; 32])).unwrap();
        db.migrate(1_000).unwrap();
        let hub = Hub::new(
            db,
            Arc::new(FakeClock::new(10_000)),
            Box::new(MemoryStore::new()),
            data.path().to_path_buf(),
        );
        cli::run_checked(repo.path(), &["init", "-q", "-b", "main"]).unwrap();
        std::fs::write(repo.path().join("hello.txt"), "line1\nline2\n").unwrap();
        cli::run_checked(repo.path(), &["add", "-A"]).unwrap();
        cli::run_checked(
            repo.path(),
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-q",
                "-m",
                "init",
            ],
        )
        .unwrap();
        let ws = workspace::create(
            &hub,
            CreateWorkspace {
                name: "WS".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let proj = project::create(
            &hub,
            NewProject {
                workspace_id: ws.id,
                name: "Repo".into(),
                repo_path: repo.path().to_string_lossy().into_owned(),
                base_branch: None,
            },
        )
        .unwrap();
        (data, repo, hub, proj.id)
    }

    #[test]
    fn reports_modified_and_untracked_files_diffs_and_commits() {
        let (_data, repo, hub, project_id) = test_hub_with_repo();

        let initial = repo_status(&hub, project_id, None).unwrap();
        assert!(initial.clean);
        assert_eq!(initial.branch, "main");

        std::fs::write(repo.path().join("hello.txt"), "line1\nchanged\nadded\n").unwrap();
        std::fs::create_dir_all(repo.path().join("src")).unwrap();
        std::fs::write(repo.path().join("src/new.rs"), "fn main() {}\n").unwrap();

        let dirty = repo_status(&hub, project_id, Some("uncommitted")).unwrap();
        assert!(!dirty.clean);
        assert_eq!(dirty.files.len(), 2);
        let local = repo_status(&hub, project_id, Some("branch")).unwrap();
        assert!(local.upstream.is_none());
        assert!(!local.clean);
        assert_eq!(local.files.len(), dirty.files.len());
        let hello = dirty.files.iter().find(|f| f.path == "hello.txt").unwrap();
        assert_eq!(hello.status, "modified");
        assert_eq!(hello.additions, 2);
        assert_eq!(hello.deletions, 1);
        let untracked = dirty.files.iter().find(|f| f.path == "src/new.rs").unwrap();
        assert_eq!(untracked.status, "untracked");
        assert_eq!(untracked.file_name, "new.rs");
        assert_eq!(untracked.directory, "src");
        assert_eq!(untracked.additions, 1);

        let diff_mod = repo_file_diff(&hub, project_id, "hello.txt", None).unwrap();
        assert!(diff_mod.diff.contains("+changed"));
        let diff_new = repo_file_diff(&hub, project_id, "src/new.rs", None).unwrap();
        assert!(diff_new.diff.contains("+fn main() {}"));

        let commit =
            repo_commit(&hub, project_id, "feat: update hello and add new.rs", None).unwrap();
        assert!(!commit.commit_sha.is_empty());
        assert_eq!(commit.branch, "main");

        let clean = repo_status(&hub, project_id, None).unwrap();
        assert!(clean.clean);

        // Verify "branch" scope reports committed + untracked changes against base branch.
        cli::run_checked(repo.path(), &["checkout", "-q", "-b", "feat/review"]).unwrap();
        std::fs::write(
            repo.path().join("hello.txt"),
            "line1\nchanged\nadded\nbranch\n",
        )
        .unwrap();
        repo_commit(&hub, project_id, "feat: branch edit", None).unwrap();
        std::fs::write(repo.path().join("draft.txt"), "wip\n").unwrap();

        let last = repo_status(&hub, project_id, Some("last-commit")).unwrap();
        assert_eq!(last.files.len(), 1);
        assert_eq!(last.files[0].path, "hello.txt");
        let diff = repo_file_diff(&hub, project_id, "hello.txt", Some("last-commit")).unwrap();
        assert!(diff.diff.contains("+branch"));

        let branch_status = repo_status(&hub, project_id, Some("branch")).unwrap();
        assert_eq!(branch_status.branch, "feat/review");
        assert_eq!(branch_status.upstream.as_deref(), Some("main"));
        assert_eq!(branch_status.scope, "branch");
        assert!(!branch_status.clean);
        assert!(
            branch_status
                .files
                .iter()
                .any(|f| f.path == "hello.txt" && f.additions == 1)
        );
        assert!(
            branch_status
                .files
                .iter()
                .any(|f| f.path == "draft.txt" && f.status == "untracked")
        );

        let branch_diff = repo_file_diff(&hub, project_id, "hello.txt", Some("branch")).unwrap();
        assert!(branch_diff.diff.contains("+branch"));
    }
}
