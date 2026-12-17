//! Persistence for the system graph (nodes and edges).

use std::str::FromStr;

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::error::{HubError, HubResult};
use crate::ids::{GraphEdgeId, GraphNodeId, ProjectId, TaskId};

/// Which graph a node belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphKind {
    /// "What could be": the designed architecture.
    Blueprint,
    /// "What has been done": the live codebase map.
    Live,
}

impl GraphKind {
    pub fn as_str(self) -> &'static str {
        match self {
            GraphKind::Blueprint => "blueprint",
            GraphKind::Live => "live",
        }
    }
}

impl FromStr for GraphKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "blueprint" => Ok(GraphKind::Blueprint),
            "live" => Ok(GraphKind::Live),
            other => Err(format!("unknown graph kind '{other}'")),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphNode {
    pub id: GraphNodeId,
    pub project_id: ProjectId,
    pub graph_kind: GraphKind,
    pub node_type: String,
    pub label: String,
    pub parent_id: Option<GraphNodeId>,
    pub path: Option<String>,
    pub plan_task_id: Option<TaskId>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub w: Option<f64>,
    pub h: Option<f64>,
    pub status: Option<String>,
    pub metadata_json: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewGraphNode {
    pub project_id: ProjectId,
    pub graph_kind: GraphKind,
    pub node_type: String,
    pub label: String,
    pub parent_id: Option<GraphNodeId>,
    pub path: Option<String>,
    pub plan_task_id: Option<TaskId>,
    pub status: Option<String>,
    pub metadata_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphEdge {
    pub id: GraphEdgeId,
    pub project_id: ProjectId,
    pub graph_kind: GraphKind,
    pub source_id: GraphNodeId,
    pub target_id: GraphNodeId,
    pub edge_type: String,
    pub metadata_json: String,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewGraphEdge {
    pub project_id: ProjectId,
    pub graph_kind: GraphKind,
    pub source_id: GraphNodeId,
    pub target_id: GraphNodeId,
    pub edge_type: String,
    pub metadata_json: Option<String>,
}

/// New canvas rectangle for a node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

const NODE_COLUMNS: &str = "id, project_id, graph_kind, node_type, label, parent_id, path, \
     plan_task_id, x, y, w, h, status, metadata_json, created_at, updated_at";

const EDGE_COLUMNS: &str =
    "id, project_id, graph_kind, source_id, target_id, edge_type, metadata_json, created_at";

pub fn insert_node(conn: &Connection, node: NewGraphNode, now_ms: i64) -> HubResult<GraphNode> {
    let id = GraphNodeId::new();
    conn.execute(
        "INSERT INTO graph_nodes
            (id, project_id, graph_kind, node_type, label, parent_id, path, plan_task_id,
             status, metadata_json, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
        params![
            id.to_string(),
            node.project_id.to_string(),
            node.graph_kind.as_str(),
            node.node_type,
            node.label,
            node.parent_id.map(|p| p.to_string()),
            node.path,
            node.plan_task_id.map(|t| t.to_string()),
            node.status,
            node.metadata_json.unwrap_or_else(|| "{}".to_string()),
            now_ms,
        ],
    )?;
    get_node(conn, id)?.ok_or_else(|| HubError::GraphNodeNotFound { id: id.to_string() })
}

pub fn get_node(conn: &Connection, id: GraphNodeId) -> HubResult<Option<GraphNode>> {
    let sql = format!("SELECT {NODE_COLUMNS} FROM graph_nodes WHERE id = ?1");
    conn.query_row(&sql, params![id.to_string()], node_from_row)
        .optional()
        .map_err(HubError::from)
}

pub fn list_nodes(
    conn: &Connection,
    project_id: ProjectId,
    kind: GraphKind,
) -> HubResult<Vec<GraphNode>> {
    let sql = format!(
        "SELECT {NODE_COLUMNS} FROM graph_nodes
         WHERE project_id = ?1 AND graph_kind = ?2
         ORDER BY created_at, id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let nodes = stmt
        .query_map(
            params![project_id.to_string(), kind.as_str()],
            node_from_row,
        )?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(nodes)
}

pub fn update_node_layout(
    conn: &Connection,
    id: GraphNodeId,
    layout: Layout,
    now_ms: i64,
) -> HubResult<()> {
    let changed = conn.execute(
        "UPDATE graph_nodes SET x = ?2, y = ?3, w = ?4, h = ?5, updated_at = ?6 WHERE id = ?1",
        params![
            id.to_string(),
            layout.x,
            layout.y,
            layout.w,
            layout.h,
            now_ms
        ],
    )?;
    if changed == 0 {
        return Err(HubError::GraphNodeNotFound { id: id.to_string() });
    }
    Ok(())
}

pub fn delete_node(conn: &Connection, id: GraphNodeId) -> HubResult<()> {
    match conn.execute(
        "DELETE FROM graph_nodes WHERE id = ?1",
        params![id.to_string()],
    ) {
        Ok(0) => Err(HubError::GraphNodeNotFound { id: id.to_string() }),
        Ok(_) => Ok(()),
        Err(err) if is_foreign_key_violation(&err) => {
            Err(HubError::GraphNodeInUse { id: id.to_string() })
        }
        Err(err) => Err(err.into()),
    }
}

pub fn insert_edge(conn: &Connection, edge: NewGraphEdge, now_ms: i64) -> HubResult<GraphEdge> {
    let id = GraphEdgeId::new();
    conn.execute(
        "INSERT INTO graph_edges
            (id, project_id, graph_kind, source_id, target_id, edge_type, metadata_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            id.to_string(),
            edge.project_id.to_string(),
            edge.graph_kind.as_str(),
            edge.source_id.to_string(),
            edge.target_id.to_string(),
            edge.edge_type,
            edge.metadata_json.unwrap_or_else(|| "{}".to_string()),
            now_ms,
        ],
    )?;
    get_edge(conn, id)?.ok_or_else(|| HubError::GraphEdgeNotFound { id: id.to_string() })
}

pub fn get_edge(conn: &Connection, id: GraphEdgeId) -> HubResult<Option<GraphEdge>> {
    let sql = format!("SELECT {EDGE_COLUMNS} FROM graph_edges WHERE id = ?1");
    conn.query_row(&sql, params![id.to_string()], edge_from_row)
        .optional()
        .map_err(HubError::from)
}

pub fn list_edges(
    conn: &Connection,
    project_id: ProjectId,
    kind: GraphKind,
) -> HubResult<Vec<GraphEdge>> {
    let sql = format!(
        "SELECT {EDGE_COLUMNS} FROM graph_edges
         WHERE project_id = ?1 AND graph_kind = ?2
         ORDER BY created_at, id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let edges = stmt
        .query_map(
            params![project_id.to_string(), kind.as_str()],
            edge_from_row,
        )?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(edges)
}

pub fn delete_edge(conn: &Connection, id: GraphEdgeId) -> HubResult<()> {
    let changed = conn.execute(
        "DELETE FROM graph_edges WHERE id = ?1",
        params![id.to_string()],
    )?;
    if changed == 0 {
        return Err(HubError::GraphEdgeNotFound { id: id.to_string() });
    }
    Ok(())
}

fn node_from_row(row: &Row<'_>) -> rusqlite::Result<GraphNode> {
    Ok(GraphNode {
        id: parse_id(row.get::<_, String>(0)?, 0)?,
        project_id: parse_id(row.get::<_, String>(1)?, 1)?,
        graph_kind: parse_kind(row.get::<_, String>(2)?, 2)?,
        node_type: row.get(3)?,
        label: row.get(4)?,
        parent_id: row
            .get::<_, Option<String>>(5)?
            .map(|s| parse_id(s, 5))
            .transpose()?,
        path: row.get(6)?,
        plan_task_id: row
            .get::<_, Option<String>>(7)?
            .map(|s| parse_id(s, 7))
            .transpose()?,
        x: row.get(8)?,
        y: row.get(9)?,
        w: row.get(10)?,
        h: row.get(11)?,
        status: row.get(12)?,
        metadata_json: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

fn edge_from_row(row: &Row<'_>) -> rusqlite::Result<GraphEdge> {
    Ok(GraphEdge {
        id: parse_id(row.get::<_, String>(0)?, 0)?,
        project_id: parse_id(row.get::<_, String>(1)?, 1)?,
        graph_kind: parse_kind(row.get::<_, String>(2)?, 2)?,
        source_id: parse_id(row.get::<_, String>(3)?, 3)?,
        target_id: parse_id(row.get::<_, String>(4)?, 4)?,
        edge_type: row.get(5)?,
        metadata_json: row.get(6)?,
        created_at: row.get(7)?,
    })
}

fn parse_id<T>(raw: String, column: usize) -> rusqlite::Result<T>
where
    T: FromStr<Err = uuid::Error>,
{
    raw.parse().map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(err),
        )
    })
}

fn parse_kind(raw: String, column: usize) -> rusqlite::Result<GraphKind> {
    raw.parse().map_err(|err: String| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
        )
    })
}

fn is_foreign_key_violation(err: &rusqlite::Error) -> bool {
    matches!(
        err,
        rusqlite::Error::SqliteFailure(inner, _) if inner.code == rusqlite::ErrorCode::ConstraintViolation
    )
}

#[cfg(test)]
mod tests;
