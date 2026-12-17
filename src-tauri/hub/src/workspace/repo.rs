//! Workspace persistence.

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{Workspace, WorkspaceStatus};
use crate::error::HubResult;
use crate::ids::WorkspaceId;

const COLUMNS: &str =
    "id, name, description, root_path, status, created_at, updated_at, last_opened_at";

pub fn insert(conn: &Connection, workspace: &Workspace) -> HubResult<()> {
    conn.execute(
        "INSERT INTO workspaces
            (id, name, description, root_path, status, created_at, updated_at, last_opened_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            workspace.id.to_string(),
            workspace.name,
            workspace.description,
            workspace.root_path,
            workspace.status.as_str(),
            workspace.created_at,
            workspace.updated_at,
            workspace.last_opened_at,
        ],
    )?;
    Ok(())
}

pub fn get(conn: &Connection, id: WorkspaceId) -> HubResult<Option<Workspace>> {
    let sql = format!("SELECT {COLUMNS} FROM workspaces WHERE id = ?1");
    let workspace = conn
        .query_row(&sql, params![id.to_string()], workspace_from_row)
        .optional()?;
    Ok(workspace)
}

pub fn find_by_name(conn: &Connection, name: &str) -> HubResult<Option<Workspace>> {
    let sql = format!("SELECT {COLUMNS} FROM workspaces WHERE name = ?1 COLLATE NOCASE");
    let workspace = conn
        .query_row(&sql, params![name], workspace_from_row)
        .optional()?;
    Ok(workspace)
}

pub fn list(conn: &Connection, include_archived: bool) -> HubResult<Vec<Workspace>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM workspaces {} ORDER BY created_at, id",
        if include_archived {
            ""
        } else {
            "WHERE status = 'active'"
        }
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([], workspace_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn recent(conn: &Connection, limit: u32) -> HubResult<Vec<Workspace>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM workspaces WHERE last_opened_at IS NOT NULL
         ORDER BY last_opened_at DESC LIMIT ?1"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([limit], workspace_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn update_name(conn: &Connection, id: WorkspaceId, name: &str, now_ms: i64) -> HubResult<()> {
    conn.execute(
        "UPDATE workspaces SET name = ?2, updated_at = ?3 WHERE id = ?1",
        params![id.to_string(), name, now_ms],
    )?;
    Ok(())
}

pub fn update_status(
    conn: &Connection,
    id: WorkspaceId,
    status: WorkspaceStatus,
    now_ms: i64,
) -> HubResult<()> {
    conn.execute(
        "UPDATE workspaces SET status = ?2, updated_at = ?3 WHERE id = ?1",
        params![id.to_string(), status.as_str(), now_ms],
    )?;
    Ok(())
}

pub fn touch_opened(conn: &Connection, id: WorkspaceId, now_ms: i64) -> HubResult<()> {
    conn.execute(
        "UPDATE workspaces SET last_opened_at = ?2, updated_at = ?2 WHERE id = ?1",
        params![id.to_string(), now_ms],
    )?;
    Ok(())
}

fn workspace_from_row(row: &Row<'_>) -> rusqlite::Result<Workspace> {
    let status_raw: String = row.get(4)?;
    let status = status_raw.parse().map_err(|err: String| {
        rusqlite::Error::FromSqlConversionFailure(
            4,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
        )
    })?;
    Ok(Workspace {
        id: row.get::<_, String>(0)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?,
        name: row.get(1)?,
        description: row.get(2)?,
        root_path: row.get(3)?,
        status,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
        last_opened_at: row.get(7)?,
    })
}
