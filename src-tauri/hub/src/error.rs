//! Typed Hub errors with stable, machine-readable codes for the UI and agents.

use serde::Serialize;

/// Stable error codes. Never rename an existing code; the UI and agents match on them.
pub mod codes {
    pub const INVALID_INPUT: &str = "input.invalid";
    pub const WORKSPACE_NOT_FOUND: &str = "workspace.not_found";
    pub const WORKSPACE_NAME_TAKEN: &str = "workspace.name_taken";
    pub const DB_LOCKED: &str = "db.locked";
    pub const DB_CORRUPT: &str = "db.corrupt";
    pub const DB_WRONG_KEY: &str = "db.wrong_key";
    pub const DB_MIGRATION_CHECKSUM: &str = "db.migration_checksum";
    pub const DB_CONSTRAINT: &str = "db.constraint";
    pub const KEYCHAIN_UNAVAILABLE: &str = "keychain.unavailable";
    pub const KEYCHAIN_CORRUPT: &str = "keychain.corrupt";
    pub const KEYCHAIN_MISSING_KEY: &str = "keychain.missing_key";
    pub const GRAPH_NODE_NOT_FOUND: &str = "graph.node_not_found";
    pub const GRAPH_EDGE_NOT_FOUND: &str = "graph.edge_not_found";
    pub const GRAPH_NODE_IN_USE: &str = "graph.node_in_use";
    pub const PROJECT_NOT_FOUND: &str = "project.not_found";
    pub const PROJECT_SLUG_TAKEN: &str = "project.slug_taken";
    pub const PLAN_NOT_FOUND: &str = "plan.not_found";
    pub const GIT_UNAVAILABLE: &str = "git.unavailable";
    pub const GIT_FAILED: &str = "git.failed";
    pub const GIT_NOT_A_REPO: &str = "git.not_a_repo";
    pub const GIT_TIMEOUT: &str = "git.timeout";
    pub const MERGE_FAILED: &str = "merge.failed";
    pub const LOCK_CONTENDED: &str = "lock.contended";
    pub const REVIEW_STALE_EVIDENCE: &str = "review.stale_evidence";
    pub const EVIDENCE_INVALID: &str = "evidence.invalid";
    pub const PRICE_MISSING: &str = "price.missing";
    pub const BUDGET_EXHAUSTED: &str = "budget.exhausted";
    pub const PROJECT_PAUSED: &str = "project.paused";
    pub const ESCALATION_NOT_FOUND: &str = "escalation.not_found";
    pub const ESCALATION_NOT_OPEN: &str = "escalation.not_open";
    pub const TASK_NOT_FOUND: &str = "task.not_found";
    pub const TASK_ILLEGAL_TRANSITION: &str = "state.illegal_transition";
    pub const TASK_STATE_CONFLICT: &str = "state.conflict";
    pub const TASK_FORBIDDEN: &str = "state.forbidden";
    pub const TASK_DEPS_NOT_READY: &str = "task.dependencies_not_ready";
    pub const TASK_TIER_TOO_LOW: &str = "task.tier_too_low";
    pub const TASK_CAPABILITY_MISSING: &str = "task.capability_missing";
    pub const LEASE_NOT_HELD: &str = "lease.not_held";
    pub const LEASE_NOT_FOUND: &str = "lease.not_found";
    pub const LEASE_STALE: &str = "lease.stale";
    pub const LEASE_RENEWAL_LIMIT: &str = "lease.renewal_limit";
    pub const REVIEW_SELF: &str = "review.self_review";
    pub const REVIEW_NOT_ELIGIBLE: &str = "review.not_eligible";
    pub const PROJECT_NOT_ACTIVE: &str = "project.not_active";
    pub const STAGE_NOT_FOUND: &str = "stage.not_found";
    pub const AGENT_NOT_FOUND: &str = "agent.not_found";
    pub const AGENT_NAME_TAKEN: &str = "agent.name_taken";
    pub const AUTH_INVALID_TOKEN: &str = "auth.invalid_token";
    pub const HOOK_BLOCKED: &str = "hook.blocked";
    pub const REVIEW_LEASE_HELD: &str = "review.lease_held";
    pub const REVIEW_LEASE_NOT_HELD: &str = "review.lease_not_held";
    pub const MERGE_CHECK_FAILED: &str = "merge_check_failed";
    pub const VAULT_CORRUPT: &str = "vault.corrupt";
    pub const TASK_AGENT_EXCLUDED: &str = "task.agent_excluded";
    pub const PROVIDER_NOT_FOUND: &str = "provider.not_found";
    pub const PROVIDER_NOT_CONFIGURED: &str = "provider.not_configured";
    pub const PROVIDER_NOT_CONNECTED: &str = "provider.not_connected";
    pub const PROVIDER_LOCAL_ONLY_BLOCKED: &str = "provider.local_only_blocked";
    pub const PROVIDER_AUTH_EXPIRED: &str = "provider.auth_expired";
    pub const PROVIDER_REQUEST_INVALID: &str = "provider.request_invalid";
    pub const PROVIDER_RATE_LIMITED: &str = "provider.rate_limited";
    pub const PROVIDER_UPSTREAM_FAILED: &str = "provider.upstream_failed";
    pub const PROVIDER_OAUTH_FAILED: &str = "provider.oauth_failed";
    pub const PROVIDER_OAUTH_SESSION_NOT_FOUND: &str = "provider.oauth_session_not_found";
    pub const CONVERSATION_NOT_FOUND: &str = "chat.conversation_not_found";
    pub const MESSAGE_NOT_FOUND: &str = "chat.message_not_found";
    pub const MEMORY_NOT_FOUND: &str = "memory.not_found";
    pub const CANVAS_UNMAPPED_FILES: &str = "canvas.unmapped_files_remaining";
    pub const CANVAS_FILE_NOT_FOUND: &str = "canvas.file_not_found";
    pub const ARCHITECTURE_DRIFT: &str = "architecture_drift";
    pub const CANVAS_PLAN_LOCKED: &str = "canvas.plan_locked";
    pub const CANVAS_CHANGE_ORDER_NOT_FOUND: &str = "canvas.change_order_not_found";
    pub const CANVAS_ICON_NOT_FOUND: &str = "canvas.icon_not_found";
    pub const CANVAS_INVALID_SVG: &str = "canvas.invalid_svg";
    pub const BROWSER_SESSION_NOT_FOUND: &str = "browser.session_not_found";
    pub const BROWSER_RULE_NOT_FOUND: &str = "browser.rule_not_found";
    pub const BROWSER_URL_BLOCKED: &str = "browser.url_blocked";
    pub const BROWSER_ORIGIN_DENIED: &str = "browser.origin_denied";
    pub const BROWSER_AUTH_REQUIRED: &str = "browser.auth_required";
    pub const BROWSER_PAYMENT_REQUIRED: &str = "browser.payment_required";
    pub const BROWSER_CAPTCHA_REQUIRED: &str = "browser.captcha_required";
    pub const BROWSER_DOWNLOAD_BLOCKED: &str = "browser.download_blocked";
    pub const BROWSER_HUMAN_TAKEOVER_ACTIVE: &str = "browser.human_takeover_active";
    pub const BROWSER_CDP_UNAVAILABLE: &str = "browser.cdp_unavailable";
    pub const BROWSER_ACTION_FAILED: &str = "browser.action_failed";
    pub const BROWSER_SESSION_LIMIT: &str = "browser.session_limit";
    pub const INTERNAL: &str = "internal";
}

