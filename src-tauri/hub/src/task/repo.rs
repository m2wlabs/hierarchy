//! Task persistence. Every mutation of `tasks.state` goes through
//! [`crate::Hub::apply_event`].

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use super::{MergeStatus, Task};
use crate::actor::Actor;
use crate::error::HubResult;
use crate::ids::{PlanVersionId, ProjectId, TaskId};
use crate::state::{TaskEvent, TaskState};

const COLUMNS: &str = "id, phase_id, ordinal, title, description, state, version, \
    assigned_agent_id, rejection_count, block_reason, resume_to, merge_status, branch_name, \
    worktree_path, base_commit, head_commit, merge_commit, min_tier, required_capabilities_json, \
    required_evidence_json, lock_keys_json, touches_paths_json, created_at, updated_at, merge_error, \
    excluded_agent_id";

pub fn get(conn: &Connection, id: TaskId) -> HubResult<Option<Task>> {
    let sql = format!("SELECT {COLUMNS} FROM tasks WHERE id = ?1");
    Ok(conn
        .query_row(&sql, [id.to_string()], task_from_row)
        .optional()?)
}

/// All tasks of a plan version, ordered by stage/phase/task ordinal.
pub fn list_by_plan(conn: &Connection, plan: PlanVersionId) -> HubResult<Vec<Task>> {
    let sql = "SELECT t.id, t.phase_id, t.ordinal, t.title, t.description, t.state, t.version,
                t.assigned_agent_id, t.rejection_count, t.block_reason, t.resume_to,
                t.merge_status, t.branch_name, t.worktree_path, t.base_commit, t.head_commit,
                t.merge_commit, t.min_tier, t.required_capabilities_json,
                t.required_evidence_json, t.lock_keys_json, t.touches_paths_json,
                t.created_at, t.updated_at, t.merge_error, t.excluded_agent_id
         FROM tasks t
         JOIN phases ph ON ph.id = t.phase_id
         JOIN stages s ON s.id = ph.stage_id
         WHERE s.plan_version_id = ?1
         ORDER BY s.ordinal, ph.ordinal, t.ordinal";
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt
        .query_map([plan.to_string()], task_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// All tasks in one state (e.g. the review queue).
pub fn list_by_state(conn: &Connection, state: TaskState) -> HubResult<Vec<Task>> {
    let sql = format!("SELECT {COLUMNS} FROM tasks WHERE state = ?1 ORDER BY updated_at, id");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([state.as_str()], task_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// The plan version a task belongs to.
pub fn plan_version_of_task(conn: &Connection, task: TaskId) -> HubResult<Option<PlanVersionId>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT s.plan_version_id FROM tasks t
             JOIN phases ph ON ph.id = t.phase_id
             JOIN stages s ON s.id = ph.stage_id
             WHERE t.id = ?1",
            [task.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    Ok(raw.and_then(|raw| raw.parse().ok()))
}

/// The project and its status for a task.
pub fn project_of_task(conn: &Connection, task: TaskId) -> HubResult<Option<(ProjectId, String)>> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT p.id, p.status FROM tasks t
             JOIN phases ph ON ph.id = t.phase_id
             JOIN stages s ON s.id = ph.stage_id
             JOIN plan_versions pv ON pv.id = s.plan_version_id
             JOIN projects p ON p.id = pv.project_id
             WHERE t.id = ?1",
            [task.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(row.map(|(id, status)| (id.parse().expect("uuid"), status)))
}

/// Dependency ids of a task.
pub fn dependency_ids(conn: &Connection, task: TaskId) -> HubResult<Vec<TaskId>> {
    let mut stmt = conn.prepare(
        "SELECT depends_on_task_id FROM task_dependencies WHERE task_id = ?1 ORDER BY depends_on_task_id",
    )?;
    let rows = stmt
        .query_map([task.to_string()], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|raw| raw.parse().ok())
        .collect())
}

/// `(id, state, merge_status)` for every dependency.
pub fn dependency_status(
    conn: &Connection,
    task: TaskId,
) -> HubResult<Vec<(TaskId, TaskState, MergeStatus)>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.state, t.merge_status
         FROM task_dependencies d JOIN tasks t ON t.id = d.depends_on_task_id
         WHERE d.task_id = ?1",
    )?;
    let rows = stmt
        .query_map([task.to_string()], |row| {
            let id: String = row.get(0)?;
            let state: String = row.get(1)?;
            let merge: String = row.get(2)?;
            Ok((id, state, merge))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, state, merge)| {
            Some((id.parse().ok()?, state.parse().ok()?, merge.parse().ok()?))
        })
        .collect())
}

