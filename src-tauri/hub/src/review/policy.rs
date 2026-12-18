//! Reviewer routing: configurable review policy, eligibility, review requests
//! and fenced review leases.

use std::str::FromStr;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::{AgentId, ReviewLeaseId, ReviewRequestId, TaskId};
use crate::task::{Task, repo as task_repo};
use crate::tier::Tier;

pub const DEFAULT_REVIEW_LEASE_MINUTES: i64 = 30;
pub const REVIEW_LEASE_MINUTES_KEY: &str = "review.lease_minutes";

fn default_min_tier() -> Tier {
    Tier::Leader
}

fn default_approvals_required() -> u32 {
    1
}

/// Review policy (stored per scope, most specific scope wins).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewPolicy {
    #[serde(default = "default_min_tier")]
    pub min_tier: Tier,
    #[serde(default)]
    pub allowed_agent_ids: Option<Vec<AgentId>>,
    #[serde(default)]
    pub pinned_agent_id: Option<AgentId>,
    #[serde(default)]
    pub required_capabilities: Vec<String>,
    #[serde(default)]
    pub require_human_approval: bool,
    #[serde(default = "default_approvals_required")]
    pub approvals_required: u32,
}

impl Default for ReviewPolicy {
    fn default() -> Self {
        Self {
            min_tier: Tier::Leader,
            allowed_agent_ids: None,
            pinned_agent_id: None,
            required_capabilities: vec![],
            require_human_approval: false,
            approvals_required: 1,
        }
    }
}