pub type HubResult<T> = Result<T, HubError>;

#[derive(Debug, thiserror::Error)]
pub enum HubError {
    #[error("invalid input: {message}")]
    InvalidInput {
        field: Option<String>,
        message: String,
    },

    #[error("workspace not found: {id}")]
    WorkspaceNotFound { id: String },

    #[error("workspace name already in use: {name}")]
    WorkspaceNameTaken { name: String },

    #[error("database is locked by another connection")]
    DbLocked,

    #[error("database is corrupt or unreadable: {message}")]
    DbCorrupt { message: String },

    #[error("database key is wrong or the database is not a Hierarchy database")]
    DbWrongKey,

    #[error("OS keychain unavailable: {message}")]
    KeychainUnavailable { message: String },

    #[error("keychain entry is corrupt: {message}")]
    KeychainCorrupt { message: String },

    #[error(
        "keychain entry '{name}' is missing but existing data needs it; refusing to generate a new key"
    )]
    KeychainMissingKey { name: String },

    #[error("migration {version} ({name}) was modified after being applied; refusing to start")]
    MigrationChecksum { version: i64, name: String },

    #[error("database constraint rejected the operation: {message}")]
    DbConstraint { message: String },

    #[error("graph node not found: {id}")]
    GraphNodeNotFound { id: String },

    #[error("graph edge not found: {id}")]
    GraphEdgeNotFound { id: String },

    #[error("graph node is still referenced and cannot be deleted: {id}")]
    GraphNodeInUse { id: String },

    #[error("project not found: {id}")]
    ProjectNotFound { id: String },

    #[error("a project with slug '{slug}' already exists in this workspace")]
    ProjectSlugTaken { slug: String },

    #[error("plan version not found: {id}")]
    PlanNotFound { id: String },

    #[error("git is unavailable: {message}")]
    GitUnavailable { message: String },

    #[error("git command failed ({exit_code:?}): {command}: {stderr}")]
    GitFailed {
        command: String,
        exit_code: Option<i32>,
        stderr: String,
    },

    #[error("not a git repository: {path}")]
    GitNotARepo { path: String },

    #[error("git command timed out: {command}")]
    GitTimeout { command: String },

    #[error("merge failed: {reason}")]
    MergeFailed { reason: String },

    #[error("lock '{lock_key}' is held by task {holder_task_id}")]
    LockContended {
        lock_key: String,
        holder_task_id: String,
    },

    #[error("review for task {task_id} does not match the latest evidence set")]
    ReviewStaleEvidence { task_id: String },

    #[error("task {task_id} failed evidence validation: {message}")]
    EvidenceInvalid {
        task_id: String,
        missing: Vec<String>,
        findings: Vec<crate::evidence::findings::Finding>,
        message: String,
    },

    #[error("escalation not found: {id}")]
    EscalationNotFound { id: String },

    #[error("escalation is not open: {id}")]
    EscalationNotOpen { id: String },

    #[error("no price configured for {provider}/{model}")]
    PriceMissing { provider: String, model: String },

    #[error("{scope} budget exhausted for {scope_id}")]
    BudgetExhausted { scope: String, scope_id: String },

    #[error("project {project_id} is paused")]
    ProjectPaused { project_id: String },

    #[error("task not found: {id}")]
    TaskNotFound { id: String },

    #[error("illegal transition: {event} from {from} (task {task_id})")]
    IllegalTransition {
        task_id: String,
        from: String,
        event: String,
    },

    #[error("task {task_id} changed concurrently (expected version {expected}, actual {actual})")]
    StateConflict {
        task_id: String,
        expected: i64,
        actual: i64,
    },

    #[error("{actor} may not perform '{action}'")]
    Forbidden { action: String, actor: String },

    #[error("task {task_id} is waiting on dependency {blocked_by}")]
    DependenciesNotReady { task_id: String, blocked_by: String },

    #[error("task {task_id} requires tier {required}, actor has {actual:?}")]
    TierTooLow {
        task_id: String,
        required: String,
        actual: Option<String>,
    },

    #[error("task {task_id} is missing capabilities: {missing:?}")]
    CapabilityMissing {
        task_id: String,
        missing: Vec<String>,
    },

    #[error("agent does not hold the lease for task {task_id}")]
    LeaseNotHeld { task_id: String },

    #[error("task {task_id} has no active lease")]
    LeaseNotFound { task_id: String },

    #[error("the fencing token for task {task_id} is stale (lease expired or was re-claimed)")]
    LeaseStale { task_id: String },

    #[error("task {task_id} lease reached its renewal limit")]
    LeaseRenewalLimit { task_id: String },

    #[error("agent worked on task {task_id} and cannot review it")]
    SelfReview { task_id: String },

    #[error("agent is not eligible to review task {task_id}: {reason}")]
    ReviewerNotEligible { task_id: String, reason: String },

    #[error("project {project_id} is not active (status: {status})")]
    ProjectNotActive { project_id: String, status: String },

    #[error("stage not found: {id}")]
    StageNotFound { id: String },

    #[error("agent not found: {id}")]
    AgentNotFound { id: String },

    #[error("an agent named '{name}' already exists")]
    AgentNameTaken { name: String },

    #[error("the bearer token is missing, unknown or revoked")]
    InvalidToken,

    #[error("hook blocked task {task_id}: {message}")]
    HookBlocked {
        task_id: String,
        findings: Vec<crate::hooks::HookFinding>,
        message: String,
    },

    #[error("task {task_id} is being reviewed by {holder}")]
    ReviewLeaseHeld { task_id: String, holder: String },

    #[error("agent does not hold the review lease for task {task_id}")]
    ReviewLeaseNotHeld { task_id: String },

    #[error("merge check failed: {reason}")]
    MergeCheckFailed { reason: String },

    #[error("evidence vault blob is corrupt: {message}")]
    VaultCorrupt { message: String },

    #[error("agent is excluded from claiming task {task_id}")]
    AgentExcluded { task_id: String },

    #[error("provider not found: {id}")]
    ProviderNotFound { id: String },

    #[error("no tier route configured for role '{role}'")]
    ProviderNotConfigured { role: String },

    #[error("provider '{provider_id}' has no credentials")]
    ProviderNotConnected { provider_id: String },

    #[error("project is local-only; provider '{provider_id}' is not a loopback provider")]
    ProviderLocalOnlyBlocked { provider_id: String },

    #[error("provider '{provider_id}' authentication expired or was rejected")]
    ProviderAuthExpired { provider_id: String },

    #[error("provider rejected the request: {message}")]
    ProviderRequestInvalid { message: String },

    #[error("provider rate limited the request: {message}")]
    ProviderRateLimited { message: String },

    #[error("provider request failed: {message}")]
    ProviderUpstreamFailed { message: String },

    #[error("provider sign-in failed: {message}")]
    ProviderOAuthFailed { message: String },

    #[error("provider sign-in session not found: {session_id}")]
    ProviderOAuthSessionNotFound { session_id: String },

    #[error("conversation not found: {id}")]
    ConversationNotFound { id: String },

    #[error("message not found: {id}")]
    MessageNotFound { id: String },

    #[error("memory entry not found: {id}")]
    MemoryNotFound { id: String },

    #[error("cannot close phase: {count} unmapped merged file(s) remain: {}", paths.join(", "))]
    CanvasUnmappedFiles { count: usize, paths: Vec<String> },

    #[error("file path does not exist in the integration worktree: {path}")]
    CanvasFileNotFound { path: String },

    #[error("architectural drift blocked merge: {message}")]
    ArchitectureDrift {
        message: String,
        violations: Vec<serde_json::Value>,
    },

    #[error("architecture plan is locked: {message}")]
    CanvasPlanLocked { message: String },

    #[error("change order not found: {id}")]
    CanvasChangeOrderNotFound { id: String },

    #[error("icon not found: {library}:{name}")]
    CanvasIconNotFound { library: String, name: String },

    #[error("invalid SVG: {message}")]
    CanvasInvalidSvg { message: String },

    #[error("browser session not found: {id}")]
    BrowserSessionNotFound { id: String },

    #[error("browser actuation rule not found: {id}")]
    BrowserRuleNotFound { id: String },

    #[error("browser URL blocked ({reason}): {url}")]
    BrowserUrlBlocked { url: String, reason: String },

    #[error("browser origin denied: {origin} ({reason})")]
    BrowserOriginDenied { origin: String, reason: String },

    #[error("browser blocked: human sign-in required for {origin}")]
    BrowserAuthRequired { origin: String, url: String },

    #[error("browser blocked: human payment required for {origin}")]
    BrowserPaymentRequired { origin: String, url: String },

    #[error("browser blocked: CAPTCHA or anti-bot verification required on {origin}")]
    BrowserCaptchaRequired { origin: String, url: String },

    #[error("browser download blocked ({reason}): {filename}")]
    BrowserDownloadBlocked { filename: String, reason: String },

    #[error("browser session {session_id} is currently under human takeover")]
    BrowserHumanTakeoverActive { session_id: String },

    #[error("CDP Chromium runtime unavailable: {message}")]
    BrowserCdpUnavailable { message: String },

    #[error("browser action failed: {message}")]
    BrowserActionFailed { message: String },

    #[error("browser session limit reached (max {max} concurrent sessions)")]
    BrowserSessionLimit { max: usize },

    #[error("internal error: {message}")]
    Internal { message: String },
}

