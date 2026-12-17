//! Escalations: a task that loops past the rejection threshold is blocked and
//! escalated. In Phase 2 a human resolves it; leader routing is Phase 3/4.

use std::str::FromStr;

use rusqlite::params;
use serde_json::json;

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::ids::{EscalationId, TaskId};
use crate::state::{EventInput, TaskEvent, TaskState};
use crate::task::Task;
use crate::task::repo as task_repo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscalationAction {
    /// Clear the rejection counter.
    ResetCounter,
    /// Unassign the agent and send the task back to pending.
    Reassign,
    /// Only annotate the escalation; the task stays blocked.
    AmendFeedback,
    /// Lift a manual hold.
    CancelHold,
}

impl EscalationAction {
    pub fn as_str(self) -> &'static str {
        match self {
            EscalationAction::ResetCounter => "reset_counter",
            EscalationAction::Reassign => "reassign",
            EscalationAction::AmendFeedback => "amend_feedback",
            EscalationAction::CancelHold => "cancel_hold",
        }
    }
}

impl FromStr for EscalationAction {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "reset_counter" => Ok(EscalationAction::ResetCounter),
            "reassign" => Ok(EscalationAction::Reassign),
            "amend_feedback" => Ok(EscalationAction::AmendFeedback),
            "cancel_hold" => Ok(EscalationAction::CancelHold),
            other => Err(format!("unknown escalation action '{other}'")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Escalation {
    pub id: crate::ids::EscalationId,
    pub task_id: TaskId,
    pub level: String,
    pub status: String,
    pub created_at: i64,
    pub resolved_at: Option<i64>,
    pub resolution: Option<String>,
}

/// All escalations, oldest first.
pub fn list(conn: &rusqlite::Connection) -> HubResult<Vec<Escalation>> {
    let mut stmt = conn.prepare(
        "SELECT id, task_id, level, status, created_at, resolved_at, resolution
         FROM escalations ORDER BY created_at, id",
    )?;
    let rows = stmt
        .query_map([], |row| {
            let id: String = row.get(0)?;
            let task_id: String = row.get(1)?;
            Ok(Escalation {
                id: id.parse().map_err(|err| {
                    rusqlite::Error::FromSqlConversionFailure(
                        0,
                        rusqlite::types::Type::Text,
                        Box::new(err),
                    )
                })?,
                task_id: task_id.parse().map_err(|err| {
                    rusqlite::Error::FromSqlConversionFailure(
                        1,
                        rusqlite::types::Type::Text,
                        Box::new(err),
                    )
                })?,
                level: row.get(2)?,
                status: row.get(3)?,
                created_at: row.get(4)?,
                resolved_at: row.get(5)?,
                resolution: row.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Resolve an escalation as a human and (except for `amend_feedback`) resume
/// the task.
pub fn resolve(
    hub: &Hub,
    escalation_id: EscalationId,
    action: EscalationAction,
    note: Option<&str>,
    actor: &Actor,
) -> HubResult<Task> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "resolve escalation".into(),
            actor: actor.kind.as_str().into(),
        });
    }
    let now = hub.clock().now_ms();

    let (task_id, resume_to) = hub.db().write(|tx| {
        let (task_id, status): (String, String) = tx
            .query_row(
                "SELECT task_id, status FROM escalations WHERE id = ?1",
                [escalation_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|_| HubError::EscalationNotFound {
                id: escalation_id.to_string(),
            })?;
        if status != "open" {
            return Err(HubError::EscalationNotOpen {
                id: escalation_id.to_string(),
            });
        }
        let task_id: TaskId = task_id.parse().map_err(|_| {
            HubError::internal("escalation references an invalid task id")
        })?;
        let resume_to: Option<String> = tx.query_row(
            "SELECT resume_to FROM tasks WHERE id = ?1",
            [task_id.to_string()],
            |row| row.get(0),
        )?;

        match action {
            EscalationAction::ResetCounter => {
                tx.execute(
                    "UPDATE tasks SET rejection_count = 0 WHERE id = ?1",
                    [task_id.to_string()],
                )?;
            }
            EscalationAction::Reassign => {
                tx.execute(
                    "UPDATE tasks SET assigned_agent_id = NULL, resume_to = 'pending' WHERE id = ?1",
                    [task_id.to_string()],
                )?;
            }
            EscalationAction::AmendFeedback | EscalationAction::CancelHold => {}
        }

        tx.execute(
            "UPDATE escalations SET status = 'resolved', resolved_at = ?2, resolution = ?3
             WHERE id = ?1",
            params![
                escalation_id.to_string(),
                now,
                note.map(str::to_string).unwrap_or_else(|| action.as_str().to_string())
            ],
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, crate::audit::ActorType::Human, "escalation.resolved", "escalation")
                .entity_id(escalation_id.to_string())
                .payload(json!({ "action": action.as_str(), "note": note })),
        )?;
        Ok((task_id, resume_to))
    })?;

    if action == EscalationAction::AmendFeedback {
        return hub
            .db()
            .read(|conn| task_repo::get(conn, task_id))?
            .ok_or_else(|| HubError::TaskNotFound {
                id: task_id.to_string(),
            });
    }

    let resume_to = resume_to
        .as_deref()
        .and_then(|raw| raw.parse::<TaskState>().ok())
        .or(Some(TaskState::Pending));
    let result = hub.apply_event(
        task_id,
        TaskEvent::Resume,
        actor,
        EventInput {
            resume_to,
            reason: Some(format!("escalation:{}", action.as_str())),
            ..Default::default()
        },
    )?;
    Ok(result.task)
}
