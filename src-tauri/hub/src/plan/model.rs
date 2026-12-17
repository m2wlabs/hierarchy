//! Plan drafts: the versioned, strict JSON input of `plan_import`.
//!
//! Array order defines ordinals (stages, phases and tasks are 1-based in the
//! database). See `.docs/plan-schema.md` for the full schema.

use serde::{Deserialize, Serialize};

use crate::evidence::EvidenceKind;
use crate::tier::Tier;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanDraft {
    pub schema_version: u32,
    /// Optional; defaults to the SHA-256 of the canonical draft JSON.
    #[serde(default)]
    pub spec_hash: Option<String>,
    #[serde(default)]
    pub blueprint_hash: Option<String>,
    pub stages: Vec<StageDraft>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageDraft {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub entry_criteria: Vec<Criterion>,
    #[serde(default)]
    pub exit_criteria: Vec<Criterion>,
    pub phases: Vec<PhaseDraft>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseDraft {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub tasks: Vec<TaskDraft>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskDraft {
    /// Unique within the plan; referenced by `depends_on`.
    pub key: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default = "default_tier")]
    pub min_tier: Tier,
    #[serde(default)]
    pub required_capabilities: Vec<String>,
    /// At least one is required.
    pub required_evidence: Vec<EvidenceRequirement>,
    #[serde(default)]
    pub lock_keys: Vec<String>,
    #[serde(default)]
    pub touches_paths: Vec<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

fn default_tier() -> Tier {
    Tier::Worker
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceRequirement {
    pub kind: EvidenceKind,
    #[serde(default)]
    pub description: Option<String>,
}

/// Entry/exit criteria. Free text is display-only and forces a manual human
/// signoff before the stage can advance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Criterion {
    Typed(TypedCriterion),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum TypedCriterion {
    AllPhasesComplete,
    NoBlockedTasks,
    AllTasksHaveEvidence,
    ManualHumanSignoff,
}
