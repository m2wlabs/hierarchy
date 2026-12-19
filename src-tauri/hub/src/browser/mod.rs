//! Hierarchy Hub In-App Browser & Agentic Browser-Use Engine (Phase 4 Track D).
//!
//! One unified Hub service layer invoked identically by both MCP tools
//! (`src-tauri/hub/src/mcp/tools.rs`) and Tauri UI commands (`src-tauri/src/commands/browser.rs`).
//!
//! * **Engine 1 (`research.rs`):** Zero-key multi-engine search, `dom_smoothie` reader,
//!   stock image search, backed by Tauri's isolated `ai-research` webview when available
//!   and pure-Rust HTTP fallback otherwise.
//! * **Engine 2 (`cdp.rs`, `snapshot.rs`, `actions.rs`, `screencast.rs`):** Managed isolated
//!   Chromium/Edge CDP driver with AX tree `@eN` perception, Rust-side Set-of-Mark + sensitive
//!   pixel redaction, trusted input dispatch, live screencast + human takeover, and keyframe replay.
//! * **Governance (`policy.rs`, `sandbox.rs`, `diagnostics.rs`, `host_facts.rs`):**
//!   `Deny > Ask > Allow` origin policy, hard blocks (Hub MCP port, metadata, Auth/IdP,
//!   Payment, CAPTCHA, executable downloads), redacted console/network diagnostics, and
//!   append-only tamper-evident `browser_host_facts` wired into Phase 3 Evidence Vault & Hooks.

pub mod actions;
pub mod cdp;
pub mod diagnostics;
pub mod host_facts;
pub mod manager;
pub mod policy;
pub mod research;
pub mod sandbox;
pub mod screencast;
pub mod snapshot;

#[cfg(test)]
mod tests;

use std::sync::{Arc, RwLock};

use self::manager::BrowserSessionManager;
use self::policy::PermissionBroker;
use self::research::{ResearchBridge, ResearchCache};

/// Process-wide browser runtime owned by [`crate::Hub`].
#[derive(Default)]
pub struct BrowserRuntime {
    pub permissions: PermissionBroker,
    pub research_cache: ResearchCache,
    pub sessions: BrowserSessionManager,
    research_bridge: RwLock<Option<Arc<dyn ResearchBridge>>>,
}

impl BrowserRuntime {
    /// Register the Tauri desktop `ai-research` hidden child webview bridge at startup.
    pub fn set_research_bridge(&self, bridge: Arc<dyn ResearchBridge>) {
        if let Ok(mut guard) = self.research_bridge.write() {
            *guard = Some(bridge);
        }
    }

    pub fn research_bridge(&self) -> Option<Arc<dyn ResearchBridge>> {
        self.research_bridge
            .read()
            .ok()
            .and_then(|guard| guard.clone())
    }
}