impl ReviewPolicy {
    pub fn validate(&self) -> HubResult<()> {
        if !(1..=5).contains(&self.approvals_required) {
            return Err(HubError::InvalidInput {
                field: Some("approvals_required".into()),
                message: "approvals_required must be between 1 and 5".into(),
            });
        }
        for capability in &self.required_capabilities {
            if capability.trim().is_empty() {
                return Err(HubError::InvalidInput {
                    field: Some("required_capabilities".into()),
                    message: "capability names must not be empty".into(),
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewScope {
    Workspace,
    Project,
    Stage,
    Phase,
    Task,
}

impl ReviewScope {
    pub const ALL: [ReviewScope; 5] = [
        ReviewScope::Workspace,
        ReviewScope::Project,
        ReviewScope::Stage,
        ReviewScope::Phase,
        ReviewScope::Task,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ReviewScope::Workspace => "workspace",
            ReviewScope::Project => "project",
            ReviewScope::Stage => "stage",
            ReviewScope::Phase => "phase",
            ReviewScope::Task => "task",
        }
    }
}

impl FromStr for ReviewScope {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "workspace" => Ok(ReviewScope::Workspace),
            "project" => Ok(ReviewScope::Project),
            "stage" => Ok(ReviewScope::Stage),
            "phase" => Ok(ReviewScope::Phase),
            "task" => Ok(ReviewScope::Task),
            other => Err(format!("unknown review policy scope '{other}'")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewRequest {
    pub id: ReviewRequestId,
    pub task_id: TaskId,
    pub attempt_id: Option<String>,
    pub policy_snapshot_json: String,
    pub status: String,
    pub claimed_by: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewLease {
    pub id: ReviewLeaseId,
    pub request_id: ReviewRequestId,
    pub task_id: TaskId,
    pub reviewer_agent_id: AgentId,
    pub fencing_token: i64,
    pub acquired_at: i64,
    pub expires_at: i64,
    pub released_at: Option<i64>,
    pub release_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewLeaseGrant {
    pub lease_id: ReviewLeaseId,
    pub request_id: ReviewRequestId,
    pub task_id: TaskId,
    pub reviewer_agent_id: AgentId,
    pub fencing_token: i64,
    pub expires_at: i64,
}

struct TaskScopes {
    workspace: Option<(String, String)>,
    project: Option<String>,
    stage: Option<String>,
    phase: Option<String>,
    task: String,
}

fn task_scopes(conn: &Connection, task_id: TaskId) -> HubResult<TaskScopes> {
    let row = conn
        .query_row(
            "SELECT p.workspace_id, w.name, pv.project_id, s.id, ph.id
             FROM tasks t
             JOIN phases ph ON ph.id = t.phase_id
             JOIN stages s ON s.id = ph.stage_id
             JOIN plan_versions pv ON pv.id = s.plan_version_id
             JOIN projects p ON p.id = pv.project_id
             JOIN workspaces w ON w.id = p.workspace_id
             WHERE t.id = ?1",
            [task_id.to_string()],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    let (workspace_id, workspace_name, project, stage, phase) =
        row.ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    Ok(TaskScopes {
        workspace: Some((workspace_id, workspace_name)),
        project: Some(project),
        stage: Some(stage),
        phase: Some(phase),
        task: task_id.to_string(),
    })
}

fn stored_policy(
    conn: &Connection,
    scope: ReviewScope,
    scope_ref: &str,
) -> HubResult<Option<ReviewPolicy>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT policy_json FROM review_policies WHERE scope = ?1 AND scope_ref = ?2",
            [scope.as_str(), scope_ref],
            |row| row.get(0),
        )
        .optional()?;
    raw.map(|raw| {
        serde_json::from_str(&raw).map_err(|err| HubError::Internal {
            message: format!("stored review policy is invalid: {err}"),
        })
    })
    .transpose()
}

fn effective_in_conn(conn: &Connection, task_id: TaskId) -> HubResult<(ReviewPolicy, TaskScopes)> {
    let scopes = task_scopes(conn, task_id)?;
    let candidates: Vec<(ReviewScope, Option<&str>)> = vec![
        (ReviewScope::Task, Some(scopes.task.as_str())),
        (ReviewScope::Phase, scopes.phase.as_deref()),
        (ReviewScope::Stage, scopes.stage.as_deref()),
        (ReviewScope::Project, scopes.project.as_deref()),
        (
            ReviewScope::Workspace,
            scopes.workspace.as_ref().map(|(id, _)| id.as_str()),
        ),
    ];
    for (scope, scope_ref) in candidates {
        let Some(scope_ref) = scope_ref else { continue };
        if let Some(policy) = stored_policy(conn, scope, scope_ref)? {
            return Ok((policy, scopes));
        }
    }
    Ok((ReviewPolicy::default(), scopes))
}

pub fn effective_for_task(hub: &Hub, task_id: TaskId) -> HubResult<ReviewPolicy> {
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    hub.db().read(|conn| policy_for_task_in_conn(conn, &task))
}

pub fn policy_for_task_in_conn(conn: &Connection, task: &Task) -> HubResult<ReviewPolicy> {
    Ok(effective_in_conn(conn, task.id)?.0)
}

/// Effective policy at one scope (walks up from that scope).
pub fn get_policy(hub: &Hub, scope: ReviewScope, scope_ref: &str) -> HubResult<ReviewPolicy> {
    hub.db()
        .read(|conn| get_policy_in_conn(conn, scope, scope_ref))
}

fn get_policy_in_conn(
    conn: &Connection,
    scope: ReviewScope,
    scope_ref: &str,
) -> HubResult<ReviewPolicy> {
    validate_scope_ref(conn, scope, scope_ref)?;
    match scope {
        ReviewScope::Workspace => Ok(stored_policy(conn, scope, scope_ref)?.unwrap_or_default()),
        ReviewScope::Project => {
            if let Some(policy) = stored_policy(conn, scope, scope_ref)? {
                return Ok(policy);
            }
            let workspace_id: Option<String> = conn
                .query_row(
                    "SELECT workspace_id FROM projects WHERE id = ?1",
                    [scope_ref],
                    |row| row.get(0),
                )
                .optional()?;
            match workspace_id {
                Some(id) => {
                    Ok(stored_policy(conn, ReviewScope::Workspace, &id)?.unwrap_or_default())
                }
                None => Ok(ReviewPolicy::default()),
            }
        }
        ReviewScope::Stage | ReviewScope::Phase | ReviewScope::Task => {
            let task_id: TaskId = match scope {
                ReviewScope::Task => scope_ref.parse().map_err(|_| {
                    HubError::invalid_input(format!("invalid task id '{scope_ref}'"))
                })?,
                ReviewScope::Phase => conn
                    .query_row(
                        "SELECT t.id FROM tasks t WHERE t.phase_id = ?1 ORDER BY t.ordinal LIMIT 1",
                        [scope_ref],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?
                    .and_then(|raw| raw.parse().ok())
                    .ok_or_else(|| HubError::invalid_input("phase has no tasks yet"))?,
                ReviewScope::Stage => conn
                    .query_row(
                        "SELECT t.id FROM tasks t JOIN phases ph ON ph.id = t.phase_id
                         WHERE ph.stage_id = ?1 ORDER BY ph.ordinal, t.ordinal LIMIT 1",
                        [scope_ref],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?
                    .and_then(|raw| raw.parse().ok())
                    .ok_or_else(|| HubError::invalid_input("stage has no tasks yet"))?,
                _ => unreachable!(),
            };
            // Use the stored row at this exact scope first, else the task's
            // effective policy resolved through its real hierarchy.
            if let Some(policy) = stored_policy(conn, scope, scope_ref)? {
                return Ok(policy);
            }
            let task = task_repo::get(conn, task_id)?.ok_or_else(|| HubError::TaskNotFound {
                id: task_id.to_string(),
            })?;
            Ok(effective_in_conn(conn, task.id)?.0)
        }
    }
}

fn validate_scope_ref(conn: &Connection, scope: ReviewScope, scope_ref: &str) -> HubResult<()> {
    if scope_ref.trim().is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("scope_ref".into()),
            message: "scope_ref must not be empty".into(),
        });
    }
    let table = match scope {
        ReviewScope::Workspace => "workspaces",
        ReviewScope::Project => "projects",
        ReviewScope::Stage => "stages",
        ReviewScope::Phase => "phases",
        ReviewScope::Task => "tasks",
    };
    let exists: i64 = conn.query_row(
        &format!("SELECT count(*) FROM {table} WHERE id = ?1"),
        [scope_ref],
        |row| row.get(0),
    )?;
    if exists == 0 {
        return Err(HubError::InvalidInput {
            field: Some("scope_ref".into()),
            message: format!("{} '{scope_ref}' does not exist", scope.as_str()),
        });
    }
    Ok(())
}

fn require_human(actor: &Actor, action: &str) -> HubResult<()> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: action.to_string(),
            actor: actor.kind.as_str().to_string(),
        });
    }
    Ok(())
}

/// Human-only: write a review policy at a scope and re-snapshot every open,
/// unclaimed request affected by it.
pub fn set_policy(
    hub: &Hub,
    scope: ReviewScope,
    scope_ref: &str,
    policy: ReviewPolicy,
    actor: &Actor,
) -> HubResult<ReviewPolicy> {
    require_human(actor, "set review policy")?;
    policy.validate()?;
    let now = hub.clock().now_ms();
    let policy_json =
        serde_json::to_string(&policy).map_err(|err| HubError::invalid_input(err.to_string()))?;
    hub.db().write(|tx| {
        validate_scope_ref(tx, scope, scope_ref)?;
        if let Some(pinned) = policy.pinned_agent_id {
            let exists: i64 = tx.query_row(
                "SELECT count(*) FROM agents WHERE id = ?1",
                [pinned.to_string()],
                |row| row.get(0),
            )?;
            if exists == 0 {
                return Err(HubError::AgentNotFound {
                    id: pinned.to_string(),
                });
            }
        }
        tx.execute(
            "INSERT INTO review_policies (scope, scope_ref, policy_json, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(scope, scope_ref) DO UPDATE SET policy_json = excluded.policy_json,
                updated_at = excluded.updated_at",
            params![scope.as_str(), scope_ref, policy_json, now],
        )?;
        let requests = open_unclaimed_requests_in_scope(tx, scope, scope_ref)?;
        for request in requests {
            let (effective, _) = effective_in_conn(tx, request.task_id)?;
            let snapshot = serde_json::to_string(&effective)
                .map_err(|err| HubError::invalid_input(err.to_string()))?;
            tx.execute(
                "UPDATE review_requests SET policy_snapshot_json = ?2, updated_at = ?3 WHERE id = ?1",
                params![request.id.to_string(), snapshot, now],
            )?;
        }
        audit::append(
            tx,
            AuditEntry::new(now, actor.kind.audit_type(), "review.policy_changed", "review_policy")
                .entity_id(format!("{}:{scope_ref}", scope.as_str()))
                .payload(json!({
                    "scope": scope.as_str(),
                    "scopeRef": scope_ref,
                    "policy": policy,
                })),
        )?;
        Ok(())
    })?;
    // Re-snapshot requests that use the default policy (no stored row at any
    // scope) is not needed because effective equals the default only if the
    // policy set here is the most specific; requests carry a snapshot already.
    hub.events().publish(HubEvent::new(
        now,
        "review.policy_changed",
        EntityRef::new("review_policy", format!("{}:{scope_ref}", scope.as_str())),
        json!({ "scope": scope.as_str(), "scopeRef": scope_ref, "policy": policy }),
    ));
    Ok(policy)
}

fn open_unclaimed_requests_in_scope(
    conn: &Connection,
    scope: ReviewScope,
    scope_ref: &str,
) -> HubResult<Vec<ReviewRequest>> {
    let requests = open_requests_in_conn(conn)?;
    let mut affected = Vec::new();
    for request in requests {
        if request.claimed_by.is_some() {
            continue;
        }
        let has_lease: i64 = conn.query_row(
            "SELECT count(*) FROM review_leases WHERE task_id = ?1 AND released_at IS NULL",
            [request.task_id.to_string()],
            |row| row.get(0),
        )?;
        if has_lease > 0 {
            continue;
        }
        let scopes = task_scopes(conn, request.task_id)?;
        let matches = match scope {
            ReviewScope::Task => scopes.task == scope_ref,
            ReviewScope::Phase => scopes.phase.as_deref() == Some(scope_ref),
            ReviewScope::Stage => scopes.stage.as_deref() == Some(scope_ref),
            ReviewScope::Project => scopes.project.as_deref() == Some(scope_ref),
            ReviewScope::Workspace => {
                scopes.workspace.as_ref().map(|(id, _)| id.as_str()) == Some(scope_ref)
            }
        };
        if matches
            || scope == ReviewScope::Workspace
            || scope == ReviewScope::Project
            || scope == ReviewScope::Stage
            || scope == ReviewScope::Phase
        {
            // A policy set at an ancestor scope can affect every task beneath
            // it; only take requests whose chain includes the scope.
            if matches {
                affected.push(request);
            }
        }
    }
    Ok(affected)
}

fn open_requests_in_conn(conn: &Connection) -> HubResult<Vec<ReviewRequest>> {
    let mut stmt = conn.prepare(
        "SELECT id, task_id, attempt_id, policy_snapshot_json, status, claimed_by, created_at, updated_at
         FROM review_requests WHERE status IN ('open', 'claimed') ORDER BY created_at, id",
    )?;
    let rows = stmt
        .query_map([], review_request_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn active_request_for_task(
    conn: &Connection,
    task_id: TaskId,
) -> HubResult<Option<ReviewRequest>> {
    Ok(conn
        .query_row(
            "SELECT id, task_id, attempt_id, policy_snapshot_json, status, claimed_by, created_at, updated_at
             FROM review_requests WHERE task_id = ?1 AND status IN ('open', 'claimed')
             ORDER BY created_at DESC, id DESC LIMIT 1",
            [task_id.to_string()],
            review_request_from_row,
        )
        .optional()?)
}

fn latest_request_for_task(conn: &Connection, task_id: TaskId) -> HubResult<Option<ReviewRequest>> {
    Ok(conn
        .query_row(
            "SELECT id, task_id, attempt_id, policy_snapshot_json, status, claimed_by, created_at, updated_at
             FROM review_requests WHERE task_id = ?1
             ORDER BY created_at DESC, id DESC LIMIT 1",
            [task_id.to_string()],
            review_request_from_row,
        )
        .optional()?)
}

fn review_request_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ReviewRequest> {
    Ok(ReviewRequest {
        id: row.get::<_, String>(0)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?,
        task_id: row.get::<_, String>(1)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(err))
        })?,
        attempt_id: row.get(2)?,
        policy_snapshot_json: row.get(3)?,
        status: row.get(4)?,
        claimed_by: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

pub fn snapshot_policy_for_request(conn: &Connection, task_id: TaskId) -> HubResult<ReviewPolicy> {
    if let Some(request) = active_request_for_task(conn, task_id)?
        && let Ok(policy) = serde_json::from_str::<ReviewPolicy>(&request.policy_snapshot_json)
    {
        return Ok(policy);
    }
    let (policy, _) = effective_in_conn(conn, task_id)?;
    Ok(policy)
}

/// Called after `validation_passed` moved the task to `in_review`.
pub fn on_validation_passed(hub: &Hub, task_id: TaskId) -> HubResult<()> {
    let now = hub.clock().now_ms();
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    let attempt_id = hub
        .db()
        .read(|conn| task_repo::open_attempt_of(conn, task_id))?
        .map(|(id, _)| id);
    let policy = hub.db().read(|conn| policy_for_task_in_conn(conn, &task))?;
    let snapshot =
        serde_json::to_string(&policy).map_err(|err| HubError::internal(err.to_string()))?;
    let request_id = ReviewRequestId::new();
    hub.db().write(|tx| {
        tx.execute(
            "UPDATE review_requests SET status = 'reassigned', updated_at = ?2
             WHERE task_id = ?1 AND status IN ('open', 'claimed')",
            params![task_id.to_string(), now],
        )?;
        tx.execute(
            "INSERT INTO review_requests
                (id, task_id, attempt_id, policy_snapshot_json, status, claimed_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'open', NULL, ?5, ?5)",
            params![
                request_id.to_string(),
                task_id.to_string(),
                attempt_id,
                snapshot,
                now
            ],
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, crate::audit::ActorType::System, "review.requested", "task")
                .entity_id(task_id.to_string())
                .payload(json!({
                    "requestId": request_id.to_string(),
                    "policy": policy,
                })),
        )?;
        Ok(())
    })?;
    hub.events().publish(HubEvent::new(
        now,
        "review.requested",
        EntityRef::new("task", task_id.to_string()),
        json!({ "taskId": task_id.to_string(), "requestId": request_id.to_string() }),
    ));

    let eligible = hub
        .db()
        .read(|conn| eligible_agent_ids_in_conn(conn, &task, &policy))?;
    if eligible.is_empty() {
        crate::escalation::open_escalation(hub, task_id, "no_eligible_reviewer", None)?;
    }
    Ok(())
}

/// Eligible active agents for a task under `policy`.
pub fn eligible_agent_ids_in_conn(
    conn: &Connection,
    task: &Task,
    policy: &ReviewPolicy,
) -> HubResult<Vec<AgentId>> {
    let mut stmt =
        conn.prepare("SELECT id FROM agents WHERE status = 'active' ORDER BY created_at, id")?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut eligible = Vec::new();
    for raw in rows {
        let Ok(agent_id) = raw.parse::<AgentId>() else {
            continue;
        };
        if agent_eligible_in_conn(conn, task, agent_id, policy).is_ok() {
            eligible.push(agent_id);
        }
    }
    Ok(eligible)
}

pub fn agent_eligible_in_conn(
    conn: &Connection,
    task: &Task,
    agent_id: AgentId,
    policy: &ReviewPolicy,
) -> HubResult<()> {
    let agent =
        crate::agents::get_in_conn(conn, agent_id)?.ok_or_else(|| HubError::AgentNotFound {
            id: agent_id.to_string(),
        })?;
    if agent.status != crate::agents::AgentStatus::Active {
        return Err(HubError::ReviewerNotEligible {
            task_id: task.id.to_string(),
            reason: "agent is revoked".into(),
        });
    }
    if !agent.tier.meets(policy.min_tier) {
        return Err(HubError::ReviewerNotEligible {
            task_id: task.id.to_string(),
            reason: format!(
                "tier {} is below required {}",
                agent.tier.as_str(),
                policy.min_tier.as_str()
            ),
        });
    }
    if let Some(allowed) = &policy.allowed_agent_ids
        && !allowed.contains(&agent_id)
    {
        return Err(HubError::ReviewerNotEligible {
            task_id: task.id.to_string(),
            reason: "agent is not in the review allowlist".into(),
        });
    }
    if let Some(pinned) = policy.pinned_agent_id
        && pinned != agent_id
    {
        return Err(HubError::ReviewerNotEligible {
            task_id: task.id.to_string(),
            reason: "review is pinned to another agent".into(),
        });
    }
    for capability in &policy.required_capabilities {
        if !agent.declared_capabilities.contains(capability) {
            return Err(HubError::ReviewerNotEligible {
                task_id: task.id.to_string(),
                reason: format!("missing required capability '{capability}'"),
            });
        }
    }
    if task_repo::agents_who_worked(conn, task.id)?.contains(&agent_id.to_string()) {
        return Err(HubError::SelfReview {
            task_id: task.id.to_string(),
        });
    }
    let since: i64 = latest_request_for_task(conn, task.id)?
        .map(|request| request.created_at)
        .unwrap_or(0);
    let prior_approval: i64 = conn.query_row(
        "SELECT count(*) FROM reviews WHERE task_id = ?1 AND decision = 'approved'
           AND reviewer_agent_id = ?2 AND created_at >= ?3",
        params![task.id.to_string(), agent_id.to_string(), since],
        |row| row.get(0),
    )?;
    if prior_approval > 0 {
        return Err(HubError::ReviewerNotEligible {
            task_id: task.id.to_string(),
            reason: "agent already approved this review request".into(),
        });
    }
    Ok(())
}

/// Enforced in `post_review` for agents (humans are the sovereign).
pub fn ensure_post_review_eligible_in_conn(
    conn: &Connection,
    task: &Task,
    actor: &Actor,
) -> HubResult<()> {
    if actor.is_human() {
        return Ok(());
    }
    if !actor.is_agent() {
        return Err(HubError::Forbidden {
            action: "review".into(),
            actor: actor.kind.as_str().to_string(),
        });
    }
    let agent_id: AgentId = actor
        .id_str()
        .and_then(|raw| raw.parse().ok())
        .ok_or_else(|| HubError::Forbidden {
            action: "review".into(),
            actor: "agent without id".into(),
        })?;
    // A concurrent reviewer holding the review lease blocks everyone else.
    if let Some(lease) = active_lease_in_conn(conn, task.id)?
        && lease.reviewer_agent_id != agent_id
    {
        return Err(HubError::ReviewLeaseHeld {
            task_id: task.id.to_string(),
            holder: lease.reviewer_agent_id.to_string(),
        });
    }
    let policy = snapshot_policy_for_request(conn, task.id)?;
    agent_eligible_in_conn(conn, task, agent_id, &policy)
}

pub fn active_lease_in_conn(conn: &Connection, task_id: TaskId) -> HubResult<Option<ReviewLease>> {
    Ok(conn
        .query_row(
            "SELECT id, request_id, task_id, reviewer_agent_id, fencing_token, acquired_at,
                    expires_at, released_at, release_reason
             FROM review_leases WHERE task_id = ?1 AND released_at IS NULL
             ORDER BY fencing_token DESC LIMIT 1",
            [task_id.to_string()],
            review_lease_from_row,
        )
        .optional()?)
}

fn review_lease_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ReviewLease> {
    Ok(ReviewLease {
        id: row.get::<_, String>(0)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?,
        request_id: row.get::<_, String>(1)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(err))
        })?,
        task_id: row.get::<_, String>(2)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(err))
        })?,
        reviewer_agent_id: row.get::<_, String>(3)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(err))
        })?,
        fencing_token: row.get(4)?,
        acquired_at: row.get(5)?,
        expires_at: row.get(6)?,
        released_at: row.get(7)?,
        release_reason: row.get(8)?,
    })
}

