//! Persistence for the system graph (nodes and edges), including the Track C
//! canvas columns: zoom level, lane, icons, pinning, plan linkage and drift.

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
    pub zoom_level: i64,
    pub lane: Option<String>,
    pub icon_library: Option<String>,
    pub icon_name: Option<String>,
    pub icon_palette: bool,
    pub pinned: bool,
    pub mapped_state: String,
    pub blueprint_node_id: Option<GraphNodeId>,
    pub path_globs_json: String,
    pub contract_kind: Option<String>,
    pub agent_id: Option<String>,
    pub phase_id: Option<String>,
    pub updated_by: String,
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

/// Full canvas node input. Omitted fields take their schema defaults.
#[derive(Debug, Clone)]
pub struct NewCanvasNode {
    pub project_id: ProjectId,
    pub graph_kind: GraphKind,
    pub node_type: String,
    pub label: String,
    pub parent_id: Option<GraphNodeId>,
    pub path: Option<String>,
    pub plan_task_id: Option<TaskId>,
    pub status: Option<String>,
    pub metadata_json: Option<String>,
    pub zoom_level: i64,
    pub lane: Option<String>,
    pub icon_library: Option<String>,
    pub icon_name: Option<String>,
    pub icon_palette: bool,
    pub pinned: bool,
    pub mapped_state: Option<String>,
    pub blueprint_node_id: Option<GraphNodeId>,
    pub path_globs_json: Option<String>,
    pub contract_kind: Option<String>,
    pub agent_id: Option<String>,
    pub phase_id: Option<String>,
    pub updated_by: Option<String>,
}

impl From<NewGraphNode> for NewCanvasNode {
    fn from(node: NewGraphNode) -> Self {
        Self {
            project_id: node.project_id,
            graph_kind: node.graph_kind,
            node_type: node.node_type,
            label: node.label,
            parent_id: node.parent_id,
            path: node.path,
            plan_task_id: node.plan_task_id,
            status: node.status,
            metadata_json: node.metadata_json,
            zoom_level: 0,
            lane: None,
            icon_library: None,
            icon_name: None,
            icon_palette: false,
            pinned: false,
            mapped_state: None,
            blueprint_node_id: None,
            path_globs_json: None,
            contract_kind: None,
            agent_id: None,
            phase_id: None,
            updated_by: None,
        }
    }
}

