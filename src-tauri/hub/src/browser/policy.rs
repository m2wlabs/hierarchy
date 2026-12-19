//! Browser security & actuation policy gate (B3).
//!
//! Enforces:
//! * Split URL policy between `read_url` (passive research: public-only SSRF guard)
//!   and `execute_url` (interactive CDP: project `dev_ports` allowed, Hub MCP port
//!   ALWAYS hard-blocked, Auth/IdP & Payment hosts hard-blocked, CAPTCHA detection).
//! * Scoped actuation rules evaluated in strict precedence:
//!   Hard Blocks -> `Deny` -> `Ask` -> `Allow`
//!   across scopes: `global` -> `workspace` -> `project` -> `session` -> `task_once`.
//! * Download extension hard-blocklist + `data:`/`blob:` always-ask guard.
//! * Interactive human permission waiter channel (`browser.permission_required`).

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::str::FromStr;
use std::sync::Mutex;
use std::time::Duration;

use globset::{GlobBuilder, GlobMatcher};
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::oneshot;
use url::Url;

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::{BrowserRuleId, BrowserSessionId, ProjectId, TaskId, WorkspaceId};
use crate::mcp::PORT_SETTING_KEY;
use crate::settings::{self, Scope as SettingsScope};

pub const DEFAULT_PERMISSION_TIMEOUT_SECS: u64 = 120;

/// Protected identity-provider / authentication host patterns that agents may
/// never actuate autonomously (`BLOCKED / AUTH_REQUIRED`).
const PROTECTED_AUTH_HOSTS: &[&str] = &[
    "accounts.google.com",
    "signin.aws.amazon.com",
    "login.microsoftonline.com",
    "login.live.com",
    "appleid.apple.com",
    "idmsa.apple.com",
    "*.okta.com",
    "*.oktapreview.com",
    "*.auth0.com",
    "*.onelogin.com",
    "*.duosecurity.com",
    "accounts.firefox.com",
    "id.atlassian.com",
    "auth.atlassian.com",
    "login.salesforce.com",
    "sso.godaddy.com",
    "accounts.spotify.com",
];

/// Host + path-prefix pairs treated as protected sign-in endpoints.
const PROTECTED_AUTH_PATHS: &[(&str, &str)] = &[
    ("github.com", "/login"),
    ("github.com", "/session"),
    ("github.com", "/sessions"),
    ("gitlab.com", "/users/sign_in"),
    ("x.com", "/i/flow/login"),
    ("twitter.com", "/i/flow/login"),
    ("discord.com", "/login"),
    ("slack.com", "/signin"),
];

/// Protected payment / checkout host patterns (`BLOCKED / PAYMENT_REQUIRED`).
const PROTECTED_PAYMENT_HOSTS: &[&str] = &[
    "checkout.stripe.com",
    "billing.stripe.com",
    "js.stripe.com",
    "paypal.com",
    "*.paypal.com",
    "*.adyen.com",
    "*.braintreegateway.com",
    "pay.google.com",
    "wallet.google.com",
    "payments.google.com",
    "checkout.shopify.com",
    "shop.app",
    "checkout.paddle.com",
    "pay.paddle.com",
    "checkout.lemonsqueezy.com",
    "*.klarna.com",
    "*.squareup.com",
    "checkout.square.site",
];

/// Dangerous / executable / active-script extensions hard-blocked from downloads
/// in agent browser tabs.
const BLOCKED_DOWNLOAD_EXTENSIONS: &[&str] = &[
    "exe", "msi", "com", "scr", "dll", "bat", "cmd", "ps1", "vbs", "js", "mjs", "jse", "wsf", "sh",
    "dmg", "pkg", "app", "deb", "rpm", "appimage", "html", "htm", "xhtml", "svg", "wasm", "lnk",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleScope {
    Global,
    Workspace,
    Project,
}

impl RuleScope {
    pub fn as_str(self) -> &'static str {
        match self {
            RuleScope::Global => "global",
            RuleScope::Workspace => "workspace",
            RuleScope::Project => "project",
        }
    }
}

impl FromStr for RuleScope {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "global" => Ok(RuleScope::Global),
            "workspace" => Ok(RuleScope::Workspace),
            "project" => Ok(RuleScope::Project),
            other => Err(format!("unknown browser rule scope '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    ReadUrl,
    ExecuteUrl,
    DownloadUrl,
}

impl ActionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ActionKind::ReadUrl => "read_url",
            ActionKind::ExecuteUrl => "execute_url",
            ActionKind::DownloadUrl => "download_url",
        }
    }
}

impl FromStr for ActionKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "read_url" => Ok(ActionKind::ReadUrl),
            "execute_url" => Ok(ActionKind::ExecuteUrl),
            "download_url" => Ok(ActionKind::DownloadUrl),
            other => Err(format!("unknown browser action kind '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleEffect {
    Allow,
    Ask,
    Deny,
}

impl RuleEffect {
    pub fn as_str(self) -> &'static str {
        match self {
            RuleEffect::Allow => "allow",
            RuleEffect::Ask => "ask",
            RuleEffect::Deny => "deny",
        }
    }
}

