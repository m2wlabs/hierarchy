//! Hierarchy Hub.
//!
//! Pure-Rust governance engine: state machine, database, git worktrees, MCP.
//! This crate must not depend on `tauri`; the desktop shell wraps it.

pub mod actor;
pub mod agents;
pub mod audit;
pub mod browser;
pub mod chat;
pub mod clock;
pub mod cost;
pub mod db;
pub mod error;
pub mod escalation;
pub mod events;
pub mod evidence;
pub mod git;
pub mod graph;
pub mod hooks;
pub mod ids;
pub mod lease;
pub mod locks;
pub mod logging;
pub mod mcp;
pub mod memory;
pub mod plan;
pub mod project;
pub mod providers;
pub mod review;
pub mod security;
pub mod settings;
pub mod state;
pub mod task;
pub mod terminal;
pub mod tier;
pub mod workspace;

pub use clock::{Clock, FakeClock, SystemClock};
pub use error::{HubError, HubResult};

use std::path::{Path, PathBuf};
use std::sync::Arc;

use db::Db;
use events::EventBus;
use security::SecretStore;

/// The Hub: owns the database, time source, secret store and event bus.
/// Services are free functions over `&Hub` (see `workspace`, `settings`).
pub struct Hub {
    db: Db,
    clock: Arc<dyn Clock>,
    secrets: Box<dyn SecretStore>,
    events: EventBus,
    data_dir: PathBuf,
    providers: providers::ProviderRuntime,
    browser: browser::BrowserRuntime,
}

/// Run synchronous Hub work on Tokio's blocking pool so DB waits and slow git
/// calls never pin an async worker thread. A panic or cancellation inside the
/// closure is mapped to `HubError::internal`.
pub async fn blocking<T, F>(hub: Arc<Hub>, f: F) -> HubResult<T>
where
    T: Send + 'static,
    F: FnOnce(&Hub) -> HubResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(move || f(&hub))
        .await
        .map_err(|err| HubError::internal(format!("blocking Hub task failed: {err}")))?
}

impl Hub {
    pub fn new(
        db: Db,
        clock: Arc<dyn Clock>,
        secrets: Box<dyn SecretStore>,
        data_dir: PathBuf,
    ) -> Self {
        Self {
            db,
            clock,
            secrets,
            events: EventBus::default(),
            data_dir,
            providers: providers::ProviderRuntime::default(),
            browser: browser::BrowserRuntime::default(),
        }
    }

    pub fn db(&self) -> &Db {
        &self.db
    }

    pub fn clock(&self) -> &dyn Clock {
        self.clock.as_ref()
    }

    pub fn secrets(&self) -> &dyn SecretStore {
        self.secrets.as_ref()
    }

    pub fn events(&self) -> &EventBus {
        &self.events
    }

    /// Process-wide provider runtime: pending OAuth sessions, circuit breakers
    /// and single-flight refresh locks.
    pub fn providers(&self) -> &providers::ProviderRuntime {
        &self.providers
    }

    /// Process-wide browser runtime: actuation permission broker, research cache,
    /// desktop research bridge, and managed CDP session pool.
    pub fn browser(&self) -> &browser::BrowserRuntime {
        &self.browser
    }

    /// Directory for Hierarchy-owned state (database, logs, worktrees).
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }
}

#[cfg(test)]
mod perf_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn blocking_maps_join_errors_to_internal() {
        let db = Db::open_in_memory(&crate::security::Secret::new([7u8; 32])).unwrap();
        let hub = Arc::new(Hub::new(
            db,
            Arc::new(FakeClock::new(0)),
            Box::new(crate::security::MemoryStore::new()),
            std::env::temp_dir(),
        ));
        let err = blocking(hub, |_| -> HubResult<()> { panic!("boom") })
            .await
            .unwrap_err();
        assert_eq!(err.code(), "internal");
    }
}
