//! Guards evaluated before a transition is applied.
//!
//! Every permission decision goes through [`authorize`] so Phase 8 can enforce
//! RBAC in one place without touching the state machine.

use rusqlite::{Connection, OptionalExtension};

use super::{TaskEvent, TaskState};
use crate::actor::Actor;
use crate::error::{HubError, HubResult};
use crate::task::{MergeStatus, Task, repo};
use crate::tier::Tier;

/// Who may perform which event. Phase 2 checks actor kind only; roles are
/// carried but enforced in Phase 8.
pub fn authorize(actor: &Actor, event: TaskEvent, task: &Task) -> HubResult<()> {
    use TaskEvent as E;
    let allowed = match event {
        E::Claim | E::Start | E::PostEvidence => actor.is_agent(),
        E::Release => actor.is_agent() || actor.is_human(),
        E::Approve | E::Reject => actor.is_agent() || actor.is_human(),
        E::Resume => actor.is_human() || actor.is_agent() || actor.is_system(),
        E::Hold => actor.is_human() || actor.is_system(),
        E::LeaseExpired
        | E::ValidationFailed
        | E::ValidationPassed
        | E::MergeOk
        | E::MergeConflict
        | E::MergeCheckFailed
        | E::BudgetPause
        | E::ProjectPause => actor.is_system(),
    };
    if !allowed {
        return Err(HubError::Forbidden {
            action: format!("{event:?}").to_lowercase(),
            actor: actor.kind.as_str().to_string(),
        });
    }
    let _ = task;
    Ok(())
}

/// Optimistic concurrency: the caller's expected version must match.
pub fn ensure_version(task: &Task, expected: Option<i64>) -> HubResult<()> {
    if let Some(expected) = expected
        && expected != task.version
    {
        return Err(HubError::StateConflict {
            task_id: task.id.to_string(),
            expected,
            actual: task.version,
        });
    }
    Ok(())
}

/// Dependencies must be approved *and* merged.
pub fn ensure_dependencies_ready(conn: &Connection, task: &Task) -> HubResult<()> {
    for (dep_id, state, merge) in repo::dependency_status(conn, task.id)? {
        if state != TaskState::Approved || merge != MergeStatus::Merged {
            return Err(HubError::DependenciesNotReady {
                task_id: task.id.to_string(),
                blocked_by: dep_id.to_string(),
            });
        }
    }
    Ok(())
}

/// The owning project must be active.
pub fn ensure_project_active(conn: &Connection, task: &Task) -> HubResult<()> {
    if let Some((project_id, status)) = repo::project_of_task(conn, task.id)?
        && status != "active"
    {
        return Err(HubError::ProjectNotActive {
            project_id: project_id.to_string(),
            status,
        });
    }
    Ok(())
}

/// The claiming agent needs the task's minimum tier and all required
/// capabilities (declared capabilities only in Phase 2).
pub fn ensure_agent_qualified(conn: &Connection, task: &Task, actor: &Actor) -> HubResult<()> {
    let tier = actor.tier.ok_or_else(|| HubError::TierTooLow {
        task_id: task.id.to_string(),
        required: task.min_tier.to_string(),
        actual: None,
    })?;
    if !tier.meets(task.min_tier) {
        return Err(HubError::TierTooLow {
            task_id: task.id.to_string(),
            required: task.min_tier.to_string(),
            actual: Some(tier.to_string()),
        });
    }

    let agent_id = actor.id_str().ok_or_else(|| HubError::Forbidden {
        action: "claim".into(),
        actor: "agent without id".into(),
    })?;
    let declared: Option<String> = conn
        .query_row(
            "SELECT declared_capabilities_json FROM agents WHERE id = ?1",
            [agent_id],
            |row| row.get(0),
        )
        .optional()?;
    let declared: Vec<String> = declared
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();

    let missing: Vec<String> = task
        .required_capabilities()
        .into_iter()
        .filter(|capability| !declared.contains(capability))
        .collect();
    if !missing.is_empty() {
        return Err(HubError::CapabilityMissing {
            task_id: task.id.to_string(),
            missing,
        });
    }
    Ok(())
}

/// Agent events on a task must come from the agent holding it.
/// (Fencing tokens are checked by the lease service in P2-5.)
pub fn ensure_lease_holder(task: &Task, actor: &Actor) -> HubResult<()> {
    let actor_id = actor.id_str();
    let holder = task.assigned_agent_id.map(|id| id.to_string());
    if holder.as_deref() != actor_id {
        return Err(HubError::LeaseNotHeld {
            task_id: task.id.to_string(),
        });
    }
    Ok(())
}

/// A reviewer must be eligible under the effective review policy.
pub fn ensure_reviewer_eligible(conn: &Connection, task: &Task, actor: &Actor) -> HubResult<()> {
    if actor.is_human() {
        return Ok(());
    }
    let _ = Tier::Reviewer;
    crate::review::policy::ensure_post_review_eligible_in_conn(conn, task, actor)
}

/// Agent excluded from claiming after a leader/human reassignment.
pub fn ensure_agent_not_excluded(task: &Task, actor: &Actor) -> HubResult<()> {
    if let (Some(excluded), Some(actor_id)) = (task.excluded_agent_id, actor.id_str())
        && excluded.to_string() == actor_id
    {
        return Err(HubError::AgentExcluded {
            task_id: task.id.to_string(),
        });
    }
    Ok(())
}
