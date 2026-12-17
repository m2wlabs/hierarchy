//! Lease expiry, crash recovery and diagnostics capture.
//!
//! Everything here takes time explicitly so tests drive it with a `FakeClock`.

use std::path::Path;
use std::time::Duration;

use serde_json::json;

use crate::Hub;
use crate::actor::Actor;
use crate::error::HubResult;
use crate::git;
use crate::ids::TaskId;
use crate::state::{EventInput, TaskEvent};
use crate::task::{Task, repo};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RecoveryReport {
    pub expired_leases: Vec<String>,
    pub orphan_worktrees: Vec<String>,
    /// Tasks whose stored state does not match their latest transition.
    /// Reported, never silently fixed.
    pub inconsistent_tasks: Vec<String>,
    /// Approved tasks whose pending or failed merge was retried at startup.
    pub merge_retries: Vec<String>,
}

/// Expire every due lease. Returns the tasks that were reclaimed.
pub fn sweep(hub: &Hub, now: i64) -> HubResult<Vec<TaskId>> {
    let due: Vec<(String, String)> = hub.db().read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT l.task_id, t.state FROM leases l JOIN tasks t ON t.id = l.task_id
             WHERE l.released_at IS NULL AND l.expires_at <= ?1
             ORDER BY l.expires_at",
        )?;
        let rows = stmt
            .query_map([now], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })?;

    let mut expired = Vec::new();
    for (raw, state) in due {
        let Ok(task_id) = raw.parse::<TaskId>() else {
            continue;
        };
        // Only working tasks can expire. A lease on any other state is
        // orphaned (for example a legacy row from before pause released
        // leases): close it once and quietly instead of warning every sweep.
        if !matches!(state.as_str(), "claimed" | "in_progress") {
            hub.db().write(|tx| {
                let changed = tx.execute(
                    "UPDATE leases SET released_at = ?2, release_reason = 'orphaned'
                     WHERE task_id = ?1 AND released_at IS NULL",
                    rusqlite::params![task_id.to_string(), now],
                )?;
                if changed > 0 {
                    crate::audit::append(
                        tx,
                        crate::audit::AuditEntry::new(
                            now,
                            crate::audit::ActorType::System,
                            "lease.orphaned",
                            "task",
                        )
                        .entity_id(task_id.to_string())
                        .payload(json!({ "state": state })),
                    )?;
                }
                Ok(())
            })?;
            tracing::debug!(task = %task_id, state = %state, "closed orphaned lease");
            continue;
        }
        let task = hub.db().read(|conn| repo::get(conn, task_id))?;
        let Some(task) = task else { continue };

        let attempt_no = hub
            .db()
            .read(|conn| repo::open_attempt_of(conn, task_id))?
            .map(|(_, number)| number)
            .unwrap_or(0);
        // Git work can be slow: capture it outside the DB transaction.
        let (head_commit, diagnostic_json) = capture_diagnostics(&task, attempt_no, hub.data_dir());

        let outcome = hub.apply_event(
            task_id,
            TaskEvent::LeaseExpired,
            &Actor::system(),
            EventInput {
                reason: Some("lease_expired".into()),
                head_commit,
                diagnostic_json,
                ..Default::default()
            },
        );
        match outcome {
            Ok(_) => expired.push(task_id),
            Err(err) => {
                // The lease may have been released between the read and now
                // (a pause or release raced the sweep). Only warn when the
                // lease is somehow still active.
                let still_active = hub
                    .db()
                    .read(|conn| crate::lease::active_for_task(conn, task_id))
                    .ok()
                    .flatten()
                    .is_some();
                if still_active {
                    tracing::warn!(task = %task_id, error = %err, "lease expiry skipped");
                } else {
                    tracing::debug!(task = %task_id, error = %err, "lease already released before sweep");
                }
            }
        }
    }
    // Expired locks are free resources again.
    hub.db()
        .write(|tx| crate::locks::purge_expired_in_tx(tx, now))?;
    Ok(expired)
}

