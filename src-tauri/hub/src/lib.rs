//! Hierarchy Hub.
//!
//! Pure-Rust governance engine: state machine, database, git worktrees, MCP.
//! This crate must not depend on `tauri`; the desktop shell wraps it.

pub mod actor;
pub mod agents;
pub mod audit;
pub mod clock;
pub mod cost;
pub mod db;
pub mod error;
pub mod escalation;
pub mod events;
pub mod evidence;
pub mod git;
pub mod graph;
pub mod ids;
pub mod lease;
pub mod locks;
pub mod logging;
pub mod mcp;
pub mod plan;
pub mod project;
pub mod review;
pub mod security;
pub mod settings;
pub mod state;
pub mod task;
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

    /// Directory for Hierarchy-owned state (database, logs, worktrees).
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }
}