fn lease_duration_ms(conn: &Connection) -> HubResult<i64> {
    let minutes = match crate::settings::get_in_conn(
        conn,
        crate::settings::Scope::Computer,
        None,
        REVIEW_LEASE_MINUTES_KEY,
    )? {
        Some(serde_json::Value::Number(number)) => {
            number.as_i64().unwrap_or(DEFAULT_REVIEW_LEASE_MINUTES)
        }
        _ => DEFAULT_REVIEW_LEASE_MINUTES,
    };
    Ok(minutes.max(1) * 60_000)
}

fn ensure_active_request_in_tx(
    tx: &Connection,
    task: &Task,
    policy: &ReviewPolicy,
    now: i64,
) -> HubResult<ReviewRequest> {
    if let Some(request) = active_request_for_task(tx, task.id)? {
        return Ok(request);
    }
    let policy_snapshot_json =
        serde_json::to_string(policy).map_err(|err| HubError::internal(err.to_string()))?;
    let id = ReviewRequestId::new();
    let attempt_id = crate::task::repo::open_attempt_of(tx, task.id)?.map(|(id, _)| id);
    tx.execute(
        "INSERT INTO review_requests
            (id, task_id, attempt_id, policy_snapshot_json, status, claimed_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'open', NULL, ?5, ?5)",
        params![
            id.to_string(),
            task.id.to_string(),
            attempt_id,
            policy_snapshot_json,
            now
        ],
    )?;
    Ok(ReviewRequest {
        id,
        task_id: task.id,
        attempt_id,
        policy_snapshot_json,
        status: "open".into(),
        claimed_by: None,
        created_at: now,
        updated_at: now,
    })
}