impl HubError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            HubError::InvalidInput { .. } => codes::INVALID_INPUT,
            HubError::WorkspaceNotFound { .. } => codes::WORKSPACE_NOT_FOUND,
            HubError::WorkspaceNameTaken { .. } => codes::WORKSPACE_NAME_TAKEN,
            HubError::DbLocked => codes::DB_LOCKED,
            HubError::DbCorrupt { .. } => codes::DB_CORRUPT,
            HubError::DbWrongKey => codes::DB_WRONG_KEY,
            HubError::MigrationChecksum { .. } => codes::DB_MIGRATION_CHECKSUM,
            HubError::DbConstraint { .. } => codes::DB_CONSTRAINT,
            HubError::GraphNodeNotFound { .. } => codes::GRAPH_NODE_NOT_FOUND,
            HubError::GraphEdgeNotFound { .. } => codes::GRAPH_EDGE_NOT_FOUND,
            HubError::GraphNodeInUse { .. } => codes::GRAPH_NODE_IN_USE,
            HubError::ProjectNotFound { .. } => codes::PROJECT_NOT_FOUND,
            HubError::ProjectSlugTaken { .. } => codes::PROJECT_SLUG_TAKEN,
            HubError::PlanNotFound { .. } => codes::PLAN_NOT_FOUND,
            HubError::GitUnavailable { .. } => codes::GIT_UNAVAILABLE,
            HubError::GitFailed { .. } => codes::GIT_FAILED,
            HubError::GitNotARepo { .. } => codes::GIT_NOT_A_REPO,
            HubError::GitTimeout { .. } => codes::GIT_TIMEOUT,
            HubError::MergeFailed { .. } => codes::MERGE_FAILED,
            HubError::LockContended { .. } => codes::LOCK_CONTENDED,
            HubError::ReviewStaleEvidence { .. } => codes::REVIEW_STALE_EVIDENCE,
            HubError::EvidenceInvalid { .. } => codes::EVIDENCE_INVALID,
            HubError::EscalationNotFound { .. } => codes::ESCALATION_NOT_FOUND,
            HubError::EscalationNotOpen { .. } => codes::ESCALATION_NOT_OPEN,
            HubError::PriceMissing { .. } => codes::PRICE_MISSING,
            HubError::BudgetExhausted { .. } => codes::BUDGET_EXHAUSTED,
            HubError::ProjectPaused { .. } => codes::PROJECT_PAUSED,
            HubError::TaskNotFound { .. } => codes::TASK_NOT_FOUND,
            HubError::IllegalTransition { .. } => codes::TASK_ILLEGAL_TRANSITION,
            HubError::StateConflict { .. } => codes::TASK_STATE_CONFLICT,
            HubError::Forbidden { .. } => codes::TASK_FORBIDDEN,
            HubError::DependenciesNotReady { .. } => codes::TASK_DEPS_NOT_READY,
            HubError::TierTooLow { .. } => codes::TASK_TIER_TOO_LOW,
            HubError::CapabilityMissing { .. } => codes::TASK_CAPABILITY_MISSING,
            HubError::LeaseNotHeld { .. } => codes::LEASE_NOT_HELD,
            HubError::LeaseNotFound { .. } => codes::LEASE_NOT_FOUND,
            HubError::LeaseStale { .. } => codes::LEASE_STALE,
            HubError::LeaseRenewalLimit { .. } => codes::LEASE_RENEWAL_LIMIT,
            HubError::SelfReview { .. } => codes::REVIEW_SELF,
            HubError::ReviewerNotEligible { .. } => codes::REVIEW_NOT_ELIGIBLE,
            HubError::ProjectNotActive { .. } => codes::PROJECT_NOT_ACTIVE,
            HubError::StageNotFound { .. } => codes::STAGE_NOT_FOUND,
            HubError::AgentNotFound { .. } => codes::AGENT_NOT_FOUND,
            HubError::AgentNameTaken { .. } => codes::AGENT_NAME_TAKEN,
            HubError::InvalidToken => codes::AUTH_INVALID_TOKEN,
            HubError::HookBlocked { .. } => codes::HOOK_BLOCKED,
            HubError::ReviewLeaseHeld { .. } => codes::REVIEW_LEASE_HELD,
            HubError::ReviewLeaseNotHeld { .. } => codes::REVIEW_LEASE_NOT_HELD,
            HubError::MergeCheckFailed { .. } => codes::MERGE_CHECK_FAILED,
            HubError::VaultCorrupt { .. } => codes::VAULT_CORRUPT,
            HubError::AgentExcluded { .. } => codes::TASK_AGENT_EXCLUDED,
            HubError::ProviderNotFound { .. } => codes::PROVIDER_NOT_FOUND,
            HubError::ProviderNotConfigured { .. } => codes::PROVIDER_NOT_CONFIGURED,
            HubError::ProviderNotConnected { .. } => codes::PROVIDER_NOT_CONNECTED,
            HubError::ProviderLocalOnlyBlocked { .. } => codes::PROVIDER_LOCAL_ONLY_BLOCKED,
            HubError::ProviderAuthExpired { .. } => codes::PROVIDER_AUTH_EXPIRED,
            HubError::ProviderRequestInvalid { .. } => codes::PROVIDER_REQUEST_INVALID,
            HubError::ProviderRateLimited { .. } => codes::PROVIDER_RATE_LIMITED,
            HubError::ProviderUpstreamFailed { .. } => codes::PROVIDER_UPSTREAM_FAILED,
            HubError::ProviderOAuthFailed { .. } => codes::PROVIDER_OAUTH_FAILED,
            HubError::ProviderOAuthSessionNotFound { .. } => {
                codes::PROVIDER_OAUTH_SESSION_NOT_FOUND
            }
            HubError::ConversationNotFound { .. } => codes::CONVERSATION_NOT_FOUND,
            HubError::MessageNotFound { .. } => codes::MESSAGE_NOT_FOUND,
            HubError::MemoryNotFound { .. } => codes::MEMORY_NOT_FOUND,
            HubError::CanvasUnmappedFiles { .. } => codes::CANVAS_UNMAPPED_FILES,
            HubError::CanvasFileNotFound { .. } => codes::CANVAS_FILE_NOT_FOUND,
            HubError::ArchitectureDrift { .. } => codes::ARCHITECTURE_DRIFT,
            HubError::CanvasPlanLocked { .. } => codes::CANVAS_PLAN_LOCKED,
            HubError::CanvasChangeOrderNotFound { .. } => codes::CANVAS_CHANGE_ORDER_NOT_FOUND,
            HubError::CanvasIconNotFound { .. } => codes::CANVAS_ICON_NOT_FOUND,
            HubError::CanvasInvalidSvg { .. } => codes::CANVAS_INVALID_SVG,
            HubError::BrowserSessionNotFound { .. } => codes::BROWSER_SESSION_NOT_FOUND,
            HubError::BrowserRuleNotFound { .. } => codes::BROWSER_RULE_NOT_FOUND,
            HubError::BrowserUrlBlocked { .. } => codes::BROWSER_URL_BLOCKED,
            HubError::BrowserOriginDenied { .. } => codes::BROWSER_ORIGIN_DENIED,
            HubError::BrowserAuthRequired { .. } => codes::BROWSER_AUTH_REQUIRED,
            HubError::BrowserPaymentRequired { .. } => codes::BROWSER_PAYMENT_REQUIRED,
            HubError::BrowserCaptchaRequired { .. } => codes::BROWSER_CAPTCHA_REQUIRED,
            HubError::BrowserDownloadBlocked { .. } => codes::BROWSER_DOWNLOAD_BLOCKED,
            HubError::BrowserHumanTakeoverActive { .. } => codes::BROWSER_HUMAN_TAKEOVER_ACTIVE,
            HubError::BrowserCdpUnavailable { .. } => codes::BROWSER_CDP_UNAVAILABLE,
            HubError::BrowserActionFailed { .. } => codes::BROWSER_ACTION_FAILED,
            HubError::BrowserSessionLimit { .. } => codes::BROWSER_SESSION_LIMIT,
            HubError::KeychainUnavailable { .. } => codes::KEYCHAIN_UNAVAILABLE,
            HubError::KeychainCorrupt { .. } => codes::KEYCHAIN_CORRUPT,
            HubError::KeychainMissingKey { .. } => codes::KEYCHAIN_MISSING_KEY,
            HubError::Internal { .. } => codes::INTERNAL,
        }
    }

    /// Whether retrying the same operation later may succeed.
    pub fn retryable(&self) -> bool {
        matches!(
            self,
            HubError::DbLocked
                | HubError::ReviewLeaseHeld { .. }
                | HubError::ProviderRateLimited { .. }
                | HubError::ProviderUpstreamFailed { .. }
                | HubError::BrowserHumanTakeoverActive { .. }
        )
    }

    /// Structured findings carried by validation or hook errors, when any.
    pub fn findings(&self) -> Option<serde_json::Value> {
        match self {
            HubError::EvidenceInvalid { findings, .. } => Some(serde_json::json!(findings)),
            HubError::HookBlocked { findings, .. } => Some(serde_json::json!(findings)),
            HubError::ArchitectureDrift { violations, .. } => Some(serde_json::json!(violations)),
            HubError::CanvasUnmappedFiles { paths, .. } => Some(serde_json::json!(paths)),
            _ => None,
        }
    }

    pub fn invalid_input(message: impl Into<String>) -> Self {
        HubError::InvalidInput {
            field: None,
            message: message.into(),
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        HubError::Internal {
            message: message.into(),
        }
    }
}