impl FromStr for RuleEffect {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "allow" => Ok(RuleEffect::Allow),
            "ask" => Ok(RuleEffect::Ask),
            "deny" => Ok(RuleEffect::Deny),
            other => Err(format!("unknown browser rule effect '{other}'")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserActuationRule {
    pub id: BrowserRuleId,
    pub scope: RuleScope,
    pub scope_ref: String,
    pub action_kind: ActionKind,
    pub origin_glob: String,
    pub effect: RuleEffect,
    pub created_by: String,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
pub struct UpsertRuleInput {
    pub scope: RuleScope,
    pub scope_ref: String,
    pub action_kind: ActionKind,
    pub origin_glob: String,
    pub effect: RuleEffect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionDecisionKind {
    AllowOnce,
    AllowSession,
    AllowAlways,
    Deny,
}

impl FromStr for PermissionDecisionKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "allow_once" => Ok(PermissionDecisionKind::AllowOnce),
            "allow_session" => Ok(PermissionDecisionKind::AllowSession),
            "allow_always" => Ok(PermissionDecisionKind::AllowAlways),
            "deny" => Ok(PermissionDecisionKind::Deny),
            other => Err(format!("unknown permission decision '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionDecision {
    pub decision: PermissionDecisionKind,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingPermissionRequest {
    pub request_id: String,
    pub session_id: String,
    pub workspace_id: String,
    pub project_id: Option<String>,
    pub agent_id: Option<String>,
    pub task_id: Option<String>,
    pub action: String,
    pub origin: String,
    pub url: String,
    pub reason: Option<String>,
    pub created_at: i64,
}

struct PendingWaiter {
    request: PendingPermissionRequest,
    responder: oneshot::Sender<PermissionDecision>,
}

/// Process-wide runtime state for interactive browser permission prompts and
/// ephemeral session / task-once allow grants.
#[derive(Default)]
pub struct PermissionBroker {
    pending: Mutex<HashMap<String, PendingWaiter>>,
    /// Session-scoped allowances: `(session_id, action_kind, origin_key)`
    session_allows: Mutex<HashSet<(String, ActionKind, String)>>,
    /// Task-once allowances: `(task_id, action_kind, origin_key)`
    task_once_allows: Mutex<HashSet<(String, ActionKind, String)>>,
}

impl PermissionBroker {
    pub fn list_pending(&self) -> Vec<PendingPermissionRequest> {
        let guard = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut items: Vec<_> = guard.values().map(|w| w.request.clone()).collect();
        items.sort_by_key(|r| r.created_at);
        items
    }

    pub fn has_session_allow(
        &self,
        session_id: &str,
        action: ActionKind,
        origin_key: &str,
    ) -> bool {
        self.session_allows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains(&(
                session_id.to_string(),
                action,
                origin_key.to_ascii_lowercase(),
            ))
    }

    pub fn grant_session_allow(&self, session_id: &str, action: ActionKind, origin_key: &str) {
        self.session_allows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert((
                session_id.to_string(),
                action,
                origin_key.to_ascii_lowercase(),
            ));
    }

    pub fn clear_session(&self, session_id: &str) {
        self.session_allows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .retain(|(sid, _, _)| sid != session_id);
        let mut guard = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let to_drop: Vec<String> = guard
            .iter()
            .filter(|(_, w)| w.request.session_id == session_id)
            .map(|(k, _)| k.clone())
            .collect();
        for key in to_drop {
            if let Some(waiter) = guard.remove(&key) {
                let _ = waiter.responder.send(PermissionDecision {
                    decision: PermissionDecisionKind::Deny,
                    note: Some("session closed".into()),
                });
            }
        }
    }

    pub fn has_task_once_allow(&self, task_id: &str, action: ActionKind, origin_key: &str) -> bool {
        self.task_once_allows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains(&(task_id.to_string(), action, origin_key.to_ascii_lowercase()))
    }

    pub fn grant_task_once_allow(&self, task_id: &str, action: ActionKind, origin_key: &str) {
        self.task_once_allows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert((task_id.to_string(), action, origin_key.to_ascii_lowercase()));
    }

    pub fn register(
        &self,
        request: PendingPermissionRequest,
    ) -> oneshot::Receiver<PermissionDecision> {
        let (tx, rx) = oneshot::channel();
        let mut guard = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.insert(
            request.request_id.clone(),
            PendingWaiter {
                request,
                responder: tx,
            },
        );
        rx
    }

    pub fn remove_pending(&self, request_id: &str) -> Option<PendingPermissionRequest> {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(request_id)
            .map(|w| w.request)
    }

    pub fn respond(
        &self,
        request_id: &str,
        decision: PermissionDecision,
    ) -> HubResult<PendingPermissionRequest> {
        let waiter = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(request_id)
            .ok_or_else(|| HubError::InvalidInput {
                field: Some("request_id".into()),
                message: format!("permission request not found or already resolved: {request_id}"),
            })?;
        let req = waiter.request.clone();
        let _ = waiter.responder.send(decision);
        Ok(req)
    }
}

/// Outcome of policy evaluation before network navigation or action execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyVerdict {
    Allow,
    Ask {
        origin: String,
        origin_key: String,
        reason: String,
    },
    Deny {
        origin: String,
        reason: String,
    },
    HardBlock(HardBlockKind),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HardBlockKind {
    Scheme(String),
    HubMcpPort(u16),
    CloudMetadata(String),
    PrivateLan(String),
    LoopbackNotAllowed(String),
    EmbeddedCredentials,
    AuthRequired { origin: String, url: String },
    PaymentRequired { origin: String, url: String },
}

impl HardBlockKind {
    pub fn reason_code(&self) -> &'static str {
        match self {
            HardBlockKind::Scheme(_) => "scheme",
            HardBlockKind::HubMcpPort(_) => "hub_mcp_port",
            HardBlockKind::CloudMetadata(_) => "cloud_metadata",
            HardBlockKind::PrivateLan(_) => "private_lan",
            HardBlockKind::LoopbackNotAllowed(_) => "ssrf",
            HardBlockKind::EmbeddedCredentials => "credentials",
            HardBlockKind::AuthRequired { .. } => "auth",
            HardBlockKind::PaymentRequired { .. } => "payment",
        }
    }

    pub fn into_hub_error(self, url: &str) -> HubError {
        match self {
            HardBlockKind::AuthRequired { origin, url } => {
                HubError::BrowserAuthRequired { origin, url }
            }
            HardBlockKind::PaymentRequired { origin, url } => {
                HubError::BrowserPaymentRequired { origin, url }
            }
            HardBlockKind::Scheme(scheme) => HubError::BrowserUrlBlocked {
                url: url.to_string(),
                reason: format!("disallowed URL scheme '{scheme}'"),
            },
            HardBlockKind::HubMcpPort(port) => HubError::BrowserUrlBlocked {
                url: url.to_string(),
                reason: format!("Hierarchy Hub MCP port {port} is permanently blocked"),
            },
            HardBlockKind::CloudMetadata(host) => HubError::BrowserUrlBlocked {
                url: url.to_string(),
                reason: format!("cloud metadata endpoint '{host}' is permanently blocked"),
            },
            HardBlockKind::PrivateLan(host) => HubError::BrowserUrlBlocked {
                url: url.to_string(),
                reason: format!("private/non-public host '{host}' is blocked"),
            },
            HardBlockKind::LoopbackNotAllowed(host) => HubError::BrowserUrlBlocked {
                url: url.to_string(),
                reason: format!("loopback host '{host}' is blocked for research"),
            },
            HardBlockKind::EmbeddedCredentials => HubError::BrowserUrlBlocked {
                url: url.to_string(),
                reason: "URLs with embedded credentials are not allowed".into(),
            },
        }
    }
}

// ── IP & SSRF classification ─────────────────────────────────────────────────

pub fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

pub fn is_cloud_metadata_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4 == Ipv4Addr::new(169, 254, 169, 254),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return v4 == Ipv4Addr::new(169, 254, 169, 254);
            }
            // AWS IMDSv2 IPv6 endpoint fd00:ec2::254
            v6 == Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254)
        }
    }
}