/// Distinct agent ids that touched this task (assignee, attempts, evidence).
pub fn agents_who_worked(conn: &Connection, task: TaskId) -> HubResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT agent FROM (
            SELECT assigned_agent_id AS agent FROM tasks WHERE id = ?1
            UNION SELECT agent_id FROM task_attempts WHERE task_id = ?1
            UNION SELECT agent_id FROM evidence WHERE task_id = ?1
         ) WHERE agent IS NOT NULL",
    )?;
    let rows = stmt
        .query_map([task.to_string()], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Tasks whose stored state does not match their latest transition.
/// Reported, never silently fixed.
pub fn inconsistent_tasks(conn: &Connection) -> HubResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT t.id FROM tasks t
         WHERE EXISTS (SELECT 1 FROM task_transitions tr WHERE tr.task_id = t.id)
           AND NOT EXISTS (
            SELECT 1 FROM task_transitions tr
            WHERE tr.id = (SELECT max(id) FROM task_transitions WHERE task_id = t.id)
              AND tr.to_state = t.state
         )
         ORDER BY t.id",
    )?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn has_evidence(conn: &Connection, task: TaskId) -> HubResult<bool> {
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM evidence WHERE task_id = ?1",
        [task.to_string()],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

/// Open an attempt for the current claim. Returns the attempt id.
pub fn open_attempt(
    tx: &Transaction<'_>,
    task: TaskId,
    agent_id: &str,
    base_commit: Option<&str>,
    now: i64,
) -> HubResult<String> {
    let attempt_no: i64 = tx.query_row(
        "SELECT coalesce(max(attempt_no), 0) + 1 FROM task_attempts WHERE task_id = ?1",
        [task.to_string()],
        |row| row.get(0),
    )?;
    let id = crate::ids::AttemptId::new().to_string();
    tx.execute(
        "INSERT INTO task_attempts
            (id, task_id, attempt_no, agent_id, started_at, base_commit)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, task.to_string(), attempt_no, agent_id, now, base_commit],
    )?;
    Ok(id)
}

/// Id and number of the still-open attempt, if any.
pub fn open_attempt_of(conn: &Connection, task: TaskId) -> HubResult<Option<(String, i64)>> {
    Ok(conn
        .query_row(
            "SELECT id, attempt_no FROM task_attempts
             WHERE task_id = ?1 AND ended_at IS NULL
             ORDER BY attempt_no DESC LIMIT 1",
            [task.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?)
}

/// Close the open attempt with its outcome and diagnostics.
pub fn close_attempt(
    tx: &Transaction<'_>,
    task: TaskId,
    end_reason: &str,
    head_commit: Option<&str>,
    diagnostic_json: Option<&str>,
    now: i64,
) -> HubResult<()> {
    tx.execute(
        "UPDATE task_attempts
         SET ended_at = ?2, end_reason = ?3,
             head_commit = coalesce(?4, head_commit),
             diagnostic_json = coalesce(?5, diagnostic_json)
         WHERE task_id = ?1 AND ended_at IS NULL",
        params![
            task.to_string(),
            now,
            end_reason,
            head_commit,
            diagnostic_json
        ],
    )?;
    Ok(())
}

/// One row of the transition history.
pub struct Transition<'a> {
    pub task_id: TaskId,
    pub from: TaskState,
    pub to: TaskState,
    pub event: TaskEvent,
    pub actor: &'a Actor,
    pub reason: Option<&'a str>,
    pub ts: i64,
}

/// Record a transition. Must run before the task row is updated: a database
/// trigger requires the matching row to exist.
pub fn insert_transition(tx: &Transaction<'_>, transition: &Transition<'_>) -> HubResult<i64> {
    tx.execute(
        "INSERT INTO task_transitions
            (task_id, from_state, to_state, event, actor_type, actor_id, reason, ts)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            transition.task_id.to_string(),
            transition.from.as_str(),
            transition.to.as_str(),
            transition.event.as_str(),
            transition.actor.kind.as_str(),
            transition.actor.id_str(),
            transition.reason,
            transition.ts
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Persist every mutable column of a task (definitional columns are untouched).
pub fn save(tx: &Transaction<'_>, task: &Task) -> HubResult<()> {
    tx.execute(
        "UPDATE tasks SET
            state = ?2, version = ?3, assigned_agent_id = ?4, rejection_count = ?5,
            block_reason = ?6, resume_to = ?7, merge_status = ?8, branch_name = ?9,
            worktree_path = ?10, base_commit = ?11, head_commit = ?12, merge_commit = ?13,
            updated_at = ?14, merge_error = ?15, excluded_agent_id = ?16
         WHERE id = ?1",
        params![
            task.id.to_string(),
            task.state.as_str(),
            task.version,
            task.assigned_agent_id.map(|id| id.to_string()),
            task.rejection_count,
            task.block_reason,
            task.resume_to.map(|state| state.as_str()),
            task.merge_status.as_str(),
            task.branch_name,
            task.worktree_path,
            task.base_commit,
            task.head_commit,
            task.merge_commit,
            task.updated_at,
            task.merge_error,
            task.excluded_agent_id.map(|id| id.to_string()),
        ],
    )?;
    Ok(())
}

fn task_from_row(row: &Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: parse_uuid(row.get::<_, String>(0)?, 0)?,
        phase_id: parse_uuid(row.get::<_, String>(1)?, 1)?,
        ordinal: row.get(2)?,
        title: row.get(3)?,
        description: row.get(4)?,
        state: parse_text(row.get::<_, String>(5)?, 5)?,
        version: row.get(6)?,
        assigned_agent_id: row
            .get::<_, Option<String>>(7)?
            .map(|raw| parse_uuid(raw, 7))
            .transpose()?,
        rejection_count: row.get(8)?,
        block_reason: row.get(9)?,
        resume_to: row
            .get::<_, Option<String>>(10)?
            .map(|raw| parse_text(raw, 10))
            .transpose()?,
        merge_status: parse_text(row.get::<_, String>(11)?, 11)?,
        branch_name: row.get(12)?,
        worktree_path: row.get(13)?,
        base_commit: row.get(14)?,
        head_commit: row.get(15)?,
        merge_commit: row.get(16)?,
        min_tier: parse_text(row.get::<_, String>(17)?, 17)?,
        required_capabilities_json: row.get(18)?,
        required_evidence_json: row.get(19)?,
        lock_keys_json: row.get(20)?,
        touches_paths_json: row.get(21)?,
        created_at: row.get(22)?,
        updated_at: row.get(23)?,
        merge_error: row.get(24)?,
        excluded_agent_id: row
            .get::<_, Option<String>>(25)?
            .map(|raw| parse_uuid(raw, 25))
            .transpose()?,
    })
}

/// One row of the append-only transition history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionRow {
    pub id: i64,
    pub from_state: String,
    pub to_state: String,
    pub event: String,
    pub actor_type: String,
    pub actor_id: Option<String>,
    pub reason: Option<String>,
    pub ts: i64,
}

