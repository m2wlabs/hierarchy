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

/// Tasks waiting for a reviewer.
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
    let latest_set: BTreeSet<(String, String)> = latest.into_iter().collect();
    let inspected_set: BTreeSet<(String, String)> = inspected
        .iter()
        .map(|(id, checksum)| (id.to_string(), checksum.clone()))
        .collect();
    if latest_set != inspected_set {
        return Err(HubError::ReviewStaleEvidence {
            task_id: task_id.to_string(),
        });
    }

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
            ..Default::default()
        },
    )?;

    let mut merge_outcome = None;
    if approved && result.task.branch_name.is_some() {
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
