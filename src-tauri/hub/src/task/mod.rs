//! Task model and persistence.

pub mod repo;

use crate::ids::{AgentId, PhaseId, TaskId};
use crate::state::TaskState;
use crate::tier::Tier;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeStatus {
    NotReady,
    Pending,
    Merged,
    Conflict,
    Failed,
}

impl MergeStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            MergeStatus::NotReady => "not_ready",
            MergeStatus::Pending => "pending",
            MergeStatus::Merged => "merged",
            MergeStatus::Conflict => "conflict",
            MergeStatus::Failed => "failed",
        }
    }
}

impl std::str::FromStr for MergeStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "not_ready" => Ok(MergeStatus::NotReady),
            "pending" => Ok(MergeStatus::Pending),
            "merged" => Ok(MergeStatus::Merged),
            "conflict" => Ok(MergeStatus::Conflict),
            "failed" => Ok(MergeStatus::Failed),
            other => Err(format!("unknown merge status '{other}'")),
        }
    }
}

/// A task row, including all mutable execution columns.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: TaskId,
    pub phase_id: PhaseId,
    pub ordinal: i64,
    pub title: String,
    pub description: Option<String>,
    pub state: TaskState,
    pub version: i64,
    pub assigned_agent_id: Option<AgentId>,
    pub rejection_count: i64,
    pub block_reason: Option<String>,
    pub resume_to: Option<TaskState>,
    pub merge_status: MergeStatus,
    /// Why the last merge attempt failed (cleared on approval/merge/conflict).
    pub merge_error: Option<String>,
    pub branch_name: Option<String>,
    pub worktree_path: Option<String>,
    pub base_commit: Option<String>,
    pub head_commit: Option<String>,
    pub merge_commit: Option<String>,
    pub min_tier: Tier,
    pub required_capabilities_json: String,
    pub required_evidence_json: String,
    pub lock_keys_json: String,
    pub touches_paths_json: String,
    pub excluded_agent_id: Option<AgentId>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Parse a JSON string array; the overwhelmingly common empty array is fast-pathed.
pub(crate) fn parse_json_string_list(json: &str) -> Vec<String> {
    if json == "[]" {
        return Vec::new();
    }
    serde_json::from_str(json).unwrap_or_default()
}

impl Task {
    pub fn required_capabilities(&self) -> Vec<String> {
        parse_json_string_list(&self.required_capabilities_json)
    }

    pub fn required_evidence(&self) -> Vec<crate::plan::model::EvidenceRequirement> {
        if self.required_evidence_json == "[]" {
            return Vec::new();
        }
        serde_json::from_str(&self.required_evidence_json).unwrap_or_default()
    }

    pub fn lock_keys(&self) -> Vec<String> {
        parse_json_string_list(&self.lock_keys_json)
    }

    pub fn touches_paths(&self) -> Vec<String> {
        parse_json_string_list(&self.touches_paths_json)
    }
}
