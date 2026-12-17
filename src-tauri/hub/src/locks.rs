//! Resource and path locks.
//!
//! Tasks that share a `lock_key`, or whose `touches_paths` overlap, are
//! serialized: only one of them may hold the resource at a time.
//!
//! Stored keys are namespaced so a resource name can never collide with a path:
//! `res:<lock key>` and `path:<normalized path>`.

use globset::Glob;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::Hub;
use crate::actor::Actor;
use crate::error::{HubError, HubResult};
use crate::ids::{PlanVersionId, TaskId};
use crate::task::{Task, parse_json_string_list};

pub const RESOURCE_PREFIX: &str = "res:";
pub const PATH_PREFIX: &str = "path:";

/// All lock keys from parsed parts: explicit resources plus touched paths.
pub fn keys_from_parts(lock_keys: &[String], touches_paths: &[String]) -> Vec<String> {
    let mut keys: Vec<String> = lock_keys
        .iter()
        .map(|key| format!("{RESOURCE_PREFIX}{}", key.trim()))
        .collect();
    keys.extend(
        touches_paths
            .iter()
            .map(|path| format!("{PATH_PREFIX}{}", normalize_path(path))),
    );
    keys.sort();
    keys.dedup();
    keys
}

/// All lock keys a task would hold: explicit resources plus its touched paths.
pub fn keys_for(task: &Task) -> Vec<String> {
    keys_from_parts(&task.lock_keys(), &task.touches_paths())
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

/// Compact description of a task that an agent may claim now.
///
/// `get_task_context` returns the full definition (evidence requirements,
/// resources, worktree, dependencies) for one task; the available list stays
/// small so a 10k-task plan answers in well under 50 ms (P2-13).
#[derive(Debug, Clone, PartialEq)]
pub struct AvailableTask {
    pub id: TaskId,
    pub title: String,
    pub version: i64,
}

/// Pending tasks in a plan that are ready to claim right now.
///
/// Filters on dependencies (approved + merged), project status, lock
/// contention, and - for agent callers - tier and declared capabilities.
/// Filtering that SQL can do (pending state, dependency readiness, ordering)
/// runs in SQLite before any row is materialized; only the compact columns
/// needed for the remaining Rust checks are selected.
pub fn available_tasks(
    hub: &Hub,
    plan: PlanVersionId,
    actor: Option<&Actor>,
) -> HubResult<Vec<AvailableTask>> {
    let now = hub.clock().now_ms();
    hub.db().read(|conn| {
        // Every task in the plan shares one project; a non-active project has
        // no available tasks.
        let project_status: Option<String> = conn
            .query_row(
                "SELECT p.status FROM plan_versions pv
                 JOIN projects p ON p.id = pv.project_id
                 WHERE pv.id = ?1",
                [plan.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        if project_status.as_deref() != Some("active") {
            return Ok(Vec::new());
        }

        let plan_key = plan.to_string();
        let any_dependencies: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM task_dependencies)",
            [],
            |row| row.get(0),
        )?;
        let has_dependencies = any_dependencies
            && conn.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM task_dependencies d
                    JOIN tasks t ON t.id = d.task_id
                    JOIN phases ph ON ph.id = t.phase_id
                    JOIN stages s ON s.id = ph.stage_id
                    WHERE s.plan_version_id = ?1
                 )",
                [plan_key.clone()],
                |row| row.get(0),
            )?;

        let holders: Vec<(String, TaskId)> = {
            let mut stmt = conn.prepare(
                "SELECT lock_key, task_id FROM resource_locks
                 WHERE expires_at IS NULL OR expires_at > ?1",
            )?;
            let rows = stmt.query_map([now], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut holders = Vec::new();
            for row in rows {
                let (key, holder) = row?;
                if let Ok(holder) = holder.parse::<TaskId>() {
                    holders.push((key, holder));
                }
            }
            holders
        };

        let is_agent = actor.map(|actor| actor.is_agent()).unwrap_or(false);
        // Declared capabilities are read once. When empty, only tasks with no
        // required capabilities can match (`= '[]'`); otherwise non-empty
        // requirements are checked against the declared list in SQL.
        let declared_capabilities: Vec<String> = if is_agent {
            let raw: Option<String> = match actor.and_then(Actor::id_str) {
                Some(id) => conn
                    .query_row(
                        "SELECT declared_capabilities_json FROM agents WHERE id = ?1",
                        [id],
                        |row| row.get(0),
                    )
                    .optional()?,
                None => None,
            };
            raw.and_then(|json| serde_json::from_str(&json).ok())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let check_locks = !holders.is_empty();

        // CROSS JOIN fixes the join order to stage -> phase -> task so SQLite
        // walks the (plan_version_id, ordinal), (stage_id, ordinal) and
        // (phase_id, ordinal) unique indexes in order: no temp B-tree sort.
        let mut sql = String::from("SELECT t.id, t.title, t.version");
        if check_locks {
            sql.push_str(", t.lock_keys_json, t.touches_paths_json");
        }
        sql.push_str(
            " FROM stages s
              CROSS JOIN phases ph
              CROSS JOIN tasks t
              WHERE s.plan_version_id = ?1
                AND ph.stage_id = s.id
                AND t.phase_id = ph.id
                AND t.state = 'pending'",
        );
        if let Some(actor) = actor
            && is_agent
        {
            match actor.tier {
                Some(tier) => {
                    let allowed: Vec<&str> = [
                        crate::tier::Tier::Worker,
                        crate::tier::Tier::Specialist,
                        crate::tier::Tier::Reviewer,
                        crate::tier::Tier::Leader,
                    ]
                    .into_iter()
                    .filter(|min_tier| tier.meets(*min_tier))
                    .map(|min_tier| min_tier.as_str())
                    .collect();
                    sql.push_str(" AND t.min_tier IN (");
                    for (index, min_tier) in allowed.iter().enumerate() {
                        if index > 0 {
                            sql.push(',');
                        }
                        sql.push('\'');
                        sql.push_str(min_tier);
                        sql.push('\'');
                    }
                    sql.push(')');
                }
                None => sql.push_str(" AND 0"),
            }
            if declared_capabilities.is_empty() {
                sql.push_str(" AND t.required_capabilities_json = '[]'");
            } else {
                sql.push_str(
                    " AND (t.required_capabilities_json = '[]'
                          OR NOT EXISTS (
                              SELECT 1 FROM json_each(t.required_capabilities_json) AS req
                              WHERE req.value NOT IN (SELECT value FROM json_each(?2))
                          ))",
                );
            }
        }
        if has_dependencies {
            sql.push_str(
                " AND NOT EXISTS (
                    SELECT 1 FROM task_dependencies d
                    JOIN tasks dep ON dep.id = d.depends_on_task_id
                    WHERE d.task_id = t.id
                      AND (dep.state <> 'approved' OR dep.merge_status <> 'merged')
                 )",
            );
        }
        sql.push_str(" ORDER BY s.ordinal, ph.ordinal, t.ordinal");

        let mut stmt = conn.prepare(&sql)?;
        let mut params: Vec<String> = vec![plan_key];
        if is_agent && !declared_capabilities.is_empty() {
            let caps =
                serde_json::to_string(&declared_capabilities).unwrap_or_else(|_| "[]".into());
            params.push(caps);
        }
        let mut rows = stmt.query(rusqlite::params_from_iter(params))?;
        let mut available = Vec::new();
        while let Some(row) = rows.next()? {
            // Borrow the id and integer directly: no intermediate allocations
            // on this hot 10k-row loop.
            let id = parse_id::<TaskId>(row_text(row, 0)?)?;
            let title = row_text(row, 1)?.to_owned();
            let version = row_int(row, 2)?;

            if check_locks {
                let base = 3;
                let lock_keys = parse_json_string_list(row_text(row, base)?);
                let touches_paths = parse_json_string_list(row_text(row, base + 1)?);
                let contended = keys_from_parts(&lock_keys, &touches_paths)
                    .iter()
                    .any(|key| {
                        holders
                            .iter()
                            .any(|(held, holder)| *holder != id && keys_conflict(held, key))
                    });
                if contended {
                    continue;
                }
            }

            available.push(AvailableTask { id, title, version });
        }
        Ok(available)
    })
}

fn row_text<'a>(row: &'a rusqlite::Row<'_>, index: usize) -> HubResult<&'a str> {
    match row.get_ref(index)? {
        ValueRef::Text(bytes) => std::str::from_utf8(bytes).map_err(|err| HubError::DbCorrupt {
            message: format!("invalid UTF-8 in column {index}: {err}"),
        }),
        other => Err(HubError::DbCorrupt {
            message: format!("expected text in column {index}, found {other:?}"),
        }),
    }
}

fn row_int(row: &rusqlite::Row<'_>, index: usize) -> HubResult<i64> {
    match row.get_ref(index)? {
        ValueRef::Integer(value) => Ok(value),
        other => Err(HubError::DbCorrupt {
            message: format!("expected integer in column {index}, found {other:?}"),
        }),
    }
}

fn parse_id<T>(raw: &str) -> HubResult<T>
where
    T: std::str::FromStr,
{
    raw.parse().map_err(|_| HubError::DbCorrupt {
        message: format!("invalid id '{raw}' in tasks table"),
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
