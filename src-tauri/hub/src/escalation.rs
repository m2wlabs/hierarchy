//! Escalations and the leader -> human ladder (Phase 3).
//!
//! Level 1 (`leader`) is an eligible Leader agent that never worked the task.
//! Level 2 (`human`) is the Human Sovereign. Leaders cannot approve tasks,
//! waive hooks or edit the plan; they can send a task back with guidance,
//! reassign (excluding the failing agent), or request a human.

use std::str::FromStr;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::{AgentId, EscalationId, TaskId};
use crate::state::{EventInput, TaskEvent, TaskState};
use crate::task::Task;
use crate::task::repo as task_repo;
use crate::tier::Tier;

pub const LEADER_TIMEOUT_KEY: &str = "escalation.leader_timeout_minutes";
pub const DEFAULT_LEADER_TIMEOUT_MINUTES: i64 = 60;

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
    pub id: EscalationId,
    pub task_id: TaskId,
    pub level: String,
    pub status: String,
    pub created_at: i64,
    pub resolved_at: Option<i64>,
    pub resolution: Option<String>,
    pub reason: Option<String>,
    pub leader_agent_id: Option<String>,
    pub deadline_at: Option<i64>,
}

pub fn list(conn: &Connection) -> HubResult<Vec<Escalation>> {
    let mut stmt = conn.prepare(
        "SELECT id, task_id, level, status, created_at, resolved_at, resolution,
                reason, leader_agent_id, deadline_at
         FROM escalations ORDER BY created_at, id",
    )?;
    let rows = stmt
        .query_map([], escalation_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get(conn: &Connection, id: EscalationId) -> HubResult<Option<Escalation>> {
    Ok(conn
        .query_row(
            "SELECT id, task_id, level, status, created_at, resolved_at, resolution,
                    reason, leader_agent_id, deadline_at
             FROM escalations WHERE id = ?1",
            [id.to_string()],
            escalation_from_row,
        )
        .optional()?)
}

fn escalation_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Escalation> {
    Ok(Escalation {
        id: row.get::<_, String>(0)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?,
        task_id: row.get::<_, String>(1)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(err))
        })?,
        level: row.get(2)?,
        status: row.get(3)?,
        created_at: row.get(4)?,
        resolved_at: row.get(5)?,
        resolution: row.get(6)?,
        reason: row.get(7)?,
        leader_agent_id: row.get(8)?,
        deadline_at: row.get(9)?,
    })
}

fn setting_timeout_minutes(conn: &Connection) -> i64 {
    match crate::settings::get_in_conn(
        conn,
        crate::settings::Scope::Computer,
        None,
        LEADER_TIMEOUT_KEY,
    ) {
        Ok(Some(serde_json::Value::Number(number))) => number
            .as_i64()
            .unwrap_or(DEFAULT_LEADER_TIMEOUT_MINUTES)
            .max(1),
        _ => DEFAULT_LEADER_TIMEOUT_MINUTES,
    }
}

#[derive(Debug, Clone)]
pub struct OpenedEscalation {
    pub id: EscalationId,
    pub level: String,
    pub leader_agent_id: Option<String>,
    pub deadline_at: Option<i64>,
    pub reason: String,
}

/// Choose the escalation level inside a transaction. A reason that already
/// had a resolved leader-level escalation goes straight to a human ("another
/// full threshold of failures"), as does a review with no eligible leader.
pub fn choose_level_in_tx(
    tx: &Connection,
    task_id: TaskId,
    reason: &str,
    exclude_agent: Option<AgentId>,
) -> HubResult<(String, Option<String>, Option<i64>)> {
    if reason == "no_eligible_reviewer" || reason == "review_lease_abandoned" {
        return Ok(("human".into(), None, None));
    }
    let prior_leader_resolved: i64 = tx.query_row(
        "SELECT count(*) FROM escalations WHERE task_id = ?1 AND status = 'resolved'
           AND level = 'leader' AND reason = ?2",
        params![task_id.to_string(), reason],
        |row| row.get(0),
    )?;
    if prior_leader_resolved > 0 {
        return Ok(("human".into(), None, None));
    }
    let worker = task_repo::get(tx, task_id)?.and_then(|task| task.assigned_agent_id);
    let worked = task_repo::agents_who_worked(tx, task_id)?;
    let mut stmt = tx.prepare(
        "SELECT id FROM agents WHERE status = 'active' AND tier IN ('leader')
         ORDER BY created_at, id",
    )?;
    let agents = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    for raw in agents {
        if worker.map(|id| id.to_string()).as_deref() == Some(raw.as_str()) {
            continue;
        }
        if exclude_agent.map(|id| id.to_string()).as_deref() == Some(raw.as_str()) {
            continue;
        }
        if worked.contains(&raw) {
            continue;
        }
        if raw.parse::<AgentId>().is_ok() {
            return Ok(("leader".into(), Some(raw), None));
        }
    }
    Ok(("human".into(), None, None))
}

