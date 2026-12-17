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
    super::hub_blocking(&state, move |hub| {
        let workspace = workspace::create(
            hub,
            CreateWorkspace {
                name,
                description,
                root_path,
            },
        )?;
        Ok(workspace.into())
    })
    .await
}

#[tauri::command]
pub async fn workspace_list(
    state: State<'_, Arc<Hub>>,
    include_archived: Option<bool>,
) -> Result<Vec<WorkspaceDto>, HubError> {
    super::hub_blocking(&state, move |hub| {
        Ok(workspace::list(hub, include_archived.unwrap_or(false))?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn workspace_get(
    state: State<'_, Arc<Hub>>,
    id: String,
) -> Result<WorkspaceDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        Ok(workspace::get(hub, parse_id(&id)?)?.into())
    })
    .await
}

#[tauri::command]
pub async fn workspace_rename(
    state: State<'_, Arc<Hub>>,
    id: String,
    name: String,
) -> Result<WorkspaceDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        Ok(workspace::rename(hub, parse_id(&id)?, &name)?.into())
    })
    .await
}

#[tauri::command]
pub async fn workspace_archive(
    state: State<'_, Arc<Hub>>,
    id: String,
) -> Result<WorkspaceDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        Ok(workspace::archive(hub, parse_id(&id)?)?.into())
    })
    .await
}

#[tauri::command]
pub async fn workspace_open(
    state: State<'_, Arc<Hub>>,
    id: String,
) -> Result<WorkspaceDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        Ok(workspace::open(hub, parse_id(&id)?)?.into())
    })
    .await
}

#[tauri::command]
pub async fn workspace_recent(
    state: State<'_, Arc<Hub>>,
    limit: Option<u32>,
) -> Result<Vec<WorkspaceDto>, HubError> {
    super::hub_blocking(&state, move |hub| {
        Ok(workspace::recent(hub, limit)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

fn parse_id(raw: &str) -> Result<WorkspaceId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("id".into()),
        message: format!("not a valid workspace id: {raw}"),
    })
}
