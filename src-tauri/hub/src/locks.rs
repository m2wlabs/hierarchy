//! Resource and path locks.
//!
//! Tasks that share a `lock_key`, or whose `touches_paths` overlap, are
//! serialized: only one of them may hold the resource at a time.
//!
//! Stored keys are namespaced so a resource name can never collide with a path:
//! `res:<lock key>` and `path:<normalized path>`.

use globset::Glob;
use rusqlite::{Connection, Transaction, params};

use crate::Hub;
use crate::actor::Actor;
use crate::error::{HubError, HubResult};
use crate::ids::{PlanVersionId, TaskId};
use crate::task::{Task, repo as task_repo};

pub const RESOURCE_PREFIX: &str = "res:";
pub const PATH_PREFIX: &str = "path:";

/// All lock keys a task would hold: explicit resources plus its touched paths.
pub fn keys_for(task: &Task) -> Vec<String> {
    let mut keys: Vec<String> = task
        .lock_keys()
        .into_iter()
        .map(|key| format!("{RESOURCE_PREFIX}{}", key.trim()))
        .collect();
    keys.extend(
        task.touches_paths()
            .into_iter()
            .map(|path| format!("{PATH_PREFIX}{}", normalize_path(&path))),
    );
    keys.sort();
    keys.dedup();
    keys
}

/// Normalize a path for comparison: forward slashes, lowercase, no `./` or
/// trailing slash. Lowercasing also makes Windows case-insensitive paths
/// compare correctly on every platform.
pub fn normalize_path(path: &str) -> String {
    let mut path = path.trim().replace('\\', "/").to_lowercase();
    while path.starts_with("./") {
        path = path[2..].to_string();
    }
    while path.ends_with('/') && path.len() > 1 {
        path.pop();
    }
    path
}

/// Whether two stored lock keys conflict.
pub fn keys_conflict(a: &str, b: &str) -> bool {
    match (a.strip_prefix(PATH_PREFIX), b.strip_prefix(PATH_PREFIX)) {
        (Some(a), Some(b)) => paths_conflict(a, b),
        (Some(_), None) | (None, Some(_)) => false,
        (None, None) => a == b,
    }
}

/// Two paths conflict when they are equal, one contains the other, or a glob
/// on either side matches the other.
pub fn paths_conflict(a: &str, b: &str) -> bool {
    let a = normalize_path(a);
    let b = normalize_path(b);
    if a == b || is_prefix(&a, &b) || is_prefix(&b, &a) {
        return true;
    }
    glob_matches(&a, &b) || glob_matches(&b, &a)
}

fn is_prefix(prefix: &str, path: &str) -> bool {
    path.starts_with(prefix) && path[prefix.len()..].starts_with('/')
}

fn glob_matches(pattern: &str, candidate: &str) -> bool {
    if !pattern.contains(['*', '?', '[']) {
        return false;
    }
    Glob::new(pattern)
        .map(|glob| glob.compile_matcher().is_match(candidate))
        .unwrap_or(false)
}