/// Agent claims a review lease for a task in review.
pub fn claim_review(hub: &Hub, task_id: TaskId, actor: &Actor) -> HubResult<ReviewLeaseGrant> {
    if !actor.is_agent() {
        return Err(HubError::Forbidden {
            action: "claim review".into(),
            actor: actor.kind.as_str().to_string(),
        });
    }
    let agent_id: AgentId = actor
        .id_str()
        .and_then(|raw| raw.parse().ok())
        .ok_or_else(|| HubError::Forbidden {
            action: "claim review".into(),
            actor: "agent without id".into(),
        })?;
    let now = hub.clock().now_ms();
    sweep_expired_review_leases(hub, now)?;

    let grant = hub.db().write(|tx| {
        let task = task_repo::get(tx, task_id)?.ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
        if task.state != crate::state::TaskState::InReview {
            return Err(HubError::IllegalTransition {
                task_id: task_id.to_string(),
                from: task.state.as_str().to_string(),
                event: "claim_review".into(),
            });
        }
        let policy = snapshot_policy_for_request(tx, task_id)?;
        if let Some(lease) = active_lease_in_conn(tx, task_id)? {
            if lease.reviewer_agent_id == agent_id {
                let active = active_request_for_task(tx, task_id)?
                    .ok_or_else(|| HubError::internal("review lease without request"))?;
                return Ok(ReviewLeaseGrant {
                    lease_id: lease.id,
                    request_id: active.id,
                    task_id,
                    reviewer_agent_id: agent_id,
                    fencing_token: lease.fencing_token,
                    expires_at: lease.expires_at,
                });
            }
            return Err(HubError::ReviewLeaseHeld {
                task_id: task_id.to_string(),
                holder: lease.reviewer_agent_id.to_string(),
            });
        }
        agent_eligible_in_conn(tx, &task, agent_id, &policy)?;
        let request = ensure_active_request_in_tx(tx, &task, &policy, now)?;
        let fencing_token: i64 = tx.query_row(
            "SELECT coalesce(max(fencing_token), 0) + 1 FROM review_leases WHERE task_id = ?1",
            [task_id.to_string()],
            |row| row.get(0),
        )?;
        let expires_at = now + lease_duration_ms(tx)?;
        let lease_id = ReviewLeaseId::new();
        tx.execute(
            "INSERT INTO review_leases
                (id, request_id, task_id, reviewer_agent_id, fencing_token, acquired_at, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                lease_id.to_string(),
                request.id.to_string(),
                task_id.to_string(),
                agent_id.to_string(),
                fencing_token,
                now,
                expires_at
            ],
        )?;
        tx.execute(
            "UPDATE review_requests SET status = 'claimed', claimed_by = ?2, updated_at = ?3 WHERE id = ?1",
            params![request.id.to_string(), agent_id.to_string(), now],
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, actor.kind.audit_type(), "review.claimed", "task")
                .entity_id(task_id.to_string())
                .payload(json!({
                    "requestId": request.id.to_string(),
                    "reviewer": agent_id.to_string(),
                    "fencingToken": fencing_token,
                    "expiresAt": expires_at,
                })),
        )?;
        Ok(ReviewLeaseGrant {
            lease_id,
            request_id: request.id,
            task_id,
            reviewer_agent_id: agent_id,
            fencing_token,
            expires_at,
        })
    })?;
    hub.events().publish(HubEvent::new(
        now,
        "review.claimed",
        EntityRef::new("task", task_id.to_string()),
        json!({
            "taskId": task_id.to_string(),
            "reviewer": grant.reviewer_agent_id.to_string(),
            "fencingToken": grant.fencing_token,
            "expiresAt": grant.expires_at,
        }),
    ));
    Ok(grant)
}