pub fn is_non_public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        || a == 0
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19))
        || a >= 240
}

pub fn is_non_public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_non_public_ipv4(v4);
    }
    let seg0 = ip.segments()[0];
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (seg0 & 0xfe00) == 0xfc00
        || (seg0 & 0xffc0) == 0xfe80
        || (seg0 & 0xffc0) == 0xfec0
}

pub fn is_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_non_public_ipv4(v4),
        IpAddr::V6(v6) => is_non_public_ipv6(v6),
    }
}

pub fn is_loopback_host(host: &str) -> bool {
    let clean = strip_brackets(host)
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if clean == "localhost" || clean.ends_with(".localhost") {
        return true;
    }
    clean.parse::<IpAddr>().is_ok_and(is_loopback_ip)
}

fn strip_brackets(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host)
}

pub fn canonical_origin(url: &Url) -> String {
    let scheme = url.scheme();
    let host = url.host_str().unwrap_or("");
    match url.port() {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    }
}

/// Normalized host[:port] key used for actuation rule matching (e.g. `docs.rs`, `localhost:3000`).
pub fn origin_match_key(url: &Url) -> String {
    let host = strip_brackets(url.host_str().unwrap_or(""))
        .trim_end_matches('.')
        .to_ascii_lowercase();
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    }
}

fn match_host_pattern(pattern: &str, host: &str, host_with_port: &str) -> bool {
    let pat = pattern.trim().to_ascii_lowercase();
    if pat.is_empty() {
        return false;
    }
    // Strip optional scheme from pattern like `https://example.com`
    let pat = pat
        .strip_prefix("https://")
        .or_else(|| pat.strip_prefix("http://"))
        .unwrap_or(&pat)
        .trim_end_matches('/');

    let target = if pat.contains(':') {
        host_with_port
    } else {
        host
    };

    if pat == target {
        return true;
    }
    if let Some(suffix) = pat.strip_prefix("*.") {
        return target == suffix || target.ends_with(&format!(".{suffix}"));
    }
    compile_origin_glob(pat)
        .map(|matcher| matcher.is_match(target))
        .unwrap_or(false)
}