/// Insert an escalation row and audit it inside the caller's transaction.
pub fn open_in_tx(
    tx: &rusqlite::Transaction<'_>,
    task_id: TaskId,
    reason: &str,
    exclude_agent: Option<AgentId>,
    now: i64,
) -> HubResult<OpenedEscalation> {
    let (level, leader_agent_id, _) = choose_level_in_tx(tx, task_id, reason, exclude_agent)?;
    let deadline_at = if level == "leader" {
        Some(now + setting_timeout_minutes(tx) * 60_000)
    } else {
        None
    };
    let id = EscalationId::new();
    tx.execute(
        "INSERT INTO escalations
            (id, task_id, level, status, created_at, reason, leader_agent_id, deadline_at)
         VALUES (?1, ?2, ?3, 'open', ?4, ?5, ?6, ?7)",
        params![
            id.to_string(),
            task_id.to_string(),
            level,
            now,
            reason,
            leader_agent_id,
            deadline_at
        ],
    )?;
    audit::append(
        tx,
        AuditEntry::new(now, ActorType::System, "escalation.opened", "task")
            .entity_id(task_id.to_string())
            .payload(json!({
                "escalationId": id.to_string(),
                "level": level,
                "reason": reason,
                "leaderAgentId": leader_agent_id,
                "deadlineAt": deadline_at,
            })),
    )?;
    Ok(OpenedEscalation {
        id,
        level,
        leader_agent_id,
        deadline_at,
        reason: reason.to_string(),
    })
}

/// Open an escalation from a service (validation loop, no eligible reviewer,
/// abandoned review leases). Blocks the task with `blocked(escalated)` unless
/// it is already blocked/approved.
pub fn open_escalation(
    hub: &Hub,
    task_id: TaskId,
    reason: &str,
    exclude_agent: Option<AgentId>,
) -> HubResult<Escalation> {
    let now = hub.clock().now_ms();
    let opened = hub
        .db()
        .write(|tx| open_in_tx(tx, task_id, reason, exclude_agent, now))?;
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    if !matches!(task.state, TaskState::Blocked | TaskState::Approved)
        && let Err(err) = hub.apply_event(
            task_id,
            TaskEvent::Hold,
            &Actor::system(),
            EventInput {
                reason: Some("escalated".into()),
                ..Default::default()
            },
        )
    {
        tracing::warn!(task = %task_id, error = %err, "could not block task for escalation");
    }
    hub.events().publish(HubEvent::new(
        now,
        "escalation.opened",
        EntityRef::new("task", task_id.to_string()),
        json!({
            "taskId": task_id.to_string(),
            "escalationId": opened.id.to_string(),
            "level": opened.level,
            "reason": opened.reason,
            "leaderAgentId": opened.leader_agent_id,
            "deadlineAt": opened.deadline_at,
        }),
    ));
    let escalation = hub
        .db()
        .read(|conn| get(conn, opened.id))?
        .ok_or_else(|| HubError::internal("escalation disappeared"))?;
    Ok(escalation)
}

/// Escalations visible to `actor`: humans see all, leaders see the open ones
/// assigned to them (and any unassigned human-level ones).
pub fn list_for_actor(
    hub: &Hub,
    actor: &Actor,
    include_resolved: bool,
) -> HubResult<Vec<Escalation>> {
    let all = hub.db().read(list)?;
    if actor.is_human() {
        return Ok(all
            .into_iter()
            .filter(|escalation| include_resolved || escalation.status == "open")
            .collect());
    }
    let actor_id = actor.id_str().unwrap_or_default();
    Ok(all
        .into_iter()
        .filter(|escalation| escalation.status == "open")
        .filter(|escalation| {
            escalation.leader_agent_id.as_deref() == Some(actor_id) || escalation.level == "human"
        })
        .collect())
}

