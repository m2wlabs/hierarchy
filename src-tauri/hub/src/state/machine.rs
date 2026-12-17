//! `apply_event`: the single choke point for task state changes.
//!
//! In one `BEGIN IMMEDIATE` transaction: load -> authorize -> guard -> compute
//! next -> insert transition -> update task -> append audit -> advance plan.
//! Events are published only after commit.

use rusqlite::Connection;
use serde_json::json;

use super::advance::{self, AdvanceReport};
use super::guards;
use super::transitions::{self, Ctx};
use super::{TaskEvent, TaskState};
use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::{AgentId, ProjectId, TaskId};
use crate::settings::{self, Scope};
use crate::task::{MergeStatus, Task, repo};

/// Extra data some events need (all optional).
#[derive(Debug, Clone, Default)]
pub struct EventInput {
    pub expected_version: Option<i64>,
    pub reason: Option<String>,
    pub resume_to: Option<TaskState>,
    pub merge_commit: Option<String>,
    pub changed_files: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TaskTransitionResult {
    pub task: Task,
    pub project_id: Option<ProjectId>,
    pub plan_version_id: Option<crate::ids::PlanVersionId>,
    pub from: TaskState,
    pub to: TaskState,
    pub event: TaskEvent,
    pub transition_id: i64,
    pub advance: AdvanceReport,
}

impl Hub {
    /// Apply one event to one task. The only way `tasks.state` changes.
    pub fn apply_event(
        &self,
        task_id: TaskId,
        event: TaskEvent,
        actor: &Actor,
        input: EventInput,
    ) -> HubResult<TaskTransitionResult> {
        let now = self.clock().now_ms();

        let result = self.db().write(|tx| {
            let mut task = repo::get(tx, task_id)?.ok_or_else(|| HubError::TaskNotFound {
                id: task_id.to_string(),
            })?;

            guards::ensure_version(&task, input.expected_version)?;
            guards::authorize(actor, event, &task)?;

            match event {
                TaskEvent::Claim => {
                    guards::ensure_project_active(tx, &task)?;
                    guards::ensure_dependencies_ready(tx, &task)?;
                    guards::ensure_agent_qualified(tx, &task, actor)?;
                }
                TaskEvent::Start | TaskEvent::PostEvidence => {
                    guards::ensure_lease_holder(&task, actor)?;
                }
                TaskEvent::Release if actor.is_agent() => {
                    guards::ensure_lease_holder(&task, actor)?;
                }
                TaskEvent::Approve | TaskEvent::Reject => {
                    guards::ensure_reviewer_eligible(tx, &task, actor)?;
                }
                _ => {}
            }

            let ctx = Ctx {
                rejection_count: task.rejection_count,
                rejection_threshold: rejection_threshold(tx)?,
                resume_to: input.resume_to.or(task.resume_to),
            };
            let to = transitions::next(task.state, event, &ctx).map_err(|err| {
                HubError::IllegalTransition {
                    task_id: task_id.to_string(),
                    from: err.state.as_str().to_string(),
                    event: err.event.as_str().to_string(),
                }
            })?;

            let from = task.state;
            match event {
                TaskEvent::Claim => {
                    task.assigned_agent_id = Some(agent_id_of(actor)?);
                }
                TaskEvent::Release | TaskEvent::LeaseExpired => {
                    task.assigned_agent_id = None;
                }
                TaskEvent::Reject => {
                    task.rejection_count += 1;
                }
                TaskEvent::Approve => {
                    task.merge_status = MergeStatus::Pending;
                }
                TaskEvent::MergeOk => {
                    task.merge_status = MergeStatus::Merged;
                    task.merge_commit = input.merge_commit.clone();
                    task.block_reason = None;
                }
                TaskEvent::MergeConflict => {
                    task.merge_status = MergeStatus::Conflict;
                    task.block_reason = Some("merge_conflict".into());
                }
                TaskEvent::BudgetPause => {
                    task.block_reason = Some("budget".into());
                    task.resume_to = Some(from);
                }
                TaskEvent::ProjectPause => {
                    task.block_reason = Some("project_paused".into());
                    task.resume_to = Some(from);
                }
                TaskEvent::Hold => {
                    task.block_reason =
                        Some(input.reason.clone().unwrap_or_else(|| "manual_hold".into()));
                    task.resume_to = Some(from);
                }
                TaskEvent::Resume => {
                    task.block_reason = None;
                    task.resume_to = None;
                }
                _ => {}
            }
            if to == TaskState::Blocked && event == TaskEvent::Reject {
                task.block_reason = Some("escalated".into());
                task.resume_to = Some(from);
            }

            task.state = to;
            task.version += 1;
            task.updated_at = now;

            // The transition row must exist before the state update (trigger).
            let transition_id = repo::insert_transition(
                tx,
                &repo::Transition {
                    task_id,
                    from,
                    to,
                    event,
                    actor,
                    reason: input.reason.as_deref(),
                    ts: now,
                },
            )?;
            repo::save(tx, &task)?;

            let project_id = repo::project_of_task(tx, task_id)?.map(|(id, _)| id);
            audit::append(
                tx,
                AuditEntry {
                    project_id,
                    ..AuditEntry::new(
                        now,
                        actor.kind.audit_type(),
                        format!("task.{}", event.as_str()),
                        "task",
                    )
                    .entity_id(task_id.to_string())
                    .payload(json!({
                        "from": from.as_str(),
                        "to": to.as_str(),
                        "version": task.version,
                        "reason": input.reason,
                    }))
                },
            )?;

            let plan_version_id = repo::plan_version_of_task(tx, task_id)?;
            let advance = match plan_version_id {
                Some(plan) => advance::advance_in_tx(tx, plan, now)?,
                None => AdvanceReport::default(),
            };

            Ok(TaskTransitionResult {
                task,
                project_id,
                plan_version_id,
                from,
                to,
                event,
                transition_id,
                advance,
            })
        })?;

        // Publish only after commit.
        let mut event = HubEvent::new(
            now,
            "task.transition",
            EntityRef::new("task", task_id.to_string()),
            json!({
                "from": result.from.as_str(),
                "to": result.to.as_str(),
                "event": result.event.as_str(),
                "version": result.task.version,
            }),
        );
        if let Some(project_id) = result.project_id {
            event = event.project(project_id.to_string());
        }
        self.events().publish(event);

        match result.event {
            TaskEvent::MergeOk => {
                self.events().publish(HubEvent::new(
                    now,
                    "task.merged",
                    EntityRef::new("task", task_id.to_string()),
                    json!({ "mergeCommit": result.task.merge_commit, "changedFiles": input.changed_files }),
                ));
            }
            TaskEvent::MergeConflict => {
                self.events().publish(HubEvent::new(
                    now,
                    "task.conflict",
                    EntityRef::new("task", task_id.to_string()),
                    json!({}),
                ));
            }
            _ => {}
        }

        if let Some(plan) = result.plan_version_id {
            advance::publish_advance_events(self, plan, now, &result.advance);
        }

        Ok(result)
    }
}

fn agent_id_of(actor: &Actor) -> HubResult<AgentId> {
    actor
        .id_str()
        .ok_or_else(|| HubError::Forbidden {
            action: "claim".into(),
            actor: "agent without id".into(),
        })?
        .parse()
        .map_err(|_| HubError::Forbidden {
            action: "claim".into(),
            actor: "agent id is not a uuid".into(),
        })
}

/// Rejection threshold from settings (`agents.rejection_threshold`, default 3).
fn rejection_threshold(conn: &Connection) -> HubResult<i64> {
    const KEY: &str = "agents.rejection_threshold";
    match settings::get_in_conn(conn, Scope::Computer, None, KEY)? {
        Some(serde_json::Value::Number(number)) => Ok(number.as_i64().unwrap_or(3).max(1)),
        _ => Ok(3),
    }
}