/// A task currently holding a conflicting key, ignoring expired locks.
pub fn conflicting_holder(
    conn: &Connection,
    key: &str,
    task: TaskId,
    now: i64,
) -> HubResult<Option<TaskId>> {
    let mut stmt = conn.prepare(
        "SELECT lock_key, task_id FROM resource_locks
         WHERE (expires_at IS NULL OR expires_at > ?1) AND task_id <> ?2",
    )?;
    let rows = stmt
        .query_map(params![now, task.to_string()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .find(|(held, _)| keys_conflict(held, key))
        .and_then(|(_, holder)| holder.parse().ok()))
}

/// Acquire all locks for a task. Fails with `lock.contended` naming the holder.
pub fn acquire_in_tx(
    tx: &Transaction<'_>,
    task: &Task,
    now: i64,
    expires_at: Option<i64>,
) -> HubResult<()> {
    let keys = keys_for(task);
    for key in &keys {
        if let Some(holder) = conflicting_holder(tx, key, task.id, now)? {
            return Err(HubError::LockContended {
                lock_key: key.clone(),
                holder_task_id: holder.to_string(),
            });
        }
    }
    for key in keys {
        tx.execute(
            "INSERT INTO resource_locks (lock_key, task_id, acquired_at, expires_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(lock_key, task_id) DO UPDATE SET expires_at = excluded.expires_at",
            params![key, task.id.to_string(), now, expires_at],
        )?;
    }
    Ok(())
}

/// Release every lock held by a task. Idempotent.
pub fn release_in_tx(tx: &Transaction<'_>, task: TaskId) -> HubResult<()> {
    tx.execute(
        "DELETE FROM resource_locks WHERE task_id = ?1",
        [task.to_string()],
    )?;
    Ok(())
}

/// Set the expiry of every lock held by a task.
///
/// `Some(ts)` ties the locks to an active lease (claim, renew, fresh lease on
/// reject/conflict); `None` keeps them held without a clock while the task is
/// in review or waiting for its merge. Locks live until the task merges, is
/// released, or its lease expires while it is working.
pub fn set_expiry_in_tx(
    tx: &Transaction<'_>,
    task: TaskId,
    expires_at: Option<i64>,
) -> HubResult<()> {
    tx.execute(
        "UPDATE resource_locks SET expires_at = ?2 WHERE task_id = ?1",
        params![task.to_string(), expires_at],
    )?;
    Ok(())
}

/// Drop locks whose expiry has passed (called by the lease sweeper).
pub fn purge_expired_in_tx(tx: &Transaction<'_>, now: i64) -> HubResult<usize> {
    Ok(tx.execute(
        "DELETE FROM resource_locks WHERE expires_at IS NOT NULL AND expires_at <= ?1",
        [now],
    )?)
}

/// Pending tasks in a plan that are ready to claim right now.
///
/// Filters on dependencies (approved + merged), project status, lock
/// contention, and - for agent callers - tier and declared capabilities.
pub fn available_tasks(
    hub: &Hub,
    plan: PlanVersionId,
    actor: Option<&Actor>,
) -> HubResult<Vec<Task>> {
    let now = hub.clock().now_ms();
    hub.db().read(|conn| {
        let tasks = task_repo::list_by_plan(conn, plan)?;
        let mut available = Vec::new();
        for task in tasks {
            if task.state != crate::state::TaskState::Pending {
                continue;
            }
            let deps_ready =
                task_repo::dependency_status(conn, task.id)?
                    .iter()
                    .all(|(_, state, merge)| {
                        *state == crate::state::TaskState::Approved
                            && *merge == crate::task::MergeStatus::Merged
                    });
            if !deps_ready {
                continue;
            }
            if let Some((_, status)) = task_repo::project_of_task(conn, task.id)?
                && status != "active"
            {
                continue;
            }
            let mut contended = false;
            for key in keys_for(&task) {
                if conflicting_holder(conn, &key, task.id, now)?.is_some() {
                    contended = true;
                    break;
                }
            }
            if contended {
                continue;
            }
            if let Some(actor) = actor
                && actor.is_agent()
            {
                if !actor
                    .tier
                    .map(|tier| tier.meets(task.min_tier))
                    .unwrap_or(false)
                {
                    continue;
                }
                let required = task.required_capabilities();
                if !required.is_empty() {
                    let declared: Vec<String> = match actor.id_str() {
                        Some(id) => conn
                            .query_row(
                                "SELECT declared_capabilities_json FROM agents WHERE id = ?1",
                                [id],
                                |row| row.get::<_, String>(0),
                            )
                            .ok()
                            .and_then(|json| serde_json::from_str(&json).ok())
                            .unwrap_or_default(),
                        None => Vec::new(),
                    };
                    if required.iter().any(|cap| !declared.contains(cap)) {
                        continue;
                    }
                }
            }
            available.push(task);
        }
        Ok(available)
    })
}

/// Current lock holders for a task (for the UI).
pub fn held_by(conn: &Connection, task: TaskId) -> HubResult<Vec<String>> {
    let mut stmt =
        conn.prepare("SELECT lock_key FROM resource_locks WHERE task_id = ?1 ORDER BY lock_key")?;
    let rows = stmt
        .query_map([task.to_string()], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Test/UI helper: the active lock rows.
pub fn all(conn: &Connection) -> HubResult<Vec<(String, String)>> {
    let mut stmt =
        conn.prepare("SELECT lock_key, task_id FROM resource_locks ORDER BY lock_key")?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests;