fn compile_origin_glob(pattern: &str) -> Result<GlobMatcher, String> {
    GlobBuilder::new(pattern)
        .case_insensitive(true)
        .literal_separator(false)
        .build()
        .map(|g| g.compile_matcher())
        .map_err(|err| format!("invalid origin glob '{pattern}': {err}"))
}

pub fn is_protected_auth_url(url: &Url) -> bool {
    let host = strip_brackets(url.host_str().unwrap_or(""))
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let host_port = origin_match_key(url);
    if PROTECTED_AUTH_HOSTS
        .iter()
        .any(|pat| match_host_pattern(pat, &host, &host_port))
    {
        return true;
    }
    let path = url.path().to_ascii_lowercase();
    PROTECTED_AUTH_PATHS
        .iter()
        .any(|(h, prefix)| host == *h && path.starts_with(prefix))
}

pub fn is_protected_payment_url(url: &Url) -> bool {
    let host = strip_brackets(url.host_str().unwrap_or(""))
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let host_port = origin_match_key(url);
    PROTECTED_PAYMENT_HOSTS
        .iter()
        .any(|pat| match_host_pattern(pat, &host, &host_port))
}

/// Detect CAPTCHA / anti-bot interstitials from page title, visible text, or DOM markers.
pub fn detect_captcha_signature(title: &str, body_excerpt: &str, dom_markers: &[String]) -> bool {
    for marker in dom_markers {
        let lower = marker.to_ascii_lowercase();
        if lower.contains("cf-turnstile")
            || lower.contains("cf-challenge")
            || lower.contains("recaptcha")
            || lower.contains("hcaptcha")
            || lower.contains("px-captcha")
            || lower.contains("altcha")
            || lower.contains("data-sitekey")
        {
            return true;
        }
    }
    let combined = format!(
        "{} {}",
        title.to_ascii_lowercase(),
        body_excerpt
            .chars()
            .take(2500)
            .collect::<String>()
            .to_ascii_lowercase()
    );
    [
        "just a moment",
        "attention required",
        "verify you are human",
        "are you a robot",
        "unusual traffic",
        "complete the security check",
        "checking your browser before accessing",
        "cloudflare turnstile",
        "hcaptcha",
        "g-recaptcha",
        "perimeterx",
    ]
    .iter()
    .any(|needle| combined.contains(needle))
}

/// Validate a URL strictly for public read-only research (B2/B3).
pub fn validate_public_http_url(raw: &str) -> Result<Url, HardBlockKind> {
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).map_err(|_| HardBlockKind::Scheme("invalid".into()))?;
    match parsed.scheme() {
        "http" | "https" => {}
        scheme => return Err(HardBlockKind::Scheme(scheme.to_string())),
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(HardBlockKind::EmbeddedCredentials);
    }
    let Some(raw_host) = parsed.host_str() else {
        return Err(HardBlockKind::Scheme("missing_host".into()));
    };
    let clean = strip_brackets(raw_host);
    if let Ok(ip) = clean.parse::<IpAddr>() {
        if is_cloud_metadata_ip(ip) {
            return Err(HardBlockKind::CloudMetadata(ip.to_string()));
        }
        if is_loopback_ip(ip) {
            return Err(HardBlockKind::LoopbackNotAllowed(ip.to_string()));
        }
        if is_non_public_ip(ip) {
            return Err(HardBlockKind::PrivateLan(ip.to_string()));
        }
    } else {
        let host = clean.trim_end_matches('.').to_ascii_lowercase();
        if host == "metadata" || host == "metadata.google.internal" {
            return Err(HardBlockKind::CloudMetadata(host));
        }
        if host == "localhost" || host.ends_with(".localhost") {
            return Err(HardBlockKind::LoopbackNotAllowed(host));
        }
        if host.is_empty()
            || host.ends_with(".local")
            || host.ends_with(".internal")
            || host.ends_with(".home.arpa")
            || host.ends_with(".localdomain")
            || !host.contains('.')
        {
            return Err(HardBlockKind::PrivateLan(host));
        }
    }
    Ok(parsed)
}

/// DNS-resolution SSRF guard for public URLs (rejects DNS rebinding to private/loopback/metadata IPs).
pub async fn ensure_public_resolved_host(url: &Url) -> HubResult<()> {
    let Some(host) = url.host_str().map(str::to_string) else {
        return Err(HubError::BrowserUrlBlocked {
            url: url.to_string(),
            reason: "URL must include a hostname".into(),
        });
    };
    let port = url.port_or_known_default().unwrap_or(443);
    let url_str = url.to_string();
    let resolved = tokio::task::spawn_blocking(move || {
        (host.as_str(), port)
            .to_socket_addrs()
            .ok()
            .map(|iter| iter.map(|addr| addr.ip()).collect::<Vec<_>>())
    })
    .await
    .ok()
    .flatten();

    if let Some(ips) = resolved {
        for ip in ips {
            if is_cloud_metadata_ip(ip) {
                return Err(HardBlockKind::CloudMetadata(ip.to_string()).into_hub_error(&url_str));
            }
            if is_non_public_ip(ip) {
                return Err(HubError::BrowserUrlBlocked {
                    url: url_str,
                    reason: format!("URL resolved to non-public address {ip}"),
                });
            }
        }
    }
    Ok(())
}

