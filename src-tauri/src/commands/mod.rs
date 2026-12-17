//! Typed Tauri commands: thin wrappers over Hub services.
//!
//! Every command returns `Result<T, HubError>`; the error serializes as
//! `{ code, message, retryable }` so the UI can match on `code`.

pub mod agents;
pub mod audit;
pub mod cost;
pub mod mcp;
pub mod plan;
pub mod project;
pub mod settings;
pub mod system;
pub mod task;
pub mod workspace;

use hierarchy_hub::workspace::Workspace;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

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
