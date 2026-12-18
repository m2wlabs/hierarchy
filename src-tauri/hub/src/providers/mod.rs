//! Multi-provider AI system: catalog, credentials, transport, routing and cost
//! governance. See `.docs/blueprint-ai-providers.md`.

pub mod auth;
pub mod catalog;
pub mod dpop;
pub mod models;
pub mod repo;
pub mod router;
pub mod service;
pub mod transport;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex as AsyncMutex;

use crate::ids::WorkspaceId;

/// Five logical roles plus the two auxiliary Hub helper roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TierRole {
    Leader,
    Reviewer,
    Specialist,
    Worker,
    BrowserSubagent,
    MemoryExtractor,
}

impl TierRole {
    pub fn as_str(self) -> &'static str {
        match self {
            TierRole::Leader => "leader",
            TierRole::Reviewer => "reviewer",
            TierRole::Specialist => "specialist",
            TierRole::Worker => "worker",
            TierRole::BrowserSubagent => "browser_subagent",
            TierRole::MemoryExtractor => "memory_extractor",
        }
    }
}

impl fmt::Display for TierRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for TierRole {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "leader" => Ok(TierRole::Leader),
            "reviewer" => Ok(TierRole::Reviewer),
            "specialist" => Ok(TierRole::Specialist),
            "worker" => Ok(TierRole::Worker),
            "browser_subagent" => Ok(TierRole::BrowserSubagent),
            "memory_extractor" => Ok(TierRole::MemoryExtractor),
            other => Err(format!("unknown tier role '{other}'")),
        }
    }
}

/// Route scope: workspace default or optional project override.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteScope {
    Workspace,
    Project,
}

impl RouteScope {
    pub fn as_str(self) -> &'static str {
        match self {
            RouteScope::Workspace => "workspace",
            RouteScope::Project => "project",
        }
    }
}

impl FromStr for RouteScope {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "workspace" => Ok(RouteScope::Workspace),
            "project" => Ok(RouteScope::Project),
            other => Err(format!("unknown route scope '{other}'")),
        }
    }
}

/// Resolved provider connection settings used by transport, model discovery
/// and connection tests.
#[derive(Debug, Clone)]
pub struct ResolvedProvider {
    pub id: String,
    pub display_name: String,
    pub kind: String,
    pub protocol: catalog::ProviderProtocol,
    pub base_url: String,
    pub headers: BTreeMap<String, String>,
    pub enabled: bool,
    pub local_only_safe: bool,
    /// True when the provider needs an API key or OAuth token.
    pub requires_key: bool,
    pub auth_kinds: Vec<String>,
    pub preset_id: Option<String>,
    pub is_builtin: bool,
}

#[derive(Debug, Clone)]
pub struct ConnectionContext {
    pub workspace_id: WorkspaceId,
    pub provider_id: String,
    pub provider_name: String,
    pub protocol: catalog::ProviderProtocol,
    pub base_url: String,
    pub headers: BTreeMap<String, String>,
    pub requires_key: bool,
}

#[derive(Debug, Clone, Default)]
struct CircuitState {
    failures: u32,
    open_until: Option<i64>,
}

/// Process-wide provider runtime state owned by the Hub: pending OAuth
/// sessions, per-provider circuit breakers and single-flight refresh locks.
#[derive(Default)]
pub struct ProviderRuntime {
    oauth_sessions: Mutex<HashMap<String, auth::OAuthSession>>,
    circuit: Mutex<HashMap<String, CircuitState>>,
    refresh_locks: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
}

impl ProviderRuntime {
    pub fn insert_oauth_session(&self, session: auth::OAuthSession) {
        self.oauth_sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(session.session_id.clone(), session);
    }

    pub fn take_oauth_session(&self, session_id: &str) -> Option<auth::OAuthSession> {
        self.oauth_sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(session_id)
    }

    pub fn peek_oauth_session_count(&self) -> usize {
        self.oauth_sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .len()
    }

    pub fn cancel_oauth_session(&self, session_id: &str) -> bool {
        let removed = self
            .oauth_sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(session_id);
        match removed {
            Some(session) => {
                if let Some(abort) = session.abort {
                    abort.abort();
                }
                true
            }
            None => false,
        }
    }

    /// Single-flight lock for token refreshes of one provider credential.
    pub fn refresh_lock(&self, provider_id: &str) -> Arc<AsyncMutex<()>> {
        let mut locks = self.refresh_locks.lock().unwrap_or_else(|p| p.into_inner());
        locks
            .entry(provider_id.to_string())
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
    }

    /// True while the provider's circuit breaker is open. When the cooldown
    /// has elapsed, the next call is allowed as a half-open probe: a single
    /// failure re-opens the circuit for another 60 s.
    pub fn is_circuit_open(&self, provider_id: &str, now_ms: i64) -> bool {
        let mut circuit = self.circuit.lock().unwrap_or_else(|p| p.into_inner());
        let Some(state) = circuit.get_mut(provider_id) else {
            return false;
        };
        match state.open_until {
            Some(until) if now_ms < until => true,
            Some(_) => {
                state.open_until = None;
                state.failures = state.failures.saturating_sub(1).max(2);
                false
            }
            None => false,
        }
    }

    pub fn record_failure(&self, provider_id: &str, now_ms: i64) {
        let mut circuit = self.circuit.lock().unwrap_or_else(|p| p.into_inner());
        let state = circuit.entry(provider_id.to_string()).or_default();
        state.failures = state.failures.saturating_add(1);
        if state.failures >= 3 {
            state.open_until = Some(now_ms + 60_000);
        }
    }

    pub fn record_success(&self, provider_id: &str) {
        let mut circuit = self.circuit.lock().unwrap_or_else(|p| p.into_inner());
        circuit.remove(provider_id);
    }
}
