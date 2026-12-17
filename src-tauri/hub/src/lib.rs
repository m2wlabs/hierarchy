//! Hierarchy Hub.
//!
//! Pure-Rust governance engine: state machine, database, git worktrees, MCP.
//! This crate must not depend on `tauri`; the desktop shell wraps it.

pub mod audit;
pub mod clock;
pub mod db;
pub mod error;
pub mod graph;
pub mod ids;
pub mod logging;
pub mod security;

pub use clock::{Clock, FakeClock, SystemClock};
pub use error::{HubError, HubResult};
