//! Loopback MCP server lifecycle commands.

use std::sync::Arc;

use hierarchy_hub::Hub;
use hierarchy_hub::error::HubError;
use hierarchy_hub::mcp::{McpManager, McpStatus};
use serde::{Deserialize, Serialize};
use tauri::State;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct McpStatusDto {
    pub running: bool,
    pub port: Option<u16>,
    pub url: Option<String>,
    pub error: Option<String>,
}

impl From<McpStatus> for McpStatusDto {
    fn from(status: McpStatus) -> Self {
        Self {
            running: status.running,
            port: status.port,
            url: status.url,
            error: status.error,
        }
    }
}

#[tauri::command]
pub async fn mcp_status(
    state: State<'_, Arc<Hub>>,
    manager: State<'_, Arc<McpManager>>,
) -> Result<McpStatusDto, HubError> {
    Ok(manager.status(state.inner()).await.into())
}

#[tauri::command]
pub async fn mcp_start(
    state: State<'_, Arc<Hub>>,
    manager: State<'_, Arc<McpManager>>,
) -> Result<McpStatusDto, HubError> {
    let status = manager.start(state.inner().clone()).await?;
    Ok(status.into())
}

#[tauri::command]
pub async fn mcp_stop(
    state: State<'_, Arc<Hub>>,
    manager: State<'_, Arc<McpManager>>,
) -> Result<McpStatusDto, HubError> {
    let status = manager.stop(state.inner()).await?;
    Ok(status.into())
}
