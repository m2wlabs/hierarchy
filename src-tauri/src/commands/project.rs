//! Project commands.

use hierarchy_hub::Hub;
use hierarchy_hub::actor::Actor;
use hierarchy_hub::cost;
use hierarchy_hub::error::HubError;
use hierarchy_hub::ids::{ProjectId, WorkspaceId};
use hierarchy_hub::project::{self, NewProject, Project};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::State;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ProjectDto {
    pub id: String,
    pub workspace_id: String,
    pub name: String,
    pub slug: String,
    pub repo_path: Option<String>,
    pub base_branch: Option<String>,
    pub status: String,
    pub current_plan_version_id: Option<String>,
    pub integration_branch: Option<String>,
    pub paused_reason: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<Project> for ProjectDto {
    fn from(project: Project) -> Self {
        Self {
            id: project.id.to_string(),
            workspace_id: project.workspace_id.to_string(),
            name: project.name,
            slug: project.slug,
            repo_path: project.repo_path,
            base_branch: project.base_branch,
            status: project.status.as_str().to_string(),
            current_plan_version_id: project.current_plan_version_id.map(|id| id.to_string()),
            integration_branch: project.integration_branch,
            paused_reason: project.paused_reason,
            created_at: project.created_at,
            updated_at: project.updated_at,
        }
    }
}

#[tauri::command]
pub async fn project_create(
    state: State<'_, Arc<Hub>>,
    workspace_id: String,
    name: String,
    repo_path: String,
    base_branch: Option<String>,
) -> Result<ProjectDto, HubError> {
    let workspace_id: WorkspaceId = workspace_id.parse().map_err(|_| HubError::InvalidInput {
        field: Some("workspaceId".into()),
        message: "not a valid workspace id".into(),
    })?;
    super::hub_blocking(&state, move |hub| {
        let project = project::create(
            hub,
            NewProject {
                workspace_id,
                name,
                repo_path,
                base_branch,
            },
        )?;
        Ok(project.into())
    })
    .await
}

#[tauri::command]
pub async fn project_list(
    state: State<'_, Arc<Hub>>,
    workspace_id: String,
) -> Result<Vec<ProjectDto>, HubError> {
    let workspace_id: WorkspaceId = workspace_id.parse().map_err(|_| HubError::InvalidInput {
        field: Some("workspaceId".into()),
        message: "not a valid workspace id".into(),
    })?;
    super::hub_blocking(&state, move |hub| {
        Ok(project::list(hub, workspace_id)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn project_get(state: State<'_, Arc<Hub>>, id: String) -> Result<ProjectDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        Ok(project::get(hub, parse_project_id(&id)?)?.into())
    })
    .await
}

/// Human-only: un-pause a project and resume tasks blocked by the pause.
#[tauri::command]
pub async fn project_resume(
    state: State<'_, Arc<Hub>>,
    project_id: String,
) -> Result<(), HubError> {
    super::hub_blocking(&state, move |hub| {
        cost::project_resume(hub, parse_project_id(&project_id)?, &Actor::human())
    })
    .await
}

pub(crate) fn parse_project_id(raw: &str) -> Result<ProjectId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("projectId".into()),
        message: "not a valid project id".into(),
    })
}
