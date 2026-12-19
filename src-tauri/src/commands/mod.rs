//! Typed Tauri commands: thin wrappers over Hub services.
//!
//! Every command returns `Result<T, HubError>`; the error serializes as
//! `{ code, message, retryable }` so the UI can match on `code`.

pub mod agents;
pub mod audit;
pub mod browser;
pub mod canvas;
pub mod chat;
pub mod cost;
pub mod mcp;
pub mod phase3;
pub mod plan;
pub mod project;
pub mod providers;
pub mod settings;
pub mod system;
pub mod task;
pub mod workspace;

use hierarchy_hub::Hub;
use hierarchy_hub::error::HubResult;
use hierarchy_hub::workspace::Workspace;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::State;
use ts_rs::TS;

/// Run synchronous Hub work on Tokio's blocking pool so DB waits and slow git
/// calls never pin an async worker thread.
pub(crate) async fn hub_blocking<T, F>(state: &State<'_, Arc<Hub>>, f: F) -> HubResult<T>
where
    T: Send + 'static,
    F: FnOnce(&Hub) -> HubResult<T> + Send + 'static,
{
    hierarchy_hub::blocking(state.inner().clone(), f).await
}

/// UI-facing workspace. Mirrors `hierarchy_hub::workspace::Workspace`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct WorkspaceDto {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub root_path: Option<String>,
    pub status: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_opened_at: Option<i64>,
}

impl From<Workspace> for WorkspaceDto {
    fn from(workspace: Workspace) -> Self {
        Self {
            id: workspace.id.to_string(),
            name: workspace.name,
            description: workspace.description,
            root_path: workspace.root_path,
            status: workspace.status.as_str().to_string(),
            created_at: workspace.created_at,
            updated_at: workspace.updated_at,
            last_opened_at: workspace.last_opened_at,
        }
    }
}
