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
use crate::lease::{self, LeaseGrant};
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
    /// Required from agents for start/post_evidence/release (fencing).
    pub fencing_token: Option<i64>,
    pub head_commit: Option<String>,
    pub diagnostic_json: Option<String>,
    /// Reviewer feedback and inspected evidence, stored with the review row.
    pub review_feedback: Option<String>,
    pub inspected_json: Option<String>,
    /// Policy snapshot and inspected sets recorded with the review row.
    pub review_policy_snapshot: Option<String>,
    pub review_evidence_ids_json: Option<String>,
    pub review_hook_run_ids_json: Option<String>,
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
    /// Present when the event granted a lease (claim).
    pub lease: Option<LeaseGrant>,
    /// Present when the event recorded a review (approve/reject).
    pub review_id: Option<crate::ids::ReviewId>,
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

        // Lazily reclaim expired leases and retry owed budget enforcement
        // before a claim is evaluated.
        if event == TaskEvent::Claim {
            lease::sweep(self, now)?;
            if let Some(project_id) = self
                .db()
                .read(|conn| repo::project_of_task(conn, task_id))?
                .map(|(id, _)| id)
                && let Err(err) = crate::cost::retry_pending_enforcement(self, project_id)
            {
                tracing::warn!(task = %task_id, error = %err, "budget enforcement retry failed");
            }
        }

        // before_claim hooks reject the claim with `hook.blocked`; the dry
        // evaluation records hook_runs before any state change.
        if event == TaskEvent::Claim
            && let Some(task) = self.db().read(|conn| repo::get(conn, task_id))?
            && task.state == TaskState::Pending
        {
            let diff = crate::evidence::diff::task_diff_data(self, &task)
                .ok()
                .flatten();
            let report = crate::hooks::engine::check_before_claim(self, &task, diff.as_ref())?;
            if report.blocked {
                let message = report
                    .findings
                    .first()
                    .map(|finding| finding.message.clone())
                    .unwrap_or_else(|| "a before_claim hook blocked the claim".into());
                return Err(HubError::HookBlocked {
                    task_id: task_id.to_string(),
                    findings: report.findings,
                    message,
                });
            }
        }

        // A task's worktree is created at `start` (decision: P2-6), outside the
        // DB transaction. Fencing and the state guard are pre-checked before
        // any git work, so a zombie or a second `start` never touches git; the
        // transaction re-checks everything.
        let mut worktree_created = false;
        if event == TaskEvent::Start {
            let project = self.db().read(|conn| {
                let task = repo::get(conn, task_id)?.ok_or_else(|| HubError::TaskNotFound {
                    id: task_id.to_string(),
                })?;
                ensure_agent_mutation(conn, &task, actor, input.fencing_token, now)?;
                if task.state != TaskState::Claimed {
                    return Err(HubError::IllegalTransition {
                        task_id: task_id.to_string(),
                        from: task.state.as_str().to_string(),
                        event: "start".to_string(),
                    });
                }
                Ok(repo::project_of_task(conn, task_id)?.map(|(id, _)| id))
            })?;
            if let Some(project_id) = project
                && crate::project::get(self, project_id)?.repo_path.is_some()
            {
                crate::git::worktree::worktree_create(self, task_id)?;
                worktree_created = true;
            }
        }

        // Pausing a task that is still working releases its lease and locks.
        // Preserve uncommitted work first, outside the transaction, exactly as
        // lease expiry does.
        let mut pause_diagnostics: Option<(Option<String>, Option<String>)> = None;
        if matches!(
            event,
            TaskEvent::BudgetPause | TaskEvent::ProjectPause | TaskEvent::Hold
        ) && let Some(task) = self.db().read(|conn| repo::get(conn, task_id))?
            && matches!(
                task.state,
                TaskState::Claimed | TaskState::InProgress | TaskState::EvidencePosted
            )
        {
            let attempt_no = self
                .db()
                .read(|conn| repo::open_attempt_of(conn, task_id))?
                .map(|(_, number)| number)
                .unwrap_or(0);
            pause_diagnostics = Some(lease::capture_diagnostics(
                &task,
                attempt_no,
                self.data_dir(),
            ));
        }

        let write_result = self.db().write(|tx| {
            let mut task = repo::get(tx, task_id)?.ok_or_else(|| HubError::TaskNotFound {
                id: task_id.to_string(),
            })?;

            guards::ensure_version(&task, input.expected_version)?;
            guards::authorize(actor, event, &task)?;

            match event {
                TaskEvent::Claim => {
                    crate::cost::ensure_can_claim(tx, &task)?;
                    guards::ensure_project_active(tx, &task)?;
                    guards::ensure_dependencies_ready(tx, &task)?;
                    guards::ensure_agent_qualified(tx, &task, actor)?;
                    guards::ensure_agent_not_excluded(&task, actor)?;
                }
                TaskEvent::Start | TaskEvent::PostEvidence => {
                    ensure_agent_mutation(tx, &task, actor, input.fencing_token, now)?;
                }
                TaskEvent::Release if actor.is_agent() => {
                    ensure_agent_mutation(tx, &task, actor, input.fencing_token, now)?;
                }
                TaskEvent::Approve | TaskEvent::Reject => {
                    crate::review::policy::ensure_post_review_eligible_in_conn(tx, &task, actor)?;
                }
                TaskEvent::Resume if actor.is_agent() => {
                    let allowed: i64 = tx.query_row(
                        "SELECT count(*) FROM escalations WHERE task_id = ?1 AND status = 'open'
                           AND level = 'leader' AND leader_agent_id = ?2",
                        rusqlite::params![task_id.to_string(), actor.id_str()],
                        |row| row.get(0),
                    )?;
                    if allowed == 0 {
                        return Err(HubError::Forbidden {
                            action: "resume".into(),
                            actor: actor.kind.as_str().to_string(),
                        });
                    }
                }
                _ => {}
            }

            let review_policy = crate::review::policy::snapshot_policy_for_request(tx, task_id)?;
            let (approvals_granted, prior_human_approved) =
                crate::review::policy::approval_progress_in_conn(tx, task_id)?;
            let human_approved =
                prior_human_approved || (event == TaskEvent::Approve && actor.is_human());
            let ctx = Ctx {
                rejection_count: task.rejection_count,
                rejection_threshold: rejection_threshold(tx)?,
                resume_to: input.resume_to.or(task.resume_to),
                approvals_granted,
                approvals_required: review_policy.approvals_required,
                human_approval_required: review_policy.require_human_approval,
                human_approved,
            };
            let to = transitions::next(task.state, event, &ctx).map_err(|err| {
                HubError::IllegalTransition {
                    task_id: task_id.to_string(),
                    from: err.state.as_str().to_string(),
                    event: err.event.as_str().to_string(),
                }
            })?;

            let from = task.state;
            let mut lease_grant: Option<LeaseGrant> = None;
            let mut review_id: Option<crate::ids::ReviewId> = None;
            let mut opened_escalation: Option<crate::escalation::OpenedEscalation> = None;
            match event {
                TaskEvent::Claim => {
                    let agent_id = agent_id_of(actor)?;
                    task.assigned_agent_id = Some(agent_id);
                    task.excluded_agent_id = None;
                    lease_grant = Some(lease::grant_in_tx(tx, task_id, agent_id, now)?);
                    crate::locks::acquire_in_tx(
                        tx,
                        &task,
                        now,
                        lease_grant.as_ref().map(|grant| grant.expires_at),
                    )?;
                    repo::open_attempt(
                        tx,
                        task_id,
                        agent_id.to_string().as_str(),
                        task.base_commit.as_deref(),
                        now,
                    )?;
                }
                TaskEvent::Release => {
                    task.assigned_agent_id = None;
                    crate::locks::release_in_tx(tx, task_id)?;
                    repo::close_attempt(tx, task_id, "released", None, None, now)?;
                    lease::release_in_tx(tx, task_id, "released", now)?;
                }
                TaskEvent::LeaseExpired => {
                    task.assigned_agent_id = None;
                    crate::locks::release_in_tx(tx, task_id)?;
                    repo::close_attempt(
                        tx,
                        task_id,
                        "lease_expired",
                        input.head_commit.as_deref(),
                        input.diagnostic_json.as_deref(),
                        now,
                    )?;
                    lease::release_in_tx(tx, task_id, "expired", now)?;
                }
                TaskEvent::ValidationPassed => {
                    repo::close_attempt(tx, task_id, "submitted_for_review", None, None, now)?;
                    lease::release_in_tx(tx, task_id, "submitted_for_review", now)?;
                    // The task no longer has a lease clock, but its locks stay
                    // held while it waits for review and merge.
                    crate::locks::set_expiry_in_tx(tx, task_id, None)?;
                }
                TaskEvent::ValidationFailed => {
                    // Close the rejected attempt so its failed evidence is
                    // never re-validated; the next post starts a fresh attempt
                    // (and replay detection catches reused checksums).
                    repo::close_attempt(tx, task_id, "validation_failed", None, None, now)?;
                    if let Some(agent_id) = task.assigned_agent_id {
                        repo::open_attempt(
                            tx,
                            task_id,
                            agent_id.to_string().as_str(),
                            task.base_commit.as_deref(),
                            now,
                        )?;
                    }
                }
                TaskEvent::Reject | TaskEvent::Approve => {
                    if event == TaskEvent::Reject {
                        task.rejection_count += 1;
                    } else {
                        task.merge_status = MergeStatus::Pending;
                        task.merge_error = None;
                    }
                    // The review row commits with the transition (D10).
                    let id = crate::ids::ReviewId::new();
                    tx.execute(
                        "INSERT INTO reviews
                            (id, task_id, reviewer_agent_id, decision, feedback, inspected_json, created_at,
                             policy_snapshot_json, evidence_ids_json, hook_run_ids_json, actor_type)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                        rusqlite::params![
                            id.to_string(),
                            task_id.to_string(),
                            actor.id_str(),
                            if event == TaskEvent::Approve { "approved" } else { "rejected" },
                            input.review_feedback,
                            input.inspected_json.clone().unwrap_or_else(|| "[]".to_string()),
                            now,
                            input.review_policy_snapshot,
                            input.review_evidence_ids_json.as_deref().unwrap_or("[]"),
                            input.review_hook_run_ids_json.as_deref().unwrap_or("[]"),
                            actor.kind.as_str()
                        ],
                    )?;
                    review_id = Some(id);
                }
                TaskEvent::MergeOk => {
                    task.merge_status = MergeStatus::Merged;
                    task.merge_commit = input.merge_commit.clone();
                    task.merge_error = None;
                    task.block_reason = None;
                    crate::locks::release_in_tx(tx, task_id)?;
                }
                TaskEvent::MergeConflict => {
                    task.merge_status = MergeStatus::Conflict;
                    task.merge_error = None;
                    task.block_reason = Some("merge_conflict".into());
                    // The lease was released at validation; hand the same agent
                    // a fresh lease so it can rebase and re-submit.
                    if let Some(agent_id) = task.assigned_agent_id {
                        lease_grant = Some(lease::grant_in_tx(tx, task_id, agent_id, now)?);
                        if let Some(grant) = &lease_grant {
                            crate::locks::set_expiry_in_tx(tx, task_id, Some(grant.expires_at))?;
                        }
                        repo::open_attempt(
                            tx,
                            task_id,
                            agent_id.to_string().as_str(),
                            task.base_commit.as_deref(),
                            now,
                        )?;
                    }
                }
                TaskEvent::MergeCheckFailed => {
                    task.merge_status = MergeStatus::Failed;
                    task.merge_error = input.reason.clone();
                    task.block_reason = None;
                    if let Some(agent_id) = task.assigned_agent_id {
                        lease_grant = Some(lease::grant_in_tx(tx, task_id, agent_id, now)?);
                        if let Some(grant) = &lease_grant {
                            crate::locks::set_expiry_in_tx(tx, task_id, Some(grant.expires_at))?;
                        }
                        repo::open_attempt(
                            tx,
                            task_id,
                            agent_id.to_string().as_str(),
                            task.base_commit.as_deref(),
                            now,
                        )?;
                    }
                }
                TaskEvent::BudgetPause | TaskEvent::ProjectPause | TaskEvent::Hold => {
                    task.block_reason = Some(match event {
                        TaskEvent::BudgetPause => "budget".into(),
                        TaskEvent::ProjectPause => "project_paused".into(),
                        _ => input.reason.clone().unwrap_or_else(|| "manual_hold".into()),
                    });
                    if matches!(
                        from,
                        TaskState::Claimed | TaskState::InProgress | TaskState::EvidencePosted
                    ) {
                        // A paused task must not keep a lease, locks or an open
                        // attempt. It resumes to `pending` so the next claim
                        // starts a fresh attempt on the same branch/worktree.
                        lease::release_in_tx(tx, task_id, "paused", now)?;
                        crate::locks::release_in_tx(tx, task_id)?;
                        let (head, diagnostics) = pause_diagnostics
                            .as_ref()
                            .map(|(head, diagnostics)| {
                                (head.as_deref(), diagnostics.as_deref())
                            })
                            .unwrap_or((None, None));
                        repo::close_attempt(tx, task_id, "paused", head, diagnostics, now)?;
                        task.assigned_agent_id = None;
                        task.resume_to = Some(TaskState::Pending);
                    } else {
                        task.resume_to = Some(from);
                    }
                }
                TaskEvent::Resume => {
                    task.block_reason = None;
                    task.resume_to = None;
                }
                _ => {}
            }
            if event == TaskEvent::Reject
                && to == TaskState::InProgress
                && let Some(agent_id) = task.assigned_agent_id
            {
                // Hand the worker a fresh lease so it can fix and resubmit.
                lease_grant = Some(lease::grant_in_tx(tx, task_id, agent_id, now)?);
                if let Some(grant) = &lease_grant {
                    crate::locks::set_expiry_in_tx(tx, task_id, Some(grant.expires_at))?;
                }
                repo::open_attempt(
                    tx,
                    task_id,
                    agent_id.to_string().as_str(),
                    task.base_commit.as_deref(),
                    now,
                )?;
            }
            if to == TaskState::Blocked && event == TaskEvent::Reject {
                task.block_reason = Some("escalated".into());
                task.resume_to = Some(from);
                opened_escalation = Some(crate::escalation::open_in_tx(
                    tx,
                    task_id,
                    "rejection_threshold",
                    None,
                    now,
                )?);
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

            Ok((
                TaskTransitionResult {
                    task,
                    project_id,
                    plan_version_id,
                    from,
                    to,
                    event,
                    transition_id,
                    advance,
                    lease: lease_grant,
                    review_id,
                },
                opened_escalation,
            ))
        });
        let (result, opened_escalation) = match write_result {
            Ok((result, opened)) => (result, opened),
            Err(err) => {
                // Compensating note: the worktree exists but the transition did
                // not commit. Recovery reports orphan worktrees; tie the
                // warning to the task so the cause is traceable.
                if worktree_created {
                    tracing::warn!(
                        task = %task_id,
                        error = %err,
                        "state transition failed after worktree creation; recovery will report the orphan worktree"
                    );
                }
                return Err(err);
            }
        };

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
                if let Err(err) = crate::hooks::engine::run_after_complete(self, task_id) {
                    tracing::warn!(task = %task_id, error = %err, "after_complete hook evaluation failed");
                }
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
        if let Some(opened) = &opened_escalation {
            self.events().publish(HubEvent::new(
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
        }

        if let Some(plan) = result.plan_version_id {
            advance::publish_advance_events(self, plan, now, &result.advance);
        }
        if let Ok(Some(task)) = self.db().read(|conn| repo::get(conn, task_id))
            && let Err(err) = crate::graph::sync::sync_task_state(self, &task)
        {
            tracing::warn!(task = %task_id, error = %err, "graph task status sync failed");
        }

        Ok(result)
    }
}

/// Agent mutations must satisfy both the holder check and fencing.
///
/// A caller that presents a token is checked against the lease first, so a
/// zombie from an expired lease gets `lease.stale`. A caller with no token is
/// checked as a holder first, so a foreign agent gets `lease.not_held`.
pub(crate) fn ensure_agent_mutation(
    conn: &rusqlite::Connection,
    task: &Task,
    actor: &Actor,
    presented: Option<i64>,
    now: i64,
) -> HubResult<()> {
    if presented.is_some() {
        ensure_fencing_token(conn, task.id, presented, now)?;
        guards::ensure_lease_holder(task, actor)
    } else {
        guards::ensure_lease_holder(task, actor)?;
        ensure_fencing_token(conn, task.id, None, now)
    }
}

/// Agent mutations must present the active lease's fencing token, and the
/// lease must not have expired yet - even if the sweeper has not run.
fn ensure_fencing_token(
    conn: &rusqlite::Connection,
    task_id: TaskId,
    presented: Option<i64>,
    now: i64,
) -> HubResult<()> {
    let active = lease::active_for_task(conn, task_id)?.ok_or_else(|| HubError::LeaseNotFound {
        task_id: task_id.to_string(),
    })?;
    if presented != Some(active.fencing_token) || active.expires_at <= now {
        return Err(HubError::LeaseStale {
            task_id: task_id.to_string(),
        });
    }
    Ok(())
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
