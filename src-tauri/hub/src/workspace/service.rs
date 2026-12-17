//! Workspace operations: validation, audit and events around the repository.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::{Workspace, WorkspaceStatus, repo};
use crate::Hub;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::WorkspaceId;
use crate::settings::{self, Scope};

pub const MAX_NAME_LEN: usize = 80;
pub const MAX_DESCRIPTION_LEN: usize = 500;
const DEFAULT_RECENT_LIMIT: u32 = 10;
const MAX_RECENT_LIMIT: u32 = 50;

/// Input for [`create`].
#[derive(Debug, Clone, Default)]
pub struct CreateWorkspace {
    pub name: String,
    pub description: Option<String>,
    pub root_path: Option<String>,
}

pub fn create(hub: &Hub, input: CreateWorkspace) -> HubResult<Workspace> {
    let name = validate_name(&input.name)?;
    let description = normalize_description(input.description)?;
    let root_path = input
        .root_path
        .as_deref()
        .map(|path| validate_root_path(hub, path))
        .transpose()?;
    let now = hub.clock().now_ms();

    let workspace = hub.db().write(|tx| {
        if repo::find_by_name(tx, &name)?.is_some() {
            return Err(HubError::WorkspaceNameTaken { name: name.clone() });
        }
        let workspace = Workspace {
            id: WorkspaceId::new(),
            name,
            description,
            root_path,
            status: WorkspaceStatus::Active,
            created_at: now,
            updated_at: now,
            last_opened_at: None,
        };
        repo::insert(tx, &workspace)?;
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "workspace.created", "workspace")
                .entity_id(workspace.id.to_string())
                .workspace(workspace.id)
                .payload(json!({ "name": workspace.name })),
        )?;
        Ok(workspace)
    })?;

    hub.events().publish(
        HubEvent::new(
            now,
            "workspace.created",
            EntityRef::new("workspace", workspace.id.to_string()),
            json!({ "name": workspace.name }),
        )
        .workspace(workspace.id.to_string()),
    );
    Ok(workspace)
}

pub fn get(hub: &Hub, id: WorkspaceId) -> HubResult<Workspace> {
    hub.db()
        .read(|conn| repo::get(conn, id))?
        .ok_or_else(|| HubError::WorkspaceNotFound { id: id.to_string() })
}

pub fn list(hub: &Hub, include_archived: bool) -> HubResult<Vec<Workspace>> {
    hub.db().read(|conn| repo::list(conn, include_archived))
}

pub fn rename(hub: &Hub, id: WorkspaceId, new_name: &str) -> HubResult<Workspace> {
    let name = validate_name(new_name)?;
    let now = hub.clock().now_ms();

    let workspace = hub.db().write(|tx| {
        if repo::get(tx, id)?.is_none() {
            return Err(HubError::WorkspaceNotFound { id: id.to_string() });
        }
        if let Some(existing) = repo::find_by_name(tx, &name)?
            && existing.id != id
        {
            return Err(HubError::WorkspaceNameTaken { name: name.clone() });
        }
        repo::update_name(tx, id, &name, now)?;
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "workspace.renamed", "workspace")
                .entity_id(id.to_string())
                .workspace(id)
                .payload(json!({ "name": name })),
        )?;
        repo::get(tx, id)?.ok_or_else(|| HubError::WorkspaceNotFound { id: id.to_string() })
    })?;

    hub.events().publish(
        HubEvent::new(
            now,
            "workspace.renamed",
            EntityRef::new("workspace", id.to_string()),
            json!({ "name": workspace.name }),
        )
        .workspace(id.to_string()),
    );
    Ok(workspace)
}

pub fn archive(hub: &Hub, id: WorkspaceId) -> HubResult<Workspace> {
    set_status(hub, id, WorkspaceStatus::Archived)
}

pub fn unarchive(hub: &Hub, id: WorkspaceId) -> HubResult<Workspace> {
    set_status(hub, id, WorkspaceStatus::Active)
}