pub fn release_review(
    hub: &Hub,
    task_id: TaskId,
    fencing_token: Option<i64>,
    actor: &Actor,
) -> HubResult<()> {
    if !actor.is_agent() {
        return Err(HubError::Forbidden {
            action: "release review".into(),
            actor: actor.kind.as_str().to_string(),
        });
    }
    let agent_id = actor.id_str().unwrap_or_default();
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        let lease =
            active_lease_in_conn(tx, task_id)?.ok_or_else(|| HubError::ReviewLeaseNotHeld {
                task_id: task_id.to_string(),
            })?;
        if lease.reviewer_agent_id.to_string() != agent_id
            || fencing_token.is_some_and(|token| token != lease.fencing_token)
        {
            return Err(HubError::ReviewLeaseNotHeld {
                task_id: task_id.to_string(),
            });
        }
        release_lease_in_tx(tx, &lease, "released", now)?;
        audit::append(
            tx,
            AuditEntry::new(now, actor.kind.audit_type(), "review.released", "task")
                .entity_id(task_id.to_string())
                .payload(json!({ "reviewer": agent_id, "reason": "released" })),
        )?;
        Ok(())
    })?;
    hub.events().publish(HubEvent::new(
        now,
        "review.released",
        EntityRef::new("task", task_id.to_string()),
        json!({ "taskId": task_id.to_string(), "reason": "released" }),
    ));
    Ok(())
}