/// Preserve partial work before a lease expires.
///
/// If the task has a worktree, uncommitted changes are committed as a WIP
/// commit on the task branch and the diff stat is recorded. The WIP commit is
/// Hub-authored, so it ignores the user's signing and hook configuration. A
/// failed add/commit is recorded in `diagnostic_json` (`wipCommitError`), never
/// silently dropped. Returns `(head_commit, diagnostic_json)`.
pub fn capture_diagnostics(
    task: &Task,
    attempt_no: i64,
    data_dir: &Path,
) -> (Option<String>, Option<String>) {
    let mut diagnostic = json!({
        "attemptNo": attempt_no,
        "worktreePath": task.worktree_path,
        "baseCommit": task.base_commit,
        "diffStat": null,
    });

    let Some(path) = task.worktree_path.as_deref() else {
        return (None, Some(diagnostic.to_string()));
    };
    let path = Path::new(path);
    if !path.is_dir() {
        return (None, Some(diagnostic.to_string()));
    }

    let mut wip_error: Option<String> = None;
    match git::hooks_bypass_dir(data_dir) {
        Err(err) => wip_error = Some(err.to_string()),
        Ok(hooks_dir) => {
            let staged = git::run(path, &["add", "-A"]);
            let dirty = match &staged {
                Ok(output) if output.success() => {
                    match git::run(path, &["status", "--porcelain"]) {
                        Ok(status) if status.success() => Ok(!status.stdout.is_empty()),
                        Ok(status) => Err(format!(
                            "git status failed: {}",
                            if status.stderr.is_empty() {
                                "unknown error".to_string()
                            } else {
                                status.stderr.clone()
                            }
                        )),
                        Err(err) => Err(err.to_string()),
                    }
                }
                Ok(output) => Err(format!(
                    "git add failed: {}",
                    if output.stderr.is_empty() {
                        "unknown error".to_string()
                    } else {
                        output.stderr.clone()
                    }
                )),
                Err(err) => Err(err.to_string()),
            };
            match dirty {
                Err(err) => wip_error = Some(err),
                Ok(true) => {
                    let message = format!("WIP: lease expired (attempt {attempt_no})");
                    match git::run_hub_authored(
                        path,
                        &hooks_dir,
                        &["commit", "-q", "--no-verify", "-m", &message],
                    ) {
                        Ok(output) if output.success() => {}
                        Ok(output) => {
                            wip_error = Some(format!(
                                "git commit failed: {}",
                                if output.stderr.is_empty() {
                                    "unknown error".to_string()
                                } else {
                                    output.stderr
                                }
                            ));
                        }
                        Err(err) => wip_error = Some(err.to_string()),
                    }
                }
                Ok(false) => {}
            }
        }
    }
    if let Some(err) = wip_error {
        diagnostic["wipCommitError"] = json!(err);
    }

    let head = git::run(path, &["rev-parse", "HEAD"])
        .ok()
        .map(|output| output.stdout)
        .filter(|head| !head.is_empty());
    let base = task.base_commit.as_deref().unwrap_or("HEAD~1");
    let diff_stat = git::run(path, &["diff", "--stat", base, "HEAD"])
        .map(|output| output.stdout)
        .unwrap_or_default();
    diagnostic["diffStat"] = json!(diff_stat);
    (head, Some(diagnostic.to_string()))
}

/// Startup recovery: reclaim expired leases, reconcile worktrees against the
/// database, and report tasks stuck mid-transition. Nothing is deleted.
pub fn recover(hub: &Hub) -> HubResult<RecoveryReport> {
    let now = hub.clock().now_ms();
    let expired = sweep(hub, now)?;
    let orphan_worktrees = orphan_worktrees(hub)?;
    let inconsistent_tasks = hub.db().read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT t.id FROM tasks t
             WHERE EXISTS (SELECT 1 FROM task_transitions tr WHERE tr.task_id = t.id)
               AND NOT EXISTS (
                SELECT 1 FROM task_transitions tr
                WHERE tr.id = (SELECT max(id) FROM task_transitions WHERE task_id = t.id)
                  AND tr.to_state = t.state
             )",
        )?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })?;

    let merge_retries = retry_pending_merges(hub);

    Ok(RecoveryReport {
        expired_leases: expired.into_iter().map(|id| id.to_string()).collect(),
        orphan_worktrees,
        inconsistent_tasks,
        merge_retries,
    })
}

/// Retry every approved task whose merge is still pending or failed. A failed
/// retry is recorded again by `merge_approved_task` and reported, never lost.
fn retry_pending_merges(hub: &Hub) -> Vec<String> {
    let pending: Vec<String> = hub
        .db()
        .read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id FROM tasks
                 WHERE state = 'approved' AND merge_status IN ('pending', 'failed')
                   AND branch_name IS NOT NULL
                 ORDER BY updated_at, id",
            )?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .unwrap_or_default();
    let mut retried = Vec::new();
    for raw in pending {
        let Ok(task_id) = raw.parse::<TaskId>() else {
            continue;
        };
        match crate::git::merge::merge_approved_task(hub, task_id) {
            Ok(outcome) => {
                tracing::info!(task = %task_id, merged = outcome.merged, "startup recovery retried merge");
            }
            Err(err) => {
                tracing::warn!(task = %task_id, error = %err, "startup recovery merge retry failed");
            }
        }
        retried.push(task_id.to_string());
    }
    retried
}

fn orphan_worktrees(hub: &Hub) -> HubResult<Vec<String>> {
    let root = hub.data_dir().join("worktrees");
    if !root.is_dir() {
        return Ok(Vec::new());
    }

    let known: Vec<String> = hub.db().read(|conn| {
        let mut stmt =
            conn.prepare("SELECT worktree_path FROM tasks WHERE worktree_path IS NOT NULL")?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })?;

    let mut orphans = Vec::new();
    let project_entries = std::fs::read_dir(&root)
        .map_err(|err| crate::error::HubError::internal(err.to_string()))?;
    for project in project_entries {
        let project = project.map_err(|err| crate::error::HubError::internal(err.to_string()))?;
        if !project.path().is_dir() {
            continue;
        }
        let task_entries = std::fs::read_dir(project.path())
            .map_err(|err| crate::error::HubError::internal(err.to_string()))?;
        for task in task_entries {
            let task = task.map_err(|err| crate::error::HubError::internal(err.to_string()))?;
            let path = task.path().to_string_lossy().into_owned();
            // The integration worktree is bookkeeping, not a task worktree.
            if task.file_name().to_string_lossy() == "_integration" {
                continue;
            }
            if task.path().is_dir() && !known.contains(&path) {
                orphans.push(path);
            }
        }
    }
    Ok(orphans)
}

/// Sleep-based sweeper for the desktop shell (not used in tests).
pub async fn run_sweeper(hub: std::sync::Arc<Hub>, interval: Duration) {
    let mut ticker = tokio::time::interval(interval);
    loop {
        ticker.tick().await;
        let now = hub.clock().now_ms();
        if let Err(err) = sweep(&hub, now) {
            tracing::warn!(error = %err, "lease sweep failed");
        }
    }
}