#[derive(Serialize)]
struct HubErrorWire<'a> {
    code: &'a str,
    message: String,
    retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    findings: Option<serde_json::Value>,
}

impl Serialize for HubError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        HubErrorWire {
            code: self.code(),
            message: self.to_string(),
            retryable: self.retryable(),
            findings: self.findings(),
        }
        .serialize(serializer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_shape_has_code_message_retryable() {
        let err = HubError::DbLocked;
        let json = serde_json::to_value(&err).unwrap();
        assert_eq!(json["code"], "db.locked");
        assert_eq!(json["retryable"], true);
        assert!(json["message"].as_str().unwrap().contains("locked"));

        let err = HubError::WorkspaceNotFound { id: "ws-1".into() };
        let json = serde_json::to_value(&err).unwrap();
        assert_eq!(json["code"], "workspace.not_found");
        assert_eq!(json["retryable"], false);
    }

    #[test]
    fn codes_are_unique() {
        let all = [
            HubError::invalid_input("x"),
            HubError::WorkspaceNotFound { id: "x".into() },
            HubError::WorkspaceNameTaken { name: "x".into() },
            HubError::DbLocked,
            HubError::DbCorrupt {
                message: "x".into(),
            },
            HubError::DbWrongKey,
            HubError::MigrationChecksum {
                version: 1,
                name: "x".into(),
            },
            HubError::DbConstraint {
                message: "x".into(),
            },
            HubError::GraphNodeNotFound { id: "x".into() },
            HubError::GraphEdgeNotFound { id: "x".into() },
            HubError::GraphNodeInUse { id: "x".into() },
            HubError::ProjectNotFound { id: "x".into() },
            HubError::ProjectSlugTaken { slug: "x".into() },
            HubError::PlanNotFound { id: "x".into() },
            HubError::GitUnavailable {
                message: "x".into(),
            },
            HubError::GitFailed {
                command: "x".into(),
                exit_code: None,
                stderr: "x".into(),
            },
            HubError::GitNotARepo { path: "x".into() },
            HubError::GitTimeout {
                command: "x".into(),
            },
            HubError::TaskNotFound { id: "x".into() },
            HubError::IllegalTransition {
                task_id: "x".into(),
                from: "pending".into(),
                event: "start".into(),
            },
            HubError::StateConflict {
                task_id: "x".into(),
                expected: 1,
                actual: 2,
            },
            HubError::Forbidden {
                action: "x".into(),
                actor: "x".into(),
            },
            HubError::DependenciesNotReady {
                task_id: "x".into(),
                blocked_by: "y".into(),
            },
            HubError::TierTooLow {
                task_id: "x".into(),
                required: "reviewer".into(),
                actual: None,
            },
            HubError::CapabilityMissing {
                task_id: "x".into(),
                missing: vec!["git".into()],
            },
            HubError::LeaseNotHeld {
                task_id: "x".into(),
            },
            HubError::SelfReview {
                task_id: "x".into(),
            },
            HubError::ReviewerNotEligible {
                task_id: "x".into(),
                reason: "y".into(),
            },
            HubError::ProjectNotActive {
                project_id: "x".into(),
                status: "paused".into(),
            },
            HubError::StageNotFound { id: "x".into() },
            HubError::AgentNotFound { id: "x".into() },
            HubError::AgentNameTaken { name: "x".into() },
            HubError::InvalidToken,
            HubError::HookBlocked {
                task_id: "x".into(),
                findings: vec![],
                message: "x".into(),
            },
            HubError::ReviewLeaseHeld {
                task_id: "x".into(),
                holder: "y".into(),
            },
            HubError::ReviewLeaseNotHeld {
                task_id: "x".into(),
            },
            HubError::MergeCheckFailed { reason: "x".into() },
            HubError::VaultCorrupt {
                message: "x".into(),
            },
            HubError::AgentExcluded {
                task_id: "x".into(),
            },
            HubError::KeychainUnavailable {
                message: "x".into(),
            },
            HubError::KeychainCorrupt {
                message: "x".into(),
            },
            HubError::KeychainMissingKey { name: "x".into() },
            HubError::ProviderNotFound { id: "x".into() },
            HubError::ProviderNotConfigured { role: "x".into() },
            HubError::ProviderNotConnected {
                provider_id: "x".into(),
            },
            HubError::ProviderLocalOnlyBlocked {
                provider_id: "x".into(),
            },
            HubError::ProviderAuthExpired {
                provider_id: "x".into(),
            },
            HubError::ProviderRequestInvalid {
                message: "x".into(),
            },
            HubError::ProviderRateLimited {
                message: "x".into(),
            },
            HubError::ProviderUpstreamFailed {
                message: "x".into(),
            },
            HubError::ProviderOAuthFailed {
                message: "x".into(),
            },
            HubError::ProviderOAuthSessionNotFound {
                session_id: "x".into(),
            },
            HubError::ConversationNotFound { id: "x".into() },
            HubError::MessageNotFound { id: "x".into() },
            HubError::MemoryNotFound { id: "x".into() },
            HubError::BrowserSessionNotFound { id: "x".into() },
            HubError::BrowserRuleNotFound { id: "x".into() },
            HubError::BrowserUrlBlocked {
                url: "http://127.0.0.1".into(),
                reason: "ssrf".into(),
            },
            HubError::BrowserOriginDenied {
                origin: "https://example.com".into(),
                reason: "denied".into(),
            },
            HubError::BrowserAuthRequired {
                origin: "https://accounts.google.com".into(),
                url: "https://accounts.google.com".into(),
            },
            HubError::BrowserPaymentRequired {
                origin: "https://checkout.stripe.com".into(),
                url: "https://checkout.stripe.com".into(),
            },
            HubError::BrowserCaptchaRequired {
                origin: "https://example.com".into(),
                url: "https://example.com".into(),
            },
            HubError::BrowserDownloadBlocked {
                filename: "evil.exe".into(),
                reason: "ext".into(),
            },
            HubError::BrowserHumanTakeoverActive {
                session_id: "x".into(),
            },
            HubError::BrowserCdpUnavailable {
                message: "x".into(),
            },
            HubError::BrowserActionFailed {
                message: "x".into(),
            },
            HubError::BrowserSessionLimit { max: 4 },
            HubError::internal("x"),
        ];
        let mut codes: Vec<_> = all.iter().map(|e| e.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
    }
}