/// Validate a filename & URL for agent browser downloads (`download_url`).
pub fn check_download_allowed(
    filename: &str,
    url: &str,
) -> Result<bool /* requires_one_time_approval */, HubError> {
    let trimmed = filename.trim();
    if trimmed.is_empty() {
        return Err(HubError::BrowserDownloadBlocked {
            filename: filename.to_string(),
            reason: "empty download filename".into(),
        });
    }
    if let Some(ext) = std::path::Path::new(trimmed)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        && BLOCKED_DOWNLOAD_EXTENSIONS.contains(&ext.as_str())
    {
        return Err(HubError::BrowserDownloadBlocked {
            filename: trimmed.to_string(),
            reason: format!("extension '.{ext}' is hard-blocked in agent browser sessions"),
        });
    }
    let lower_url = url.trim().to_ascii_lowercase();
    if lower_url.starts_with("data:") || lower_url.starts_with("blob:") {
        // data: and blob: downloads always require one-time human approval.
        return Ok(true);
    }
    Ok(false)
}

/// Redact sensitive query parameter values from a URL before logging or returning to agents.
pub fn redact_url_query(raw: &str) -> String {
    let Ok(mut parsed) = Url::parse(raw) else {
        return raw.to_string();
    };
    if parsed.query().is_none() {
        return parsed.to_string();
    }
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(k, v)| {
            let lower = k.to_ascii_lowercase();
            let sensitive = [
                "token",
                "key",
                "secret",
                "auth",
                "code",
                "session",
                "password",
                "passwd",
                "jwt",
                "sig",
                "signature",
                "apikey",
                "api_key",
                "access_token",
            ]
            .iter()
            .any(|needle| lower.contains(needle));
            if sensitive {
                (k.into_owned(), "[REDACTED]".to_string())
            } else {
                (k.into_owned(), v.into_owned())
            }
        })
        .collect();
    {
        let mut qp = parsed.query_pairs_mut();
        qp.clear();
        for (k, v) in pairs {
            qp.append_pair(&k, &v);
        }
    }
    parsed.to_string()
}

// ── Scoped Actuation Rule DB CRUD & Evaluation ───────────────────────────────

pub fn list_rules(
    hub: &Hub,
    scope: Option<RuleScope>,
    scope_ref: Option<&str>,
) -> HubResult<Vec<BrowserActuationRule>> {
    hub.db().read(|conn| {
        let mut sql = String::from(
            "SELECT id, scope, scope_ref, action_kind, origin_glob, effect, created_by, created_at
             FROM browser_actuation_rules WHERE 1=1",
        );
        let mut params_vec: Vec<String> = Vec::new();
        if let Some(s) = scope {
            params_vec.push(s.as_str().to_string());
            sql.push_str(&format!(" AND scope = ?{}", params_vec.len()));
        }
        if let Some(sr) = scope_ref {
            params_vec.push(sr.to_string());
            sql.push_str(&format!(" AND scope_ref = ?{}", params_vec.len()));
        }
        sql.push_str(" ORDER BY scope, action_kind, origin_glob");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(params_vec.iter()), rule_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
}

pub fn upsert_rule(
    hub: &Hub,
    input: UpsertRuleInput,
    actor: &Actor,
) -> HubResult<BrowserActuationRule> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "upsert browser actuation rule".into(),
            actor: actor.kind.as_str().into(),
        });
    }
    let origin_glob = input.origin_glob.trim().to_ascii_lowercase();
    if origin_glob.is_empty() || origin_glob.len() > 256 {
        return Err(HubError::InvalidInput {
            field: Some("origin_glob".into()),
            message: "origin_glob must be 1-256 characters".into(),
        });
    }
    compile_origin_glob(&origin_glob).map_err(|msg| HubError::InvalidInput {
        field: Some("origin_glob".into()),
        message: msg,
    })?;
    let scope_ref = match input.scope {
        RuleScope::Global => "global".to_string(),
        _ => {
            let trimmed = input.scope_ref.trim();
            if trimmed.is_empty() {
                return Err(HubError::InvalidInput {
                    field: Some("scope_ref".into()),
                    message: "scope_ref is required for workspace/project rules".into(),
                });
            }
            trimmed.to_string()
        }
    };
    let now = hub.clock().now_ms();
    let created_by = actor.id_str().unwrap_or("local-owner").to_string();

    hub.db().write(|tx| {
        let existing_id: Option<String> = tx
            .query_row(
                "SELECT id FROM browser_actuation_rules
                 WHERE scope = ?1 AND scope_ref = ?2 AND action_kind = ?3 AND origin_glob = ?4",
                params![
                    input.scope.as_str(),
                    scope_ref,
                    input.action_kind.as_str(),
                    origin_glob
                ],
                |r| r.get(0),
            )
            .optional()?;

        let id = match existing_id {
            Some(raw) => {
                tx.execute(
                    "UPDATE browser_actuation_rules
                     SET effect = ?2, created_by = ?3, created_at = ?4
                     WHERE id = ?1",
                    params![raw, input.effect.as_str(), created_by, now],
                )?;
                raw.parse::<BrowserRuleId>()
                    .map_err(|err| HubError::internal(err.to_string()))?
            }
            None => {
                let id = BrowserRuleId::new();
                tx.execute(
                    "INSERT INTO browser_actuation_rules
                        (id, scope, scope_ref, action_kind, origin_glob, effect, created_by, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        id.to_string(),
                        input.scope.as_str(),
                        scope_ref,
                        input.action_kind.as_str(),
                        origin_glob,
                        input.effect.as_str(),
                        created_by,
                        now,
                    ],
                )?;
                id
            }
        };

        audit::append(
            tx,
            AuditEntry::new(now, actor.kind.audit_type(), "browser.rule_upserted", "browser_rule")
                .entity_id(id.to_string())
                .payload(json!({
                    "scope": input.scope.as_str(),
                    "scopeRef": scope_ref,
                    "actionKind": input.action_kind.as_str(),
                    "originGlob": origin_glob,
                    "effect": input.effect.as_str(),
                })),
        )?;

        Ok(BrowserActuationRule {
            id,
            scope: input.scope,
            scope_ref,
            action_kind: input.action_kind,
            origin_glob,
            effect: input.effect,
            created_by,
            created_at: now,
        })
    })
}

