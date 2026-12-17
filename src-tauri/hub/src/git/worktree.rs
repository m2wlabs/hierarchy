//! Per-task and integration worktrees.
//!
//! Hierarchy never touches the user's checked-out branch or working tree: all
//! work happens in worktrees under `<app_data_dir>/worktrees/`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::json;

use crate::Hub;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::git;
use crate::ids::{ProjectId, TaskId, WorkspaceId};
use crate::project;
use crate::settings::{self, Scope};
use crate::task::repo as task_repo;

pub const BRANCH_PREFIX_KEY: &str = "git.branch_prefix";
pub const DEFAULT_BRANCH_PREFIX: &str = "hierarchy/";
pub const AUTO_CLEANUP_KEY: &str = "git.worktree_auto_cleanup";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrationInfo {
    pub branch: String,
    pub worktree_path: String,
    pub head_commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeInfo {
    pub branch: String,
    pub path: String,
    pub base_commit: String,
}

fn invalid(field: &str, message: impl Into<String>) -> HubError {
    HubError::InvalidInput {
        field: Some(field.into()),
        message: message.into(),
    }
}

/// Configured branch prefix for a workspace (workspace scope, then computer).
pub fn branch_prefix(hub: &Hub, workspace_id: WorkspaceId) -> String {
    setting_string(hub, workspace_id, BRANCH_PREFIX_KEY)
        .unwrap_or_else(|| DEFAULT_BRANCH_PREFIX.to_string())
}

fn setting_string(hub: &Hub, workspace_id: WorkspaceId, key: &str) -> Option<String> {
    let workspace_id = workspace_id.to_string();
    let workspace_value = hub
        .db()
        .read(|conn| settings::get_in_conn(conn, Scope::Workspace, Some(&workspace_id), key))
        .ok()
        .flatten();
    let computer_value = hub
        .db()
        .read(|conn| settings::get_in_conn(conn, Scope::Computer, None, key))
        .ok()
        .flatten();
    workspace_value
        .or(computer_value)
        .and_then(|value| value.as_str().map(str::to_string))
        .filter(|value| !value.trim().is_empty())
}

/// One lock per repository, so concurrent worktree/branch operations on the
/// same `.git` never race on `index.lock`.
///
/// A `std::sync::Mutex` is used because the git layer is synchronous and the
/// lock is never held across an await.
fn repo_lock(repo: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let locks = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let key = std::fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf());
    let mut guard = locks
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.entry(key).or_default().clone()
}

/// Run `f` while holding the repository lock. The `Arc` lives for the whole
/// call, so the guard is always valid.
pub(crate) fn with_repo_lock<T>(repo: &Path, f: impl FnOnce() -> HubResult<T>) -> HubResult<T> {
    let lock = repo_lock(repo);
    let _guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    f()
}

/// Create (idempotently) the integration branch and its dedicated worktree.
pub fn project_init_integration(hub: &Hub, project_id: ProjectId) -> HubResult<IntegrationInfo> {
    let project = project::get(hub, project_id)?;
    let repo_path = project
        .repo_path
        .clone()
        .ok_or_else(|| invalid("repo_path", "project has no repository"))?;
    let base_branch = project
        .base_branch
        .clone()
        .ok_or_else(|| invalid("base_branch", "project has no base branch"))?;
    let repo = PathBuf::from(&repo_path);
    let prefix = branch_prefix(hub, project.workspace_id);
    let branch = project
        .integration_branch
        .clone()
        .filter(|branch| !branch.is_empty())
        .unwrap_or_else(|| format!("{prefix}integration/{}", project.slug));
    let worktree = hub
        .data_dir()
        .join("worktrees")
        .join(project_id.to_string())
        .join("_integration");
    let worktree_str = worktree.to_string_lossy().into_owned();

    let head_commit = with_repo_lock(&repo, || {
        if !branch_exists(&repo, &branch)? {
            git::run_checked(&repo, &["branch", &branch, &base_branch])?;
        }

        if !worktree.is_dir() {
            if let Some(parent) = worktree.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|err| HubError::internal(err.to_string()))?;
            }
            let _ = git::run(&repo, &["worktree", "prune"]);
            git::run_checked(
                &repo,
                &[
                    "-c",
                    "core.longpaths=true",
                    "worktree",
                    "add",
                    &worktree_str,
                    &branch,
                ],
            )?;
        }

        Ok(git::run_checked(&repo, &["rev-parse", &branch])?.stdout)
    })?;

    if project.integration_branch.as_deref() != Some(branch.as_str()) {
        let now = hub.clock().now_ms();
        hub.db().write(|tx| {
            tx.execute(
                "UPDATE projects SET integration_branch = ?2, updated_at = ?3 WHERE id = ?1",
                rusqlite::params![project_id.to_string(), branch, now],
            )?;
            audit::append(
                tx,
                AuditEntry::new(
                    now,
                    ActorType::System,
                    "project.integration_initialized",
                    "project",
                )
                .entity_id(project_id.to_string())
                .project(project_id)
                .payload(json!({ "branch": branch })),
            )?;
            Ok(())
        })?;
        hub.events().publish(HubEvent::new(
            now,
            "project.integration_initialized",
            EntityRef::new("project", project_id.to_string()),
            json!({ "branch": branch }),
        ));
    }

    Ok(IntegrationInfo {
        branch,
        worktree_path: worktree_str,
        head_commit,
    })
}

