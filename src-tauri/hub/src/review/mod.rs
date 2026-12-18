//! Review flow: a reviewer inspects the latest evidence and approves or
//! rejects. Reviews are append-only records committed with the transition.

use std::collections::BTreeSet;

use serde_json::json;

use crate::Hub;
use crate::actor::Actor;
use crate::error::{HubError, HubResult};
use crate::evidence::store as evidence_store;
use crate::git::merge::{self, MergeOutcome};
use crate::ids::{EvidenceId, PlanVersionId, ReviewId, TaskId};
use crate::state::{EventInput, TaskEvent, TaskState};
use crate::task::Task;
use crate::task::repo as task_repo;

pub mod policy;

pub use policy::{
    ReviewLease, ReviewLeaseGrant, ReviewPolicy, ReviewRequest, ReviewScope, claim_review,
    human_decide, on_validation_passed, pin_reviewer, reassign_review, release_review,
    review_queue_for_actor,
};

/// Tasks waiting for a reviewer (unfiltered; the UI queue).
pub fn review_queue(hub: &Hub, plan: Option<PlanVersionId>) -> HubResult<Vec<Task>> {
    hub.db().read(|conn| match plan {
        Some(plan) => Ok(task_repo::list_by_plan(conn, plan)?
            .into_iter()
            .filter(|task| task.state == TaskState::InReview)
            .collect()),
        None => task_repo::list_by_state(conn, TaskState::InReview),
    })
}

#[derive(Debug, Clone)]
pub struct ReviewOutcome {
    pub review_id: ReviewId,
    pub task: Task,
    /// Present when an approved task went through the merge gate.
    pub merge: Option<MergeOutcome>,
}

/// Record a review decision. The inspected evidence must exactly match the
/// task's latest evidence set (ids and checksums), otherwise the review is
/// rejected as stale.
pub fn post_review(
    hub: &Hub,
    task_id: TaskId,
    reviewer: &Actor,
    approved: bool,
    feedback: Option<&str>,
    inspected: Vec<(EvidenceId, String)>,
) -> HubResult<ReviewOutcome> {
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    if task.state != TaskState::InReview {
        return Err(HubError::IllegalTransition {
            task_id: task_id.to_string(),
            from: task.state.as_str().to_string(),
            event: if approved { "approve" } else { "reject" }.to_string(),
        });
    }

    let latest: Vec<(String, String)> = hub.db().read(|conn| {
        Ok(evidence_store::latest_for_task(conn, task_id)?
            .into_iter()
            .map(|record| (record.id.to_string(), record.checksum_sha256))
            .collect())
    })?;
    let latest_set: BTreeSet<(String, String)> = latest.iter().cloned().collect();
    let inspected_set: BTreeSet<(String, String)> = inspected
        .iter()
        .map(|(id, checksum)| (id.to_string(), checksum.clone()))
        .collect();
    if latest_set != inspected_set {
        return Err(HubError::ReviewStaleEvidence {
            task_id: task_id.to_string(),
        });
    }

    // Policy-aware eligibility (tier, allowlist, pinned, capabilities, self,
    // revoked, already-approved) and concurrent review lease protection.
    hub.db()
        .read(|conn| policy::ensure_post_review_eligible_in_conn(conn, &task, reviewer))?;

    let (policy_snapshot, evidence_ids_json, hook_run_ids_json) = hub.db().read(|conn| {
        let policy = policy::snapshot_policy_for_request(conn, task_id)?;
        let snapshot =
            serde_json::to_string(&policy).map_err(|err| HubError::internal(err.to_string()))?;
        let evidence_ids: Vec<String> = latest.iter().map(|(id, _)| id.clone()).collect();
        let mut stmt =
            conn.prepare("SELECT id FROM hook_runs WHERE task_id = ?1 ORDER BY created_at, id")?;
        let hook_ids = stmt
            .query_map([task_id.to_string()], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok((
            snapshot,
            serde_json::to_string(&evidence_ids).unwrap_or_else(|_| "[]".into()),
            serde_json::to_string(&hook_ids).unwrap_or_else(|_| "[]".into()),
        ))
    })?;

    let inspected_json = serde_json::to_string(
        &inspected
            .iter()
            .map(|(id, checksum)| json!({ "id": id.to_string(), "checksum": checksum }))
            .collect::<Vec<_>>(),
    )
    .map_err(|err| HubError::internal(err.to_string()))?;

    let result = hub.apply_event(
        task_id,
        if approved {
            TaskEvent::Approve
        } else {
            TaskEvent::Reject
        },
        reviewer,
        EventInput {
            review_feedback: feedback.map(str::to_string),
            inspected_json: Some(inspected_json),
            review_policy_snapshot: Some(policy_snapshot),
            review_evidence_ids_json: Some(evidence_ids_json),
            review_hook_run_ids_json: Some(hook_run_ids_json),
            ..Default::default()
        },
    )?;

    // Update the review request/lease state after the transition committed.
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        if result.task.state == TaskState::InReview {
            policy::release_active_lease_in_tx(tx, task_id, "approved_partial", now)?;
        } else {
            policy::complete_request_in_tx(tx, task_id, now)?;
        }
        Ok(())
    })?;

    let mut merge_outcome = None;
    if approved && result.task.state == TaskState::Approved && result.task.branch_name.is_some() {
        match merge::merge_approved_task(hub, task_id) {
            Ok(outcome) => merge_outcome = Some(outcome),
            Err(err) => {
                // The approval stands. `merge_approved_task` persisted the
                // failure (`merge_status = 'failed'` + reason); startup
                // recovery and `merge_retry` pick it up.
                tracing::warn!(task = %task_id, error = %err, "merge gate failed after approval");
            }
        }
    }

    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;

    // Compounding shared memory: extract a project lesson after approval.
    // Controlled by the workspace `memory.auto_extract` setting (default on).
    if approved
        && task.state == TaskState::Approved
        && let Err(err) = crate::memory::extract_lesson_for_approved_task(hub, task_id)
    {
        tracing::warn!(task = %task_id, error = %err, "automatic lesson extraction failed");
    }

    Ok(ReviewOutcome {
        review_id: result
            .review_id
            .ok_or_else(|| HubError::internal("review transition did not record a review row"))?,
        task,
        merge: merge_outcome,
    })
}

#[cfg(test)]
mod tests;