pub fn delete_rule(hub: &Hub, id: BrowserRuleId, actor: &Actor) -> HubResult<()> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "delete browser actuation rule".into(),
            actor: actor.kind.as_str().into(),
        });
    }
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        let deleted = tx.execute(
            "DELETE FROM browser_actuation_rules WHERE id = ?1",
            [id.to_string()],
        )?;
        if deleted == 0 {
            return Err(HubError::BrowserRuleNotFound { id: id.to_string() });
        }
        audit::append(
            tx,
            AuditEntry::new(
                now,
                actor.kind.audit_type(),
                "browser.rule_deleted",
                "browser_rule",
            )
            .entity_id(id.to_string()),
        )?;
        Ok(())
    })
}

fn rule_from_row(row: &Row<'_>) -> rusqlite::Result<BrowserActuationRule> {
    let parse_err = |col: usize, err: String| {
        rusqlite::Error::FromSqlConversionFailure(
            col,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
        )
    };
    Ok(BrowserActuationRule {
        id: row
            .get::<_, String>(0)?
            .parse()
            .map_err(|e: uuid::Error| parse_err(0, e.to_string()))?,
        scope: row
            .get::<_, String>(1)?
            .parse()
            .map_err(|e| parse_err(1, e))?,
        scope_ref: row.get(2)?,
        action_kind: row
            .get::<_, String>(3)?
            .parse()
            .map_err(|e| parse_err(3, e))?,
        origin_glob: row.get(4)?,
        effect: row
            .get::<_, String>(5)?
            .parse()
            .map_err(|e| parse_err(5, e))?,
        created_by: row.get(6)?,
        created_at: row.get(7)?,
    })
}

/// Context used to evaluate a URL against hard blocks, project dev ports,
/// persistent actuation rules (`Deny > Ask > Allow`), and session/task grants.
#[derive(Debug, Clone)]
pub struct PolicyEvalContext {
    pub workspace_id: Option<WorkspaceId>,
    pub project_id: Option<ProjectId>,
    pub session_id: Option<BrowserSessionId>,
    pub task_id: Option<TaskId>,
    pub action_kind: ActionKind,
    /// Optional explicit Hub MCP port override (falls back to `hub.port` setting).
    pub hub_mcp_port: Option<u16>,
}

fn current_hub_mcp_port(hub: &Hub) -> Option<u16> {
    match settings::get(hub, SettingsScope::Computer, None, PORT_SETTING_KEY) {
        Ok(Some(serde_json::Value::Number(num))) => num
            .as_u64()
            .and_then(|v| u16::try_from(v).ok())
            .filter(|p| *p > 0),
        _ => None,
    }
}