fn release_lease_in_tx(
    tx: &Connection,
    lease: &ReviewLease,
    reason: &str,
    now: i64,
) -> HubResult<()> {
    tx.execute(
        "UPDATE review_leases SET released_at = ?2, release_reason = ?3
         WHERE id = ?1 AND released_at IS NULL",
        params![lease.id.to_string(), now, reason],
    )?;
    tx.execute(
        "UPDATE review_requests SET status = 'open', claimed_by = NULL, updated_at = ?2
         WHERE id = ?1 AND status = 'claimed'",
        params![lease.request_id.to_string(), now],
    )?;
    Ok(())
}

/// Expire review leases. Returns the number of leases returned to the queue.
pub fn sweep_expired_review_leases(hub: &Hub, now: i64) -> HubResult<usize> {
    let expired: Vec<ReviewLease> = hub.db().read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, request_id, task_id, reviewer_agent_id, fencing_token, acquired_at,
                    expires_at, released_at, release_reason
             FROM review_leases WHERE released_at IS NULL AND expires_at <= ?1",
        )?;
        let rows = stmt
            .query_map([now], review_lease_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })?;
    let mut swept = 0usize;
    for lease in expired {
        let changed = hub.db().write(|tx| {
            let current = active_lease_in_conn(tx, lease.task_id)?;
            if current.as_ref().map(|l| l.id) != Some(lease.id) {
                return Ok(false);
            }
            release_lease_in_tx(tx, &lease, "expired", now)?;
            audit::append(
                tx,
                AuditEntry::new(
                    now,
                    crate::audit::ActorType::System,
                    "review.lease_expired",
                    "task",
                )
                .entity_id(lease.task_id.to_string())
                .payload(json!({ "reviewer": lease.reviewer_agent_id.to_string() })),
            )?;
            Ok(true)
        })?;
        if !changed {
            continue;
        }
        swept += 1;
        hub.events().publish(HubEvent::new(
            now,
            "review.released",
            EntityRef::new("task", lease.task_id.to_string()),
            json!({ "taskId": lease.task_id.to_string(), "reason": "expired" }),
        ));
        // Repeatedly abandoned review leases open an escalation.
        let expired_count: i64 = hub.db().read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM review_leases WHERE task_id = ?1 AND release_reason = 'expired'",
                [lease.task_id.to_string()],
                |row| row.get(0),
            )?)
        })?;
        if expired_count >= 3 {
            let has_open = hub.db().read(|conn| {
                Ok(conn.query_row(
                    "SELECT count(*) FROM escalations WHERE task_id = ?1 AND status = 'open'
                       AND reason = 'review_lease_abandoned'",
                    [lease.task_id.to_string()],
                    |row| row.get::<_, i64>(0),
                )?)
            })?;
            if has_open == 0 {
                let _ = crate::escalation::open_escalation(
                    hub,
                    lease.task_id,
                    "review_lease_abandoned",
                    None,
                );
            }
        }
    }
    Ok(swept)
}