/// Transition history of a task, oldest first.
pub fn transitions(conn: &Connection, task_id: TaskId) -> HubResult<Vec<TransitionRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, from_state, to_state, event, actor_type, actor_id, reason, ts
         FROM task_transitions WHERE task_id = ?1 ORDER BY id",
    )?;
    let rows = stmt
        .query_map([task_id.to_string()], |row| {
            Ok(TransitionRow {
                id: row.get(0)?,
                from_state: row.get(1)?,
                to_state: row.get(2)?,
                event: row.get(3)?,
                actor_type: row.get(4)?,
                actor_id: row.get(5)?,
                reason: row.get(6)?,
                ts: row.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// All tasks of a project (across its plan versions), ordered by plan/stage/
/// phase/task ordinal.
pub fn list_by_project(conn: &Connection, project_id: ProjectId) -> HubResult<Vec<Task>> {
    let sql = "SELECT t.id, t.phase_id, t.ordinal, t.title, t.description, t.state, t.version,
                t.assigned_agent_id, t.rejection_count, t.block_reason, t.resume_to,
                t.merge_status, t.branch_name, t.worktree_path, t.base_commit, t.head_commit,
                t.merge_commit, t.min_tier, t.required_capabilities_json,
                t.required_evidence_json, t.lock_keys_json, t.touches_paths_json,
                t.created_at, t.updated_at, t.merge_error, t.excluded_agent_id
         FROM tasks t
         JOIN phases ph ON ph.id = t.phase_id
         JOIN stages s ON s.id = ph.stage_id
         JOIN plan_versions pv ON pv.id = s.plan_version_id
         WHERE pv.project_id = ?1
         ORDER BY pv.version, s.ordinal, ph.ordinal, t.ordinal";
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt
        .query_map([project_id.to_string()], task_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn parse_uuid<T>(raw: String, column: usize) -> rusqlite::Result<T>
where
    T: std::str::FromStr<Err = uuid::Error>,
{
    raw.parse().map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(err),
        )
    })
}

fn parse_text<T>(raw: String, column: usize) -> rusqlite::Result<T>
where
    T: std::str::FromStr<Err = String>,
{
    raw.parse().map_err(|err: String| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
        )
    })
}