/// Editable canvas node fields for an upsert update.
#[derive(Debug, Clone, Default)]
pub struct NodePatch {
    pub label: Option<String>,
    pub node_type: Option<String>,
    pub parent_id: Option<Option<GraphNodeId>>,
    pub path: Option<Option<String>>,
    pub plan_task_id: Option<Option<TaskId>>,
    pub status: Option<Option<String>>,
    pub metadata_json: Option<String>,
    pub zoom_level: Option<i64>,
    pub lane: Option<Option<String>>,
    pub icon_library: Option<Option<String>>,
    pub icon_name: Option<Option<String>>,
    pub icon_palette: Option<bool>,
    pub pinned: Option<bool>,
    pub mapped_state: Option<String>,
    pub blueprint_node_id: Option<Option<GraphNodeId>>,
    pub path_globs_json: Option<String>,
    pub contract_kind: Option<Option<String>>,
    pub agent_id: Option<Option<String>>,
    pub phase_id: Option<Option<String>>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub w: Option<f64>,
    pub h: Option<f64>,
    pub updated_by: Option<String>,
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
    pub label: Option<String>,
    pub direction: String,
    pub source_port: String,
    pub target_port: String,
    pub waypoints_json: Option<String>,
    pub drift_status: String,
    pub blueprint_edge_id: Option<GraphEdgeId>,
    pub evidence_paths_json: String,
    pub updated_by: String,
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

/// Full canvas edge input.
#[derive(Debug, Clone)]
pub struct NewCanvasEdge {
    pub project_id: ProjectId,
    pub graph_kind: GraphKind,
    pub source_id: GraphNodeId,
    pub target_id: GraphNodeId,
    pub edge_type: String,
    pub metadata_json: Option<String>,
    pub label: Option<String>,
    pub direction: Option<String>,
    pub source_port: Option<String>,
    pub target_port: Option<String>,
    pub waypoints_json: Option<String>,
    pub drift_status: Option<String>,
    pub blueprint_edge_id: Option<GraphEdgeId>,
    pub evidence_paths_json: Option<String>,
    pub updated_by: Option<String>,
}

impl From<NewGraphEdge> for NewCanvasEdge {
    fn from(edge: NewGraphEdge) -> Self {
        Self {
            project_id: edge.project_id,
            graph_kind: edge.graph_kind,
            source_id: edge.source_id,
            target_id: edge.target_id,
            edge_type: edge.edge_type,
            metadata_json: edge.metadata_json,
            label: None,
            direction: None,
            source_port: None,
            target_port: None,
            waypoints_json: None,
            drift_status: None,
            blueprint_edge_id: None,
            evidence_paths_json: None,
            updated_by: None,
        }
    }
}

/// Editable canvas edge fields for an upsert update.
#[derive(Debug, Clone, Default)]
pub struct EdgePatch {
    pub edge_type: Option<String>,
    pub metadata_json: Option<String>,
    pub label: Option<Option<String>>,
    pub direction: Option<String>,
    pub source_port: Option<String>,
    pub target_port: Option<String>,
    pub waypoints_json: Option<Option<String>>,
    pub drift_status: Option<String>,
    pub blueprint_edge_id: Option<Option<GraphEdgeId>>,
    pub evidence_paths_json: Option<String>,
    pub updated_by: Option<String>,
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
     plan_task_id, x, y, w, h, status, metadata_json, created_at, updated_at, \
     zoom_level, lane, icon_library, icon_name, icon_palette, pinned, mapped_state, \
     blueprint_node_id, path_globs_json, contract_kind, agent_id, phase_id, updated_by";

const EDGE_COLUMNS: &str = "id, project_id, graph_kind, source_id, target_id, edge_type, \
     metadata_json, created_at, label, direction, source_port, target_port, \
     waypoints_json, drift_status, blueprint_edge_id, evidence_paths_json, updated_by";

pub fn insert_node(conn: &Connection, node: NewGraphNode, now_ms: i64) -> HubResult<GraphNode> {
    insert_canvas_node(conn, node.into(), now_ms)
}

pub fn insert_canvas_node(
    conn: &Connection,
    node: NewCanvasNode,
    now_ms: i64,
) -> HubResult<GraphNode> {
    let id = GraphNodeId::new();
    conn.execute(
        "INSERT INTO graph_nodes
            (id, project_id, graph_kind, node_type, label, parent_id, path, plan_task_id,
             status, metadata_json, created_at, updated_at, zoom_level, lane, icon_library,
             icon_name, icon_palette, pinned, mapped_state, blueprint_node_id,
             path_globs_json, contract_kind, agent_id, phase_id, updated_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11, ?12, ?13, ?14, ?15,
                 ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)",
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
            node.zoom_level,
            node.lane,
            node.icon_library,
            node.icon_name,
            node.icon_palette as i64,
            node.pinned as i64,
            node.mapped_state.unwrap_or_else(|| "mapped".to_string()),
            node.blueprint_node_id.map(|p| p.to_string()),
            node.path_globs_json.unwrap_or_else(|| "[]".to_string()),
            node.contract_kind,
            node.agent_id,
            node.phase_id,
            node.updated_by.unwrap_or_else(|| "system".to_string()),
        ],
    )?;
    get_node(conn, id)?.ok_or_else(|| HubError::GraphNodeNotFound { id: id.to_string() })
}

pub fn update_node_patch(
    conn: &Connection,
    id: GraphNodeId,
    patch: &NodePatch,
    now_ms: i64,
) -> HubResult<GraphNode> {
    let Some(current) = get_node(conn, id)? else {
        return Err(HubError::GraphNodeNotFound { id: id.to_string() });
    };
    let label = patch.label.clone().unwrap_or(current.label);
    let node_type = patch.node_type.clone().unwrap_or(current.node_type);
    let parent_id = match &patch.parent_id {
        Some(value) => *value,
        None => current.parent_id,
    };
    let path = match &patch.path {
        Some(value) => value.clone(),
        None => current.path,
    };
    let plan_task_id = match &patch.plan_task_id {
        Some(value) => *value,
        None => current.plan_task_id,
    };
    let status = match &patch.status {
        Some(value) => value.clone(),
        None => current.status,
    };
    let metadata_json = patch.metadata_json.clone().unwrap_or(current.metadata_json);
    let zoom_level = patch.zoom_level.unwrap_or(current.zoom_level);
    let lane = match &patch.lane {
        Some(value) => value.clone(),
        None => current.lane,
    };
    let icon_library = match &patch.icon_library {
        Some(value) => value.clone(),
        None => current.icon_library,
    };
    let icon_name = match &patch.icon_name {
        Some(value) => value.clone(),
        None => current.icon_name,
    };
    let icon_palette = patch.icon_palette.unwrap_or(current.icon_palette);
    let pinned = patch.pinned.unwrap_or(current.pinned);
    let mapped_state = patch.mapped_state.clone().unwrap_or(current.mapped_state);
    let blueprint_node_id = match &patch.blueprint_node_id {
        Some(value) => *value,
        None => current.blueprint_node_id,
    };
    let path_globs_json = patch
        .path_globs_json
        .clone()
        .unwrap_or(current.path_globs_json);
    let contract_kind = match &patch.contract_kind {
        Some(value) => value.clone(),
        None => current.contract_kind,
    };
    let agent_id = match &patch.agent_id {
        Some(value) => value.clone(),
        None => current.agent_id,
    };
    let phase_id = match &patch.phase_id {
        Some(value) => value.clone(),
        None => current.phase_id,
    };
    let updated_by = patch.updated_by.clone().unwrap_or(current.updated_by);
    conn.execute(
        "UPDATE graph_nodes SET label=?2, node_type=?3, parent_id=?4, path=?5,
            plan_task_id=?6, status=?7, metadata_json=?8, zoom_level=?9, lane=?10,
            icon_library=?11, icon_name=?12, icon_palette=?13, pinned=?14,
            mapped_state=?15, blueprint_node_id=?16, path_globs_json=?17,
            contract_kind=?18, agent_id=?19, phase_id=?20, updated_by=?21,
            x=coalesce(?22, x), y=coalesce(?23, y), w=coalesce(?24, w), h=coalesce(?25, h),
            updated_at=?26
         WHERE id=?1",
        params![
            id.to_string(),
            label,
            node_type,
            parent_id.map(|p| p.to_string()),
            path,
            plan_task_id.map(|t| t.to_string()),
            status,
            metadata_json,
            zoom_level,
            lane,
            icon_library,
            icon_name,
            icon_palette as i64,
            pinned as i64,
            mapped_state,
            blueprint_node_id.map(|p| p.to_string()),
            path_globs_json,
            contract_kind,
            agent_id,
            phase_id,
            updated_by,
            patch.x,
            patch.y,
            patch.w,
            patch.h,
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
    // Remove incident edges first; the Phase 1 API allowed leaf deletion only,
    // so keep the old foreign-key error when children or edges remain.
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
    insert_canvas_edge(conn, edge.into(), now_ms)
}

pub fn insert_canvas_edge(
    conn: &Connection,
    edge: NewCanvasEdge,
    now_ms: i64,
) -> HubResult<GraphEdge> {
    let id = GraphEdgeId::new();
    conn.execute(
        "INSERT INTO graph_edges
            (id, project_id, graph_kind, source_id, target_id, edge_type, metadata_json,
             created_at, label, direction, source_port, target_port, waypoints_json,
             drift_status, blueprint_edge_id, evidence_paths_json, updated_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        params![
            id.to_string(),
            edge.project_id.to_string(),
            edge.graph_kind.as_str(),
            edge.source_id.to_string(),
            edge.target_id.to_string(),
            edge.edge_type,
            edge.metadata_json.unwrap_or_else(|| "{}".to_string()),
            now_ms,
            edge.label,
            edge.direction.unwrap_or_else(|| "uni".to_string()),
            edge.source_port.unwrap_or_else(|| "E".to_string()),
            edge.target_port.unwrap_or_else(|| "W".to_string()),
            edge.waypoints_json,
            edge.drift_status.unwrap_or_else(|| "ok".to_string()),
            edge.blueprint_edge_id.map(|id| id.to_string()),
            edge.evidence_paths_json.unwrap_or_else(|| "[]".to_string()),
            edge.updated_by.unwrap_or_else(|| "system".to_string()),
        ],
    )?;
    get_edge(conn, id)?.ok_or_else(|| HubError::GraphEdgeNotFound { id: id.to_string() })
}

pub fn update_edge_patch(
    conn: &Connection,
    id: GraphEdgeId,
    patch: &EdgePatch,
    now_ms: i64,
) -> HubResult<GraphEdge> {
    let Some(current) = get_edge(conn, id)? else {
        return Err(HubError::GraphEdgeNotFound { id: id.to_string() });
    };
    let edge_type = patch.edge_type.clone().unwrap_or(current.edge_type);
    let metadata_json = patch.metadata_json.clone().unwrap_or(current.metadata_json);
    let label = match &patch.label {
        Some(value) => value.clone(),
        None => current.label,
    };
    let direction = patch.direction.clone().unwrap_or(current.direction);
    let source_port = patch.source_port.clone().unwrap_or(current.source_port);
    let target_port = patch.target_port.clone().unwrap_or(current.target_port);
    let waypoints_json = match &patch.waypoints_json {
        Some(value) => value.clone(),
        None => current.waypoints_json,
    };
    let drift_status = patch.drift_status.clone().unwrap_or(current.drift_status);
    let blueprint_edge_id = match &patch.blueprint_edge_id {
        Some(value) => *value,
        None => current.blueprint_edge_id,
    };
    let evidence_paths_json = patch
        .evidence_paths_json
        .clone()
        .unwrap_or(current.evidence_paths_json);
    let updated_by = patch.updated_by.clone().unwrap_or(current.updated_by);
    conn.execute(
        "UPDATE graph_edges SET edge_type=?2, metadata_json=?3, label=?4, direction=?5,
            source_port=?6, target_port=?7, waypoints_json=?8, drift_status=?9,
            blueprint_edge_id=?10, evidence_paths_json=?11, updated_by=?12
         WHERE id=?1",
        params![
            id.to_string(),
            edge_type,
            metadata_json,
            label,
            direction,
            source_port,
            target_port,
            waypoints_json,
            drift_status,
            blueprint_edge_id.map(|id| id.to_string()),
            evidence_paths_json,
            updated_by,
        ],
    )?;
    // Keep updated_at touch via node column? graph_edges has no updated_at.
    let _ = now_ms;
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
        zoom_level: row.get(16)?,
        lane: row.get(17)?,
        icon_library: row.get(18)?,
        icon_name: row.get(19)?,
        icon_palette: row.get::<_, i64>(20)? != 0,
        pinned: row.get::<_, i64>(21)? != 0,
        mapped_state: row.get(22)?,
        blueprint_node_id: row
            .get::<_, Option<String>>(23)?
            .map(|s| parse_id(s, 23))
            .transpose()?,
        path_globs_json: row.get(24)?,
        contract_kind: row.get(25)?,
        agent_id: row.get(26)?,
        phase_id: row.get(27)?,
        updated_by: row.get(28)?,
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
        label: row.get(8)?,
        direction: row.get(9)?,
        source_port: row.get(10)?,
        target_port: row.get(11)?,
        waypoints_json: row.get(12)?,
        drift_status: row.get(13)?,
        blueprint_edge_id: row
            .get::<_, Option<String>>(14)?
            .map(|s| parse_id(s, 14))
            .transpose()?,
        evidence_paths_json: row.get(15)?,
        updated_by: row.get(16)?,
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