/// Mark the active request done (after a final decision).
pub fn complete_request_in_tx(tx: &Connection, task_id: TaskId, now: i64) -> HubResult<()> {
    tx.execute(
        "UPDATE review_requests SET status = 'done', updated_at = ?2
         WHERE task_id = ?1 AND status IN ('open', 'claimed')",
        params![task_id.to_string(), now],
    )?;
    tx.execute(
        "UPDATE review_leases SET released_at = ?2, release_reason = 'decided'
         WHERE task_id = ?1 AND released_at IS NULL",
        params![task_id.to_string(), now],
    )?;
    Ok(())
}

/// Release any active review lease (for approvals that did not finish the task).
pub fn release_active_lease_in_tx(
    tx: &Connection,
    task_id: TaskId,
    reason: &str,
    now: i64,
) -> HubResult<()> {
    if let Some(lease) = active_lease_in_conn(tx, task_id)? {
        release_lease_in_tx(tx, &lease, reason, now)?;
    }
    Ok(())
}

/// MCP `get_review_queue`: only tasks the calling agent is eligible for (and
/// not currently leased by someone else). Humans see the whole queue.
pub fn review_queue_for_actor(
    hub: &Hub,
    plan: Option<crate::ids::PlanVersionId>,
    actor: &Actor,
) -> HubResult<Vec<Task>> {
    let tasks = super::review_queue(hub, plan)?;
    if !actor.is_agent() {
        return Ok(tasks);
    }
    let agent_id: AgentId = match actor.id_str().and_then(|raw| raw.parse().ok()) {
        Some(id) => id,
        None => return Ok(Vec::new()),
    };
    let now = hub.clock().now_ms();
    sweep_expired_review_leases(hub, now)?;
    hub.db().read(|conn| {
        let mut visible = Vec::new();
        for task in tasks {
            if let Some(lease) = active_lease_in_conn(conn, task.id)? {
                if lease.reviewer_agent_id != agent_id {
                    continue;
                }
                visible.push(task);
                continue;
            }
            let policy = snapshot_policy_for_request(conn, task.id)?;
            if agent_eligible_in_conn(conn, &task, agent_id, &policy).is_ok() {
                visible.push(task);
            }
        }
        Ok(visible)
    })
}

fn write_task_policy_patch(
    tx: &Connection,
    task_id: TaskId,
    policy: &ReviewPolicy,
    now: i64,
) -> HubResult<()> {
    policy.validate()?;
    let policy_json =
        serde_json::to_string(policy).map_err(|err| HubError::internal(err.to_string()))?;
    tx.execute(
        "INSERT INTO review_policies (scope, scope_ref, policy_json, updated_at)
         VALUES ('task', ?1, ?2, ?3)
         ON CONFLICT(scope, scope_ref) DO UPDATE SET policy_json = excluded.policy_json,
            updated_at = excluded.updated_at",
        params![task_id.to_string(), policy_json, now],
    )?;
    Ok(())
}

fn resnapshot_open_request_in_tx(
    tx: &Connection,
    task_id: TaskId,
    policy: &ReviewPolicy,
    now: i64,
) -> HubResult<()> {
    let snapshot =
        serde_json::to_string(policy).map_err(|err| HubError::internal(err.to_string()))?;
    tx.execute(
        "UPDATE review_requests SET policy_snapshot_json = ?2, updated_at = ?3
         WHERE task_id = ?1 AND status IN ('open', 'claimed')",
        params![task_id.to_string(), snapshot, now],
    )?;
    Ok(())
}

