//! Machine-readable validation findings. Codes are stable and documented in
//! `.docs/ui-contract.md`; the UI matches on `code`, never on `message`.

use serde::{Deserialize, Serialize};
use serde_json::json;

pub mod codes {
    pub const MISSING_KIND: &str = "evidence.missing_kind";
    pub const TESTS_FAILED: &str = "evidence.tests_failed";
    pub const NO_TESTS_RAN: &str = "evidence.no_tests_ran";
    pub const UNPARSEABLE_TEST_OUTPUT: &str = "evidence.unparseable_test_output";
    pub const CLAIM_UNBACKED: &str = "evidence.claim_unbacked";
    pub const REPLAYED: &str = "evidence.replayed";
    pub const STALE: &str = "evidence.stale";
    pub const DIFF_MISMATCH: &str = "evidence.diff_mismatch";
    pub const DIFF_EMPTY: &str = "evidence.diff_empty";
    pub const SCREENSHOT_INVALID: &str = "evidence.screenshot_invalid";
    pub const COMMAND_FAILED: &str = "evidence.command_failed";
    pub const COMMAND_MISMATCH: &str = "evidence.command_mismatch";
    pub const TOO_LARGE: &str = "evidence.too_large";
    pub const TOO_MANY: &str = "evidence.too_many";
    pub const SECRET_DETECTED: &str = "evidence.secret_detected";
    pub const LOG_INVALID: &str = "evidence.log_invalid";
    pub const PATTERN_MISSING: &str = "evidence.pattern_missing";
    pub const ASSERTION_EMPTY: &str = "evidence.assertion_empty";
    pub const HOOK_BLOCKED: &str = "hook.blocked";
    pub const HOOK_TIMEOUT: &str = "hook.timeout";
}

pub const SEVERITY_ERROR: &str = "error";
pub const SEVERITY_WARNING: &str = "warning";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_id: Option<String>,
    pub message: String,
    pub severity: String,
}

impl Finding {
    pub fn error(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            kind: None,
            evidence_id: None,
            message: message.into(),
            severity: SEVERITY_ERROR.to_string(),
        }
    }

    pub fn warning(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            kind: None,
            evidence_id: None,
            message: message.into(),
            severity: SEVERITY_WARNING.to_string(),
        }
    }

    pub fn kind(mut self, kind: impl Into<String>) -> Self {
        self.kind = Some(kind.into());
        self
    }

    pub fn evidence(mut self, id: impl Into<String>) -> Self {
        self.evidence_id = Some(id.into());
        self
    }

    pub fn is_error(&self) -> bool {
        self.severity == SEVERITY_ERROR
    }

    pub fn to_json(&self) -> serde_json::Value {
        json!(self)
    }
}
