//! Workspace selector commands.

use hierarchy_hub::Hub;
use hierarchy_hub::error::HubError;
use hierarchy_hub::ids::WorkspaceId;
use hierarchy_hub::workspace::{self, CreateWorkspace};
use std::sync::Arc;
use tauri::State;

use super::WorkspaceDto;

#[tauri::command]
pub async fn workspace_create(
    state: State<'_, Arc<Hub>>,
    name: String,
    description: Option<String>,
    root_path: Option<String>,
) -> Result<WorkspaceDto, HubError> {
    let workspace = workspace::create(
        &state,
        CreateWorkspace {
            name,
            description,
            root_path,
        },
    )?;
    Ok(workspace.into())
}

#[tauri::command]
pub async fn workspace_list(
    state: State<'_, Arc<Hub>>,
    include_archived: Option<bool>,
) -> Result<Vec<WorkspaceDto>, HubError> {
    let workspaces = workspace::list(&state, include_archived.unwrap_or(false))?;
    Ok(workspaces.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub async fn workspace_get(
    state: State<'_, Arc<Hub>>,
    id: String,
) -> Result<WorkspaceDto, HubError> {
    let workspace = workspace::get(&state, parse_id(&id)?)?;
    Ok(workspace.into())
}

#[tauri::command]
pub async fn workspace_rename(
    state: State<'_, Arc<Hub>>,
    id: String,
    name: String,
) -> Result<WorkspaceDto, HubError> {
    let workspace = workspace::rename(&state, parse_id(&id)?, &name)?;
    Ok(workspace.into())
}

#[tauri::command]
pub async fn workspace_archive(
    state: State<'_, Arc<Hub>>,
    id: String,
) -> Result<WorkspaceDto, HubError> {
    let workspace = workspace::archive(&state, parse_id(&id)?)?;
    Ok(workspace.into())
}

#[tauri::command]
pub async fn workspace_open(
    state: State<'_, Arc<Hub>>,
    id: String,
) -> Result<WorkspaceDto, HubError> {
    let workspace = workspace::open(&state, parse_id(&id)?)?;
    Ok(workspace.into())
}

#[tauri::command]
pub async fn workspace_recent(
    state: State<'_, Arc<Hub>>,
    limit: Option<u32>,
) -> Result<Vec<WorkspaceDto>, HubError> {
    let workspaces = workspace::recent(&state, limit)?;
    Ok(workspaces.into_iter().map(Into::into).collect())
}

fn parse_id(raw: &str) -> Result<WorkspaceId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("id".into()),
        message: format!("not a valid workspace id: {raw}"),
    })
}
