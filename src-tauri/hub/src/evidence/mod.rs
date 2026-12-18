//! Evidence records: append-only, checksummed proof that work was done.
//!
//! Phase 3 adds the encrypted vault, per-kind validators, parsers and the
//! anti-fake / hook validation pipeline.

use std::str::FromStr;

use serde::{Deserialize, Serialize};

pub mod diff;
pub mod findings;
pub mod parsers;
pub mod store;
pub mod validate;
pub mod vault;

pub use findings::Finding;

/// The kinds of machine-verifiable evidence a task can require.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    TestOutput,
    FileDiff,
    Screenshot,
    CommandResult,
    LogOutput,
    Assertion,
}

impl EvidenceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EvidenceKind::TestOutput => "test_output",
            EvidenceKind::FileDiff => "file_diff",
            EvidenceKind::Screenshot => "screenshot",
            EvidenceKind::CommandResult => "command_result",
            EvidenceKind::LogOutput => "log_output",
            EvidenceKind::Assertion => "assertion",
        }
    }
}

impl FromStr for EvidenceKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "test_output" => Ok(EvidenceKind::TestOutput),
            "file_diff" => Ok(EvidenceKind::FileDiff),
            "screenshot" => Ok(EvidenceKind::Screenshot),
            "command_result" => Ok(EvidenceKind::CommandResult),
            "log_output" => Ok(EvidenceKind::LogOutput),
            "assertion" => Ok(EvidenceKind::Assertion),
            other => Err(format!("unknown evidence kind '{other}'")),
        }
    }
}