fn require_can_resolve(actor: &Actor, escalation: &Escalation) -> HubResult<()> {
    if actor.is_human() {
        return Ok(());
    }
    if actor.is_agent()
        && escalation.level == "leader"
        && escalation.leader_agent_id.as_deref() == actor.id_str()
    {
        return Ok(());
    }
    Err(HubError::Forbidden {
        action: "resolve escalation".into(),
        actor: actor.kind.as_str().into(),
    })
}

fn insert_guidance_in_tx(
    tx: &Connection,
    task_id: TaskId,
    escalation_id: EscalationId,
    guidance: &str,
    actor: &Actor,
    now: i64,
) -> HubResult<()> {
    let guidance = guidance.trim();
    if guidance.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("guidance".into()),
            message: "send_back_with_guidance needs non-empty guidance".into(),
        });
    }
    tx.execute(
        "INSERT INTO task_guidance (id, task_id, escalation_id, guidance, created_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            crate::ids::AuditId::new().to_string(),
            task_id.to_string(),
            escalation_id.to_string(),
            guidance,
            actor.id_str().unwrap_or("human"),
            now
        ],
    )?;
    Ok(())
}

/// Resolve an escalation as a human (Phase 2 actions still work) or as the
/// assigned leader (`send_back_with_guidance`, `reassign`, `request_human`).
pub fn resolve_escalation(
    hub: &Hub,
    escalation_id: EscalationId,
    action: &str,
    guidance: Option<&str>,
    actor: &Actor,
) -> HubResult<Task> {
    let now = hub.clock().now_ms();
    let escalation = hub
        .db()
        .read(|conn| get(conn, escalation_id))?
        .ok_or_else(|| HubError::EscalationNotFound {
            id: escalation_id.to_string(),
        })?;
    if escalation.status != "open" {
        return Err(HubError::EscalationNotOpen {
            id: escalation_id.to_string(),
        });
    }
    require_can_resolve(actor, &escalation)?;
    let task_id = escalation.task_id;

    // Leader can hand the escalation to the human level.
    if action == "request_human" {
        if !actor.is_agent() {
            return Err(HubError::InvalidInput {
                field: Some("action".into()),
                message: "only a leader can request a human".into(),
            });
        }
        hub.db().write(|tx| {
            tx.execute(
                "UPDATE escalations SET level = 'human', leader_agent_id = NULL, deadline_at = NULL
                 WHERE id = ?1",
                [escalation_id.to_string()],
            )?;
            audit::append(
                tx,
                AuditEntry::new(
                    now,
                    actor.kind.audit_type(),
                    "escalation.level_changed",
                    "task",
                )
                .entity_id(task_id.to_string())
                .payload(json!({
                    "escalationId": escalation_id.to_string(),
                    "from": "leader",
                    "to": "human",
                    "reason": "leader_requested_human",
                })),
            )?;
            Ok(())
        })?;
        hub.events().publish(HubEvent::new(
            now,
            "escalation.level_changed",
            EntityRef::new("task", task_id.to_string()),
            json!({
                "taskId": task_id.to_string(),
                "escalationId": escalation_id.to_string(),
                "from": "leader",
                "to": "human",
            }),
        ));
        return hub
            .db()
            .read(|conn| task_repo::get(conn, task_id))?
            .ok_or_else(|| HubError::TaskNotFound {
                id: task_id.to_string(),
            });
    }

    // Leader actions (`send_back_with_guidance`, `reassign`) are also valid
    // human actions when they make sense for the human sovereign.
    if action == "send_back_with_guidance" {
        let guidance = guidance.unwrap_or("");
        let resume_to: Option<TaskState> = hub.db().write(|tx| {
            insert_guidance_in_tx(tx, task_id, escalation_id, guidance, actor, now)?;
            tx.execute(
                "UPDATE tasks SET rejection_count = 0 WHERE id = ?1",
                [task_id.to_string()],
            )?;
            tx.execute(
                "UPDATE escalations SET status = 'resolved', resolved_at = ?2, resolution = ?3
                 WHERE id = ?1",
                params![
                    escalation_id.to_string(),
                    now,
                    format!("send_back_with_guidance:{}", guidance.trim())
                ],
            )?;
            let resume_to: Option<String> = tx
                .query_row(
                    "SELECT resume_to FROM tasks WHERE id = ?1",
                    [task_id.to_string()],
                    |row| row.get(0),
                )
                .optional()?
                .flatten();
            audit::append(
                tx,
                AuditEntry::new(now, actor.kind.audit_type(), "escalation.resolved", "task")
                    .entity_id(task_id.to_string())
                    .payload(json!({
                        "escalationId": escalation_id.to_string(),
                        "action": action,
                        "guidance": guidance.trim(),
                    })),
            )?;
            Ok(resume_to.and_then(|raw| raw.parse().ok()))
        })?;
        hub.events().publish(HubEvent::new(
            now,
            "escalation.resolved",
            EntityRef::new("task", task_id.to_string()),
            json!({
                "taskId": task_id.to_string(),
                "escalationId": escalation_id.to_string(),
                "action": action,
            }),
        ));
        let target = resume_to.or(Some(TaskState::InProgress));
        let result = hub.apply_event(
            task_id,
            TaskEvent::Resume,
            &Actor::system(),
            EventInput {
                resume_to: target,
                reason: Some("escalation:send_back_with_guidance".into()),
                ..Default::default()
            },
        )?;
        return Ok(result.task);
    }

    if action == "reassign" {
        let resume_to: Option<TaskState> = hub.db().write(|tx| {
            let failing_agent =
                task_repo::get(tx, task_id)?.and_then(|task| task.assigned_agent_id);
            tx.execute(
                "UPDATE tasks SET assigned_agent_id = NULL, excluded_agent_id = ?2,
                    rejection_count = 0, resume_to = 'pending'
                 WHERE id = ?1",
                params![task_id.to_string(), failing_agent.map(|id| id.to_string())],
            )?;
            tx.execute(
                "UPDATE escalations SET status = 'resolved', resolved_at = ?2, resolution = ?3
                 WHERE id = ?1",
                params![
                    escalation_id.to_string(),
                    now,
                    guidance.unwrap_or("reassign")
                ],
            )?;
            audit::append(
                tx,
                AuditEntry::new(now, actor.kind.audit_type(), "escalation.resolved", "task")
                    .entity_id(task_id.to_string())
                    .payload(json!({
                        "escalationId": escalation_id.to_string(),
                        "action": action,
                        "excludedAgentId": failing_agent.map(|id| id.to_string()),
                    })),
            )?;
            Ok(Some(TaskState::Pending))
        })?;
        hub.events().publish(HubEvent::new(
            now,
            "escalation.resolved",
            EntityRef::new("task", task_id.to_string()),
            json!({
                "taskId": task_id.to_string(),
                "escalationId": escalation_id.to_string(),
                "action": action,
            }),
        ));
        let result = hub.apply_event(
            task_id,
            TaskEvent::Resume,
            &Actor::system(),
            EventInput {
                resume_to: resume_to.or(Some(TaskState::Pending)),
                reason: Some("escalation:reassign".into()),
                ..Default::default()
            },
        )?;
        return Ok(result.task);
    }

    // Phase 2 human actions.
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: format!("leader action '{action}'"),
            actor: actor.kind.as_str().into(),
        });
    }
    let parsed = EscalationAction::from_str(action).map_err(|_| HubError::InvalidInput {
        field: Some("action".into()),
        message: format!("unknown escalation action '{action}'"),
    })?;
    let (task_id, resume_to) = hub.db().write(|tx| {
        let task_id = escalation.task_id;
        match parsed {
            EscalationAction::ResetCounter => {
                tx.execute(
                    "UPDATE tasks SET rejection_count = 0 WHERE id = ?1",
                    [task_id.to_string()],
                )?;
            }
            EscalationAction::Reassign => {
                let failing_agent =
                    task_repo::get(tx, task_id)?.and_then(|task| task.assigned_agent_id);
                tx.execute(
                    "UPDATE tasks SET assigned_agent_id = NULL, excluded_agent_id = ?2,
                        resume_to = 'pending' WHERE id = ?1",
                    params![task_id.to_string(), failing_agent.map(|id| id.to_string())],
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
                guidance
                    .map(str::to_string)
                    .unwrap_or_else(|| parsed.as_str().to_string())
            ],
        )?;
        let resume_to: Option<String> = tx
            .query_row(
                "SELECT resume_to FROM tasks WHERE id = ?1",
                [task_id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "escalation.resolved", "task")
                .entity_id(task_id.to_string())
                .payload(json!({
                    "escalationId": escalation_id.to_string(),
                    "action": parsed.as_str(),
                    "note": guidance,
                })),
        )?;
        Ok((task_id, resume_to))
    })?;

    hub.events().publish(HubEvent::new(
        now,
        "escalation.resolved",
        EntityRef::new("task", task_id.to_string()),
        json!({
            "taskId": task_id.to_string(),
            "escalationId": escalation_id.to_string(),
            "action": parsed.as_str(),
        }),
    ));

    if parsed == EscalationAction::AmendFeedback {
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
            reason: Some(format!("escalation:{}", parsed.as_str())),
            ..Default::default()
        },
    )?;
    Ok(result.task)
}