/// Core policy evaluation: Hard Blocks -> Deny -> Ask -> Allow.
pub fn evaluate_url(hub: &Hub, raw_url: &str, ctx: &PolicyEvalContext) -> PolicyVerdict {
    let trimmed = raw_url.trim();
    if trimmed == "about:blank" {
        return PolicyVerdict::Allow;
    }
    let Ok(parsed) = Url::parse(trimmed) else {
        return PolicyVerdict::HardBlock(HardBlockKind::Scheme("invalid".into()));
    };
    match parsed.scheme() {
        "http" | "https" => {}
        scheme => return PolicyVerdict::HardBlock(HardBlockKind::Scheme(scheme.to_string())),
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return PolicyVerdict::HardBlock(HardBlockKind::EmbeddedCredentials);
    }
    let Some(raw_host) = parsed.host_str() else {
        return PolicyVerdict::HardBlock(HardBlockKind::Scheme("missing_host".into()));
    };

    let clean_host = strip_brackets(raw_host)
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let origin = canonical_origin(&parsed);
    let origin_key = origin_match_key(&parsed);
    let port = parsed.port_or_known_default().unwrap_or(80);
    let mcp_port = ctx.hub_mcp_port.or_else(|| current_hub_mcp_port(hub));

    // 1. Non-negotiable hard blocks (never overridable)
    if clean_host == "metadata" || clean_host == "metadata.google.internal" {
        return PolicyVerdict::HardBlock(HardBlockKind::CloudMetadata(clean_host));
    }
    if let Ok(ip) = clean_host.parse::<IpAddr>()
        && is_cloud_metadata_ip(ip)
    {
        return PolicyVerdict::HardBlock(HardBlockKind::CloudMetadata(ip.to_string()));
    }
    if is_loopback_host(&clean_host) {
        if let Some(hub_port) = mcp_port
            && port == hub_port
        {
            return PolicyVerdict::HardBlock(HardBlockKind::HubMcpPort(hub_port));
        }
        if ctx.action_kind == ActionKind::ReadUrl {
            return PolicyVerdict::HardBlock(HardBlockKind::LoopbackNotAllowed(clean_host));
        }
    }

    // Protected Auth / Payment hosts are always hard-blocked for agents.
    if is_protected_auth_url(&parsed) {
        return PolicyVerdict::HardBlock(HardBlockKind::AuthRequired {
            origin,
            url: redact_url_query(trimmed),
        });
    }
    if is_protected_payment_url(&parsed) {
        return PolicyVerdict::HardBlock(HardBlockKind::PaymentRequired {
            origin,
            url: redact_url_query(trimmed),
        });
    }

    // Collect applicable persistent rules across global / workspace / project scopes.
    let rules = load_applicable_rules(hub, ctx).unwrap_or_default();
    let mut matched_deny = false;
    let mut matched_ask = false;
    let mut matched_allow = false;
    for rule in &rules {
        if match_host_pattern(&rule.origin_glob, &clean_host, &origin_key) {
            match rule.effect {
                RuleEffect::Deny => matched_deny = true,
                RuleEffect::Ask => matched_ask = true,
                RuleEffect::Allow => matched_allow = true,
            }
        }
    }

    // Private LAN / non-public non-loopback hosts:
    // ReadUrl hard-blocks them; ExecuteUrl hard-blocks unless explicitly Allow-listed by human rule.
    let is_private_non_loopback = if let Ok(ip) = clean_host.parse::<IpAddr>() {
        !is_loopback_ip(ip) && is_non_public_ip(ip)
    } else {
        !is_loopback_host(&clean_host)
            && (clean_host.ends_with(".local")
                || clean_host.ends_with(".internal")
                || clean_host.ends_with(".home.arpa")
                || clean_host.ends_with(".localdomain")
                || !clean_host.contains('.'))
    };

    if is_private_non_loopback {
        if ctx.action_kind == ActionKind::ReadUrl || !matched_allow || matched_deny {
            return PolicyVerdict::HardBlock(HardBlockKind::PrivateLan(clean_host));
        }
        return PolicyVerdict::Allow;
    }

    // 2. Strict precedence: Deny > Ask > Allow
    if matched_deny {
        return PolicyVerdict::Deny {
            origin,
            reason: "origin denied by browser actuation rule".into(),
        };
    }

    // Ephemeral session / task-once grants satisfy Ask (but NEVER override Deny or Hard Blocks).
    let ephemeral_allowed = ctx.session_id.is_some_and(|sid| {
        hub.browser()
            .permissions
            .has_session_allow(&sid.to_string(), ctx.action_kind, &origin_key)
    }) || ctx.task_id.is_some_and(|tid| {
        hub.browser().permissions.has_task_once_allow(
            &tid.to_string(),
            ctx.action_kind,
            &origin_key,
        )
    });

    if matched_ask && !ephemeral_allowed {
        return PolicyVerdict::Ask {
            origin,
            origin_key,
            reason: "origin requires human approval by actuation rule".into(),
        };
    }

    // ReadUrl: public URLs are allowed unless denied or explicitly marked Ask.
    if ctx.action_kind == ActionKind::ReadUrl {
        return PolicyVerdict::Allow;
    }

    // Loopback for ExecuteUrl: allowed automatically only if port is in project's dev_ports_json.
    if is_loopback_host(&clean_host) {
        if let Some(pid) = ctx.project_id
            && let Ok(dev_ports) = crate::project::get_dev_ports(hub, pid)
            && dev_ports.contains(&port)
        {
            return PolicyVerdict::Allow;
        }
        if matched_allow || ephemeral_allowed {
            return PolicyVerdict::Allow;
        }
        return PolicyVerdict::Ask {
            origin,
            origin_key,
            reason: format!(
                "loopback port {port} is not in the project's registered dev_ports list"
            ),
        };
    }

    // Public URL for ExecuteUrl / DownloadUrl: must be explicitly allowed or ask human.
    if matched_allow || ephemeral_allowed {
        PolicyVerdict::Allow
    } else {
        PolicyVerdict::Ask {
            origin,
            origin_key,
            reason: format!(
                "origin requires human approval before {}",
                ctx.action_kind.as_str()
            ),
        }
    }
}