fn set_status(hub: &Hub, id: WorkspaceId, status: WorkspaceStatus) -> HubResult<Workspace> {
    let now = hub.clock().now_ms();
    let action = match status {
        WorkspaceStatus::Archived => "workspace.archived",
        WorkspaceStatus::Active => "workspace.unarchived",
    };

    let workspace = hub.db().write(|tx| {
        if repo::get(tx, id)?.is_none() {
            return Err(HubError::WorkspaceNotFound { id: id.to_string() });
        }
        repo::update_status(tx, id, status, now)?;
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, action, "workspace")
                .entity_id(id.to_string())
                .workspace(id)
                .payload(json!({ "status": status.as_str() })),
        )?;
        repo::get(tx, id)?.ok_or_else(|| HubError::WorkspaceNotFound { id: id.to_string() })
    })?;

    hub.events().publish(
        HubEvent::new(
            now,
            action,
            EntityRef::new("workspace", id.to_string()),
            json!({ "status": status.as_str() }),
        )
        .workspace(id.to_string()),
    );
    Ok(workspace)
}

/// Mark a workspace as opened and remember it as the current one.
pub fn open(hub: &Hub, id: WorkspaceId) -> HubResult<Workspace> {
    let now = hub.clock().now_ms();
    let workspace = hub.db().write(|tx| {
        let workspace =
            repo::get(tx, id)?.ok_or_else(|| HubError::WorkspaceNotFound { id: id.to_string() })?;
        if workspace.status == WorkspaceStatus::Archived {
            return Err(HubError::InvalidInput {
                field: Some("id".into()),
                message: "an archived workspace cannot be opened".into(),
            });
        }
        repo::touch_opened(tx, id, now)?;
        settings::set_in_tx(
            tx,
            Scope::Computer,
            None,
            settings::CURRENT_WORKSPACE_KEY,
            &json!(id.to_string()),
            now,
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "workspace.opened", "workspace")
                .entity_id(id.to_string())
                .workspace(id),
        )?;
        repo::get(tx, id)?.ok_or_else(|| HubError::WorkspaceNotFound { id: id.to_string() })
    })?;

    hub.events().publish(
        HubEvent::new(
            now,
            "workspace.opened",
            EntityRef::new("workspace", id.to_string()),
            json!({}),
        )
        .workspace(id.to_string()),
    );
    Ok(workspace)
}

pub fn recent(hub: &Hub, limit: Option<u32>) -> HubResult<Vec<Workspace>> {
    let limit = limit
        .unwrap_or(DEFAULT_RECENT_LIMIT)
        .clamp(1, MAX_RECENT_LIMIT);
    hub.db().read(|conn| repo::recent(conn, limit))
}

fn validate_name(raw: &str) -> HubResult<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("name".into()),
            message: "workspace name must not be empty".into(),
        });
    }
    if name.chars().count() > MAX_NAME_LEN {
        return Err(HubError::InvalidInput {
            field: Some("name".into()),
            message: format!("workspace name must be at most {MAX_NAME_LEN} characters"),
        });
    }
    Ok(name.to_string())
}

fn normalize_description(description: Option<String>) -> HubResult<Option<String>> {
    let description = description
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty());
    if let Some(text) = &description
        && text.chars().count() > MAX_DESCRIPTION_LEN
    {
        return Err(HubError::InvalidInput {
            field: Some("description".into()),
            message: format!("description must be at most {MAX_DESCRIPTION_LEN} characters"),
        });
    }
    Ok(description)
}

/// Validate and canonicalize a workspace root folder.
fn validate_root_path(hub: &Hub, raw: &str) -> HubResult<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("root_path".into()),
            message: "root path must not be empty".into(),
        });
    }
    let path = std::fs::canonicalize(raw).map_err(|_| HubError::InvalidInput {
        field: Some("root_path".into()),
        message: format!("path does not exist: {raw}"),
    })?;
    if !path.is_dir() {
        return Err(HubError::InvalidInput {
            field: Some("root_path".into()),
            message: format!("path is not a directory: {raw}"),
        });
    }

    let data_dir =
        std::fs::canonicalize(hub.data_dir()).unwrap_or_else(|_| hub.data_dir().to_path_buf());
    if is_inside(&path, &data_dir) {
        return Err(HubError::InvalidInput {
            field: Some("root_path".into()),
            message: "a workspace cannot live inside Hierarchy's own data directory".into(),
        });
    }

    Ok(path.to_string_lossy().into_owned())
}

/// Whether `path` is `dir` or below it. Windows paths compare case-insensitively.
fn is_inside(path: &Path, dir: &Path) -> bool {
    let path: PathBuf = normalize(path);
    let dir: PathBuf = normalize(dir);
    path == dir || path.starts_with(&dir)
}

fn normalize(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        PathBuf::from(text.to_lowercase())
    } else {
        PathBuf::from(text.into_owned())
    }
}

#[cfg(test)]
mod tests;