/// Create (or reuse) the worktree and branch for a task, based on the current
/// integration branch head. Records branch/path/base commit on the task.
pub fn worktree_create(hub: &Hub, task_id: TaskId) -> HubResult<WorktreeInfo> {
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    // Strictly idempotent: a task that already has its live worktree on disk
    // gets it back without any git command or duplicate audit row.
    if let (Some(branch), Some(path), Some(base_commit)) = (
        task.branch_name.clone(),
        task.worktree_path.clone(),
        task.base_commit.clone(),
    ) && Path::new(&path).is_dir()
    {
        return Ok(WorktreeInfo {
            branch,
            path,
            base_commit,
        });
    }
    let project_id = hub
        .db()
        .read(|conn| task_repo::project_of_task(conn, task_id))?
        .map(|(id, _)| id)
        .ok_or_else(|| HubError::ProjectNotFound {
            id: "unknown".into(),
        })?;
    let project = project::get(hub, project_id)?;
    let repo = PathBuf::from(
        project
            .repo_path
            .clone()
            .ok_or_else(|| invalid("repo_path", "project has no repository"))?,
    );

    let integration = project_init_integration(hub, project_id)?;
    let prefix = branch_prefix(hub, project.workspace_id);
    let branch = task
        .branch_name
        .clone()
        .filter(|branch| !branch.is_empty())
        .unwrap_or_else(|| format!("{prefix}task-{task_id}"));
    let worktree = hub
        .data_dir()
        .join("worktrees")
        .join(project_id.to_string())
        .join(format!("task-{task_id}"));
    let worktree_str = worktree.to_string_lossy().into_owned();
    let root = hub.data_dir().join("worktrees");

    let base_commit = with_repo_lock(&repo, || {
        if worktree.exists() {
            let _ = git::run(&repo, &["worktree", "prune"]);
            if !worktree_registered(&repo, &worktree)? {
                remove_dir_contained(&worktree, &root)?;
            }
        }

        if !worktree.is_dir() {
            if let Some(parent) = worktree.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|err| HubError::internal(err.to_string()))?;
            }
            if branch_exists(&repo, &branch)? {
                // Continue on the branch from a previous attempt.
                git::run_checked(
                    &repo,
                    &[
                        "-c",
                        "core.longpaths=true",
                        "worktree",
                        "add",
                        &worktree_str,
                        &branch,
                    ],
                )?;
            } else {
                git::run_checked(
                    &repo,
                    &[
                        "-c",
                        "core.longpaths=true",
                        "worktree",
                        "add",
                        "-b",
                        &branch,
                        &worktree_str,
                        &integration.head_commit,
                    ],
                )?;
            }
        }

        Ok(task
            .base_commit
            .clone()
            .unwrap_or_else(|| integration.head_commit.clone()))
    })?;

    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        tx.execute(
            "UPDATE tasks SET branch_name = ?2, worktree_path = ?3, base_commit = ?4, updated_at = ?5
             WHERE id = ?1",
            rusqlite::params![task_id.to_string(), branch, worktree_str, base_commit, now],
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::System, "task.worktree_created", "task")
                .entity_id(task_id.to_string())
                .project(project_id)
                .payload(json!({ "branch": branch, "path": worktree_str, "baseCommit": base_commit })),
        )?;
        Ok(())
    })?;
    hub.events().publish(
        HubEvent::new(
            now,
            "task.worktree_created",
            EntityRef::new("task", task_id.to_string()),
            json!({ "branch": branch, "path": worktree_str }),
        )
        .project(project_id.to_string()),
    );

    Ok(WorktreeInfo {
        branch,
        path: worktree_str,
        base_commit,
    })
}