fn load_applicable_rules(
    hub: &Hub,
    ctx: &PolicyEvalContext,
) -> HubResult<Vec<BrowserActuationRule>> {
    let ws = ctx.workspace_id.map(|id| id.to_string());
    let proj = ctx.project_id.map(|id| id.to_string());
    hub.db().read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, scope, scope_ref, action_kind, origin_glob, effect, created_by, created_at
             FROM browser_actuation_rules
             WHERE action_kind = ?1 AND (
                (scope = 'global')
                OR (scope = 'workspace' AND scope_ref = ?2)
                OR (scope = 'project' AND scope_ref = ?3)
             )",
        )?;
        let rows = stmt
            .query_map(
                params![
                    ctx.action_kind.as_str(),
                    ws.unwrap_or_default(),
                    proj.unwrap_or_default()
                ],
                rule_from_row,
            )?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
}

/// Request interactive human approval for a pending browser action (`Ask` verdict),
/// publishing `browser.permission_required` on `hub://event` and waiting up to
/// `timeout_secs` (default 120s).
#[allow(clippy::too_many_arguments)]
pub async fn await_human_permission(
    hub: &Hub,
    session_id: BrowserSessionId,
    workspace_id: WorkspaceId,
    project_id: Option<ProjectId>,
    task_id: Option<TaskId>,
    agent_id: Option<String>,
    action_kind: ActionKind,
    origin: String,
    origin_key: String,
    url: String,
    reason: String,
    timeout: Duration,
) -> HubResult<PermissionDecision> {
    let request_id = uuid::Uuid::now_v7().to_string();
    let now = hub.clock().now_ms();
    let redacted_url = redact_url_query(&url);
    let pending = PendingPermissionRequest {
        request_id: request_id.clone(),
        session_id: session_id.to_string(),
        workspace_id: workspace_id.to_string(),
        project_id: project_id.map(|p| p.to_string()),
        agent_id: agent_id.clone(),
        task_id: task_id.map(|t| t.to_string()),
        action: action_kind.as_str().to_string(),
        origin: origin.clone(),
        url: redacted_url.clone(),
        reason: Some(reason.clone()),
        created_at: now,
    };

    let rx = hub.browser().permissions.register(pending.clone());

    let mut ev = HubEvent::new(
        now,
        "browser.permission_required",
        EntityRef::new("browser_session", session_id.to_string()),
        json!({
            "requestId": request_id,
            "sessionId": session_id.to_string(),
            "agentId": agent_id,
            "taskId": task_id.map(|t| t.to_string()),
            "action": action_kind.as_str(),
            "origin": origin,
            "url": redacted_url,
            "reason": reason,
        }),
    )
    .workspace(workspace_id.to_string());
    if let Some(pid) = project_id {
        ev = ev.project(pid.to_string());
    }
    hub.events().publish(ev);

    let decision = match tokio::time::timeout(timeout, rx).await {
        Ok(Ok(dec)) => dec,
        Ok(Err(_)) | Err(_) => {
            hub.browser().permissions.remove_pending(&request_id);
            PermissionDecision {
                decision: PermissionDecisionKind::Deny,
                note: Some("permission prompt timed out".into()),
            }
        }
    };

    // Persist or cache approved scope.
    match decision.decision {
        PermissionDecisionKind::AllowOnce => {
            if let Some(tid) = task_id {
                hub.browser().permissions.grant_task_once_allow(
                    &tid.to_string(),
                    action_kind,
                    &origin_key,
                );
            }
        }
        PermissionDecisionKind::AllowSession => {
            hub.browser().permissions.grant_session_allow(
                &session_id.to_string(),
                action_kind,
                &origin_key,
            );
        }
        PermissionDecisionKind::AllowAlways => {
            let (scope, scope_ref) = if let Some(pid) = project_id {
                (RuleScope::Project, pid.to_string())
            } else {
                (RuleScope::Workspace, workspace_id.to_string())
            };
            let _ = upsert_rule(
                hub,
                UpsertRuleInput {
                    scope,
                    scope_ref,
                    action_kind,
                    origin_glob: origin_key.clone(),
                    effect: RuleEffect::Allow,
                },
                &Actor::human(),
            );
        }
        PermissionDecisionKind::Deny => {}
    }

    let resolved_at = hub.clock().now_ms();
    let _ = hub.db().write(|tx| {
        audit::append(
            tx,
            AuditEntry::new(
                resolved_at,
                audit::ActorType::Human,
                "browser.permission_resolved",
                "browser_session",
            )
            .entity_id(session_id.to_string())
            .workspace(workspace_id)
            .payload(json!({
                "requestId": request_id,
                "action": action_kind.as_str(),
                "origin": origin,
                "decision": decision.decision,
                "note": decision.note,
            })),
        )?;
        Ok(())
    });

    hub.events().publish(
        HubEvent::new(
            resolved_at,
            "browser.permission_resolved",
            EntityRef::new("browser_session", session_id.to_string()),
            json!({
                "requestId": request_id,
                "sessionId": session_id.to_string(),
                "origin": origin,
                "decision": decision.decision,
                "note": decision.note,
            }),
        )
        .workspace(workspace_id.to_string()),
    );

    if decision.decision == PermissionDecisionKind::Deny {
        return Err(HubError::BrowserOriginDenied {
            origin,
            reason: decision
                .note
                .unwrap_or_else(|| "denied by human operator".into()),
        });
    }

    Ok(decision)
}
