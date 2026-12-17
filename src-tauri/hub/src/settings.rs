//! Scoped settings (computer / workspace / project).
//!
//! Values are JSON. Secrets never belong here: they go to the OS keychain.

use std::str::FromStr;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::Value;

use crate::Hub;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::WorkspaceId;
use crate::workspace;

/// Remembers which workspace the user opened last.
pub const CURRENT_WORKSPACE_KEY: &str = "current_workspace_id";

const MAX_KEY_LEN: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Computer,
    Workspace,
    Project,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Computer => "computer",
            Scope::Workspace => "workspace",
            Scope::Project => "project",
        }
    }
}

impl FromStr for Scope {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "computer" => Ok(Scope::Computer),
            "workspace" => Ok(Scope::Workspace),
            "project" => Ok(Scope::Project),
            other => Err(format!("unknown settings scope '{other}'")),
        }
    }
}

/// Read a setting, or `None` when unset.
pub fn get(hub: &Hub, scope: Scope, scope_id: Option<&str>, key: &str) -> HubResult<Option<Value>> {
    hub.db()
        .read(|conn| get_in_conn(conn, scope, scope_id, key))
}

pub(crate) fn get_in_conn(
    conn: &Connection,
    scope: Scope,
    scope_id: Option<&str>,
    key: &str,
) -> HubResult<Option<Value>> {
    validate_key(key)?;
    let raw: Option<String> = conn
        .query_row(
            "SELECT value_json FROM settings WHERE scope = ?1 AND scope_id IS ?2 AND key = ?3",
            params![scope.as_str(), scope_id, key],
            |row| row.get(0),
        )
        .optional()?;
    raw.map(|json| {
        serde_json::from_str(&json).map_err(|err| HubError::Internal {
            message: format!("stored setting '{key}' is not valid JSON: {err}"),
        })
    })
    .transpose()
}

/// Write a setting and audit the change (the value itself is not audited).
pub fn set(
    hub: &Hub,
    scope: Scope,
    scope_id: Option<&str>,
    key: &str,
    value: Value,
) -> HubResult<()> {
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        set_in_tx(tx, scope, scope_id, key, &value, now)?;
        Ok(())
    })?;

    let mut event = HubEvent::new(
        now,
        "setting.changed",
        EntityRef::new("setting", key),
        serde_json::json!({ "scope": scope.as_str(), "scopeId": scope_id }),
    );
    if scope == Scope::Workspace {
        event = event.workspace(scope_id.unwrap_or_default());
    }
    hub.events().publish(event);
    Ok(())
}

/// Upsert inside the caller's transaction, then write an audit row.
pub(crate) fn set_in_tx(
    tx: &Transaction<'_>,
    scope: Scope,
    scope_id: Option<&str>,
    key: &str,
    value: &Value,
    now_ms: i64,
) -> HubResult<()> {
    validate_key(key)?;
    validate_scope_id(tx, scope, scope_id)?;

    let value_json =
        serde_json::to_string(value).map_err(|err| HubError::internal(err.to_string()))?;
    // UPDATE then INSERT because `ON CONFLICT` cannot target a NULL scope_id.
    let updated = tx.execute(
        "UPDATE settings SET value_json = ?4, updated_at = ?5
         WHERE scope = ?1 AND scope_id IS ?2 AND key = ?3",
        params![scope.as_str(), scope_id, key, value_json, now_ms],
    )?;
    if updated == 0 {
        tx.execute(
            "INSERT INTO settings (scope, scope_id, key, value_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![scope.as_str(), scope_id, key, value_json, now_ms],
        )?;
    }

    audit::append(
        tx,
        AuditEntry::new(now_ms, ActorType::Human, "setting.changed", "setting").payload(
            serde_json::json!({
                "scope": scope.as_str(),
                "scopeId": scope_id,
                "key": key,
            }),
        ),
    )?;
    Ok(())
}

fn validate_scope_id(tx: &Transaction<'_>, scope: Scope, scope_id: Option<&str>) -> HubResult<()> {
    match scope {
        Scope::Computer => {
            if scope_id.is_some() {
                return Err(HubError::InvalidInput {
                    field: Some("scope_id".into()),
                    message: "computer-scoped settings must not have a scope_id".into(),
                });
            }
        }
        Scope::Workspace => {
            let raw = scope_id.ok_or_else(|| HubError::InvalidInput {
                field: Some("scope_id".into()),
                message: "workspace-scoped settings need a workspace id".into(),
            })?;
            let id: WorkspaceId = raw.parse().map_err(|_| HubError::InvalidInput {
                field: Some("scope_id".into()),
                message: "not a valid workspace id".into(),
            })?;
            if workspace::repo::get(tx, id)?.is_none() {
                return Err(HubError::WorkspaceNotFound {
                    id: raw.to_string(),
                });
            }
        }
        Scope::Project => {
            let raw = scope_id.ok_or_else(|| HubError::InvalidInput {
                field: Some("scope_id".into()),
                message: "project-scoped settings need a project id".into(),
            })?;
            let exists: i64 = tx.query_row(
                "SELECT count(*) FROM projects WHERE id = ?1",
                params![raw],
                |row| row.get(0),
            )?;
            if exists == 0 {
                return Err(HubError::InvalidInput {
                    field: Some("scope_id".into()),
                    message: format!("project not found: {raw}"),
                });
            }
        }
    }
    Ok(())
}

fn validate_key(key: &str) -> HubResult<()> {
    let key = key.trim();
    let valid_chars = key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if key.is_empty() || key.len() > MAX_KEY_LEN || !valid_chars {
        return Err(HubError::InvalidInput {
            field: Some("key".into()),
            message: format!(
                "setting keys must be 1-{MAX_KEY_LEN} chars of [a-z0-9._-], got '{key}'"
            ),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests;