/// Remove a task's worktree (never the branch ref), refusing any path outside
/// the Hierarchy worktree root.
pub fn worktree_remove(hub: &Hub, task_id: TaskId) -> HubResult<()> {
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    let Some(path) = task.worktree_path.clone() else {
        return Ok(());
    };
    let project_id = hub
        .db()
        .read(|conn| task_repo::project_of_task(conn, task_id))?
        .map(|(id, _)| id);
    let repo = match project_id {
        Some(project_id) => project::get(hub, project_id)?.repo_path.map(PathBuf::from),
        None => None,
    };
    let root = hub.data_dir().join("worktrees");
    let path_buf = PathBuf::from(&path);

    if path_buf.exists() {
        // Containment is asserted before anything is deleted.
        ensure_contained(&path_buf, &root)?;
        if let Some(repo) = &repo {
            with_repo_lock(repo, || {
                if git::run(repo, &["worktree", "remove", "--force", &path])?.success() {
                    let _ = git::run(repo, &["worktree", "prune"]);
                } else {
                    // Registered removal failed: fall back to a contained delete.
                    std::fs::remove_dir_all(&path_buf).map_err(|err| {
                        HubError::internal(format!("cannot remove worktree: {err}"))
                    })?;
                    let _ = git::run(repo, &["worktree", "prune"]);
                }
                Ok(())
            })?;
        } else {
            std::fs::remove_dir_all(&path_buf)
                .map_err(|err| HubError::internal(format!("cannot remove worktree: {err}")))?;
        }
    }

    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        tx.execute(
            "UPDATE tasks SET worktree_path = NULL, updated_at = ?2 WHERE id = ?1",
            rusqlite::params![task_id.to_string(), now],
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::System, "task.worktree_removed", "task")
                .entity_id(task_id.to_string())
                .payload(json!({ "path": path })),
        )?;
        Ok(())
    })?;
    Ok(())
}

/// Whether the worktree is registered with the repository.
pub fn worktree_registered(repo: &Path, path: &Path) -> HubResult<bool> {
    let output = git::run(repo, &["worktree", "list", "--porcelain"])?;
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Ok(output.stdout.lines().any(|line| {
        line.strip_prefix("worktree ")
            .map(|listed| {
                let listed = PathBuf::from(listed);
                std::fs::canonicalize(&listed).unwrap_or(listed) == target
            })
            .unwrap_or(false)
    }))
}

pub fn branch_exists(repo: &Path, branch: &str) -> HubResult<bool> {
    let reference = format!("refs/heads/{branch}");
    Ok(git::run(repo, &["show-ref", "--verify", "--quiet", &reference])?.success())
}

/// Assert `path` is inside `root` (both canonicalized) and return it.
fn ensure_contained(path: &Path, root: &Path) -> HubResult<PathBuf> {
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let canonical = std::fs::canonicalize(path).map_err(|err| {
        invalid(
            "worktree_path",
            format!("cannot resolve {}: {err}", path.display()),
        )
    })?;
    if !canonical.starts_with(&root) {
        return Err(invalid(
            "worktree_path",
            format!(
                "refusing to touch {} because it is outside the worktree root {}",
                canonical.display(),
                root.display()
            ),
        ));
    }
    Ok(canonical)
}

fn remove_dir_contained(path: &Path, root: &Path) -> HubResult<()> {
    let path = ensure_contained(path, root)?;
    std::fs::remove_dir_all(&path)
        .map_err(|err| HubError::internal(format!("cannot remove stale worktree: {err}")))
}

#[cfg(test)]
mod tests;
