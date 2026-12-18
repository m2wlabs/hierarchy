//! The task state machine.
//!
//! `transitions::next` is a pure function; [`crate::Hub::apply_event`] is the
//! only choke point that writes `tasks.state` (guards, optimistic concurrency,
//! transition row, audit row, stage advancement, all in one transaction).

pub mod advance;
pub mod guards;
pub mod machine;
pub mod transitions;

use std::str::FromStr;

use serde::{Deserialize, Serialize};

pub use advance::{AdvanceReport, advance, sign_off_stage};
pub use machine::{EventInput, TaskTransitionResult};
pub use transitions::{Ctx, IllegalTransition, next};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Pending,
    Claimed,
    InProgress,
    EvidencePosted,
    InReview,
    Approved,
    Blocked,
}

impl TaskState {
    pub const ALL: [TaskState; 7] = [
        TaskState::Pending,
        TaskState::Claimed,
        TaskState::InProgress,
        TaskState::EvidencePosted,
        TaskState::InReview,
        TaskState::Approved,
        TaskState::Blocked,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TaskState::Pending => "pending",
            TaskState::Claimed => "claimed",
            TaskState::InProgress => "in_progress",
            TaskState::EvidencePosted => "evidence_posted",
            TaskState::InReview => "in_review",
            TaskState::Approved => "approved",
            TaskState::Blocked => "blocked",
        }
    }
}

impl FromStr for TaskState {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "pending" => Ok(TaskState::Pending),
            "claimed" => Ok(TaskState::Claimed),
            "in_progress" => Ok(TaskState::InProgress),
            "evidence_posted" => Ok(TaskState::EvidencePosted),
            "in_review" => Ok(TaskState::InReview),
            "approved" => Ok(TaskState::Approved),
            "blocked" => Ok(TaskState::Blocked),
            other => Err(format!("unknown task state '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskEvent {
    Claim,
    Start,
    LeaseExpired,
    Release,
    PostEvidence,
    ValidationFailed,
    ValidationPassed,
    Reject,
    Approve,
    MergeOk,
    MergeConflict,
    MergeCheckFailed,
    BudgetPause,
    ProjectPause,
    Hold,
    Resume,
}

impl TaskEvent {
    pub const ALL: [TaskEvent; 16] = [
        TaskEvent::Claim,
        TaskEvent::Start,
        TaskEvent::LeaseExpired,
        TaskEvent::Release,
        TaskEvent::PostEvidence,
        TaskEvent::ValidationFailed,
        TaskEvent::ValidationPassed,
        TaskEvent::Reject,
        TaskEvent::Approve,
        TaskEvent::MergeOk,
        TaskEvent::MergeConflict,
        TaskEvent::MergeCheckFailed,
        TaskEvent::BudgetPause,
        TaskEvent::ProjectPause,
        TaskEvent::Hold,
        TaskEvent::Resume,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TaskEvent::Claim => "claim",
            TaskEvent::Start => "start",
            TaskEvent::LeaseExpired => "lease_expired",
            TaskEvent::Release => "release",
            TaskEvent::PostEvidence => "post_evidence",
            TaskEvent::ValidationFailed => "validation_failed",
            TaskEvent::ValidationPassed => "validation_passed",
            TaskEvent::Reject => "reject",
            TaskEvent::Approve => "approve",
            TaskEvent::MergeOk => "merge_ok",
            TaskEvent::MergeConflict => "merge_conflict",
            TaskEvent::MergeCheckFailed => "merge_check_failed",
            TaskEvent::BudgetPause => "budget_pause",
            TaskEvent::ProjectPause => "project_pause",
            TaskEvent::Hold => "hold",
            TaskEvent::Resume => "resume",
        }
    }
}

impl FromStr for TaskEvent {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "claim" => Ok(TaskEvent::Claim),
            "start" => Ok(TaskEvent::Start),
            "lease_expired" => Ok(TaskEvent::LeaseExpired),
            "release" => Ok(TaskEvent::Release),
            "post_evidence" => Ok(TaskEvent::PostEvidence),
            "validation_failed" => Ok(TaskEvent::ValidationFailed),
            "validation_passed" => Ok(TaskEvent::ValidationPassed),
            "reject" => Ok(TaskEvent::Reject),
            "approve" => Ok(TaskEvent::Approve),
            "merge_ok" => Ok(TaskEvent::MergeOk),
            "merge_conflict" => Ok(TaskEvent::MergeConflict),
            "merge_check_failed" => Ok(TaskEvent::MergeCheckFailed),
            "budget_pause" => Ok(TaskEvent::BudgetPause),
            "project_pause" => Ok(TaskEvent::ProjectPause),
            "hold" => Ok(TaskEvent::Hold),
            "resume" => Ok(TaskEvent::Resume),
            other => Err(format!("unknown task event '{other}'")),
        }
    }
}

#[cfg(test)]
mod tests;