/// Human-only: reassign a pending review to `to_agent_id`, or `None` to return
/// it to the queue.
pub fn reassign_review(
    hub: &Hub,
    task_id: TaskId,
    to_agent_id: Option<AgentId>,
    actor: &Actor,
) -> HubResult<ReviewPolicy> {
    require_human(actor, "reassign review")?;
    let now = hub.clock().now_ms();
    let updated = hub.db().write(|tx| {
        let task = task_repo::get(tx, task_id)?.ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
        if task.state != crate::state::TaskState::InReview {
            return Err(HubError::IllegalTransition {
                task_id: task_id.to_string(),
                from: task.state.as_str().to_string(),
                event: "reassign_review".into(),
            });
        }
        let (effective, _) = effective_in_conn(tx, task_id)?;
        let mut policy = effective.clone();
        policy.pinned_agent_id = to_agent_id;
        if let Some(target) = to_agent_id {
            let exists: i64 = tx.query_row(
                "SELECT count(*) FROM agents WHERE id = ?1",
                [target.to_string()],
                |row| row.get(0),
            )?;
            if exists == 0 {
                return Err(HubError::AgentNotFound {
                    id: target.to_string(),
                });
            }
            if let Some(allowed) = &mut policy.allowed_agent_ids
                && !allowed.contains(&target)
            {
                allowed.push(target);
            }
            // Reassigning explicitly validates the target against the policy
            // (minus the pin we just set).
            let mut check_policy = policy.clone();
            check_policy.pinned_agent_id = None;
            agent_eligible_in_conn(tx, &task, target, &check_policy)?;
        }
        write_task_policy_patch(tx, task_id, &policy, now)?;
        resnapshot_open_request_in_tx(tx, task_id, &policy, now)?;
        if let Some(request) = active_request_for_task(tx, task_id)? {
            tx.execute(
                "UPDATE review_requests SET status = 'open', claimed_by = NULL, updated_at = ?2 WHERE id = ?1",
                params![request.id.to_string(), now],
            )?;
        }
        release_active_lease_in_tx(tx, task_id, "reassigned", now)?;
        audit::append(
            tx,
            AuditEntry::new(now, actor.kind.audit_type(), "review.reassigned", "task")
                .entity_id(task_id.to_string())
                .payload(json!({ "to": to_agent_id.map(|id| id.to_string()) })),
        )?;
        Ok(policy)
    })?;
    hub.events().publish(HubEvent::new(
        now,
        "review.reassigned",
        EntityRef::new("task", task_id.to_string()),
        json!({ "taskId": task_id.to_string(), "to": updated.pinned_agent_id.map(|id| id.to_string()) }),
    ));
    Ok(updated)
}

/// Human-only: pin (or unpin with `None`) the reviewer for a task.
pub fn pin_reviewer(
    hub: &Hub,
    task_id: TaskId,
    agent_id: Option<AgentId>,
    actor: &Actor,
) -> HubResult<ReviewPolicy> {
    require_human(actor, "pin reviewer")?;
    let now = hub.clock().now_ms();
    let policy = hub.db().write(|tx| {
        let task = task_repo::get(tx, task_id)?.ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
        if let Some(id) = agent_id {
            let exists: i64 = tx.query_row(
                "SELECT count(*) FROM agents WHERE id = ?1",
                [id.to_string()],
                |row| row.get(0),
            )?;
            if exists == 0 {
                return Err(HubError::AgentNotFound { id: id.to_string() });
            }
        }
        let (mut policy, _) = effective_in_conn(tx, task_id)?;
        policy.pinned_agent_id = agent_id;
        write_task_policy_patch(tx, task_id, &policy, now)?;
        if task.state == crate::state::TaskState::InReview {
            resnapshot_open_request_in_tx(tx, task_id, &policy, now)?;
            if let Some(lease) = active_lease_in_conn(tx, task_id)?
                && Some(lease.reviewer_agent_id) != agent_id
            {
                release_active_lease_in_tx(tx, task_id, "pinned_changed", now)?;
            }
        }
        audit::append(
            tx,
            AuditEntry::new(now, actor.kind.audit_type(), "review.pinned", "task")
                .entity_id(task_id.to_string())
                .payload(json!({ "agentId": agent_id.map(|id| id.to_string()) })),
        )?;
        Ok(policy)
    })?;
    hub.events().publish(HubEvent::new(
        now,
        "review.policy_changed",
        EntityRef::new("task", task_id.to_string()),
        json!({
            "taskId": task_id.to_string(),
            "scope": "task",
            "scopeRef": task_id.to_string(),
            "pinnedAgentId": policy.pinned_agent_id.map(|id| id.to_string()),
        }),
    ));
    Ok(policy)
}

/// Human Sovereign decision: a human may approve or reject anything, recorded
/// as a human review (the independence rule binds agents only).
pub fn human_decide(
    hub: &Hub,
    task_id: TaskId,
    approved: bool,
    feedback: Option<&str>,
    inspected: Vec<(crate::ids::EvidenceId, String)>,
    actor: &Actor,
) -> HubResult<super::ReviewOutcome> {
    require_human(actor, "decide review")?;
    super::post_review(hub, task_id, actor, approved, feedback, inspected)
}

/// Approvals recorded in the current request window and whether a human has
/// approved. Used by the state machine to decide multi-approval transitions.
pub fn approval_progress_in_conn(conn: &Connection, task_id: TaskId) -> HubResult<(u32, bool)> {
    let since: i64 = latest_request_for_task(conn, task_id)?
        .map(|request| request.created_at)
        .unwrap_or(0);
    let approvals: i64 = conn.query_row(
        "SELECT count(DISTINCT coalesce(reviewer_agent_id, 'human:' || coalesce(actor_type, 'human')))
         FROM reviews WHERE task_id = ?1 AND decision = 'approved' AND created_at >= ?2",
        params![task_id.to_string(), since],
        |row| row.get(0),
    )?;
    let human: i64 = conn.query_row(
        "SELECT count(*) FROM reviews WHERE task_id = ?1 AND decision = 'approved'
           AND created_at >= ?2 AND (actor_type = 'human' OR reviewer_agent_id IS NULL)",
        params![task_id.to_string(), since],
        |row| row.get(0),
    )?;
    Ok((approvals.max(0) as u32, human > 0))
}