/// Phase 2 compatible wrapper.
pub fn resolve(
    hub: &Hub,
    escalation_id: EscalationId,
    action: EscalationAction,
    note: Option<&str>,
    actor: &Actor,
) -> HubResult<Task> {
    resolve_escalation(hub, escalation_id, action.as_str(), note, actor)
}

/// Move leader-level escalations past their deadline to the human level.
pub fn sweep_escalations(hub: &Hub, now: i64) -> HubResult<usize> {
    let due: Vec<(String, String)> = hub.db().read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, task_id FROM escalations
             WHERE status = 'open' AND level = 'leader' AND deadline_at IS NOT NULL
               AND deadline_at <= ?1",
        )?;
        let rows = stmt
            .query_map([now], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })?;
    let mut changed = 0usize;
    for (raw_id, raw_task) in due {
        let Ok(escalation_id) = raw_id.parse::<EscalationId>() else {
            continue;
        };
        let Ok(task_id) = raw_task.parse::<TaskId>() else {
            continue;
        };
        hub.db().write(|tx| {
            tx.execute(
                "UPDATE escalations SET level = 'human', leader_agent_id = NULL, deadline_at = NULL
                 WHERE id = ?1 AND status = 'open' AND level = 'leader'",
                [escalation_id.to_string()],
            )?;
            audit::append(
                tx,
                AuditEntry::new(now, ActorType::System, "escalation.level_changed", "task")
                    .entity_id(task_id.to_string())
                    .payload(json!({
                        "escalationId": escalation_id.to_string(),
                        "from": "leader",
                        "to": "human",
                        "reason": "leader_timeout",
                    })),
            )?;
            Ok(())
        })?;
        hub.events().publish(HubEvent::new(
            now,
            "escalation.level_changed",
            EntityRef::new("task", task_id.to_string()),
            json!({
                "taskId": task_id.to_string(),
                "escalationId": escalation_id.to_string(),
                "from": "leader",
                "to": "human",
                "reason": "leader_timeout",
            }),
        ));
        changed += 1;
    }
    Ok(changed)
}

/// Guidance rows shown to the worker in `get_task_context`.
pub fn guidance_for_task(conn: &Connection, task_id: TaskId) -> HubResult<Vec<serde_json::Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, escalation_id, guidance, created_by, created_at
         FROM task_guidance WHERE task_id = ?1 ORDER BY created_at, id",
    )?;
    let rows = stmt
        .query_map([task_id.to_string()], |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "escalation_id": row.get::<_, Option<String>>(1)?,
                "guidance": row.get::<_, String>(2)?,
                "created_by": row.get::<_, String>(3)?,
                "created_at": row.get::<_, i64>(4)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// A leader must be tier >= Leader. (Guard helper for resolve calls.)
pub fn is_leader_tier(actor: &Actor) -> bool {
    actor
        .tier
        .map(|tier| tier.meets(Tier::Leader))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests;
