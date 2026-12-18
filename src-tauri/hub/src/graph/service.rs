//! System Canvas service layer. Every Tauri command and MCP tool calls these
//! functions so both surfaces share one code path, role checks and audit rows.

use std::collections::HashMap;

use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::{GraphEdgeId, GraphNodeId, ProjectId, TaskId};
use crate::tier::Tier;

use super::drift::{self, DriftViolation};
use super::repo::{self, EdgePatch, GraphKind, GraphNode, NewCanvasEdge, NodePatch};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphScene {
    pub project_id: String,
    pub graph_kind: String,
    pub nodes: Vec<Value>,
    pub edges: Vec<Value>,
    pub violations: Vec<DiagViolation>,
    pub unmapped_count: usize,
    pub plan_locked: bool,
    pub plan_version_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagViolation {
    pub id: String,
    pub project_id: String,
    pub task_id: Option<String>,
    pub kind: String,
    pub source_node_id: Option<String>,
    pub target_node_id: Option<String>,
    pub live_edge_id: Option<String>,
    pub message: String,
    pub status: String,
    pub resolved_by: Option<String>,
    pub resolved_at: Option<i64>,
    pub created_at: i64,
}

impl From<DriftViolation> for DiagViolation {
    fn from(value: DriftViolation) -> Self {
        Self {
            id: value.id,
            project_id: value.project_id,
            task_id: value.task_id,
            kind: value.kind,
            source_node_id: value.source_node_id,
            target_node_id: value.target_node_id,
            live_edge_id: value.live_edge_id,
            message: value.message,
            status: value.status,
            resolved_by: value.resolved_by,
            resolved_at: value.resolved_at,
            created_at: value.created_at,
        }
    }
}

fn actor_label(actor: &Actor) -> String {
    actor.id_str().unwrap_or(actor.kind.as_str()).to_string()
}

fn plan_lock_state(hub: &Hub, project_id: ProjectId) -> HubResult<(bool, Option<String>)> {
    let project = crate::project::get(hub, project_id)?;
    let Some(plan_id) = project.current_plan_version_id else {
        return Ok((false, None));
    };
    let plan = crate::plan::get(hub, plan_id)?;
    Ok((
        plan.status == crate::plan::PlanStatus::Locked,
        Some(plan_id.to_string()),
    ))
}

fn ensure_blueprint_editable(hub: &Hub, project_id: ProjectId, actor: &Actor) -> HubResult<()> {
    if actor.tier == Some(Tier::Worker) {
        return Err(HubError::Forbidden {
            action: "canvas_edit_blueprint".into(),
            actor: actor.kind.as_str().to_string(),
        });
    }
    let (locked, _) = plan_lock_state(hub, project_id)?;
    if locked {
        return Err(HubError::CanvasPlanLocked {
            message: "locked Architecture Plan can only change through a Change Order".into(),
        });
    }
    Ok(())
}

fn ensure_live_editable(actor: &Actor) -> HubResult<()> {
    if actor.is_human() {
        return Ok(());
    }
    if actor.is_agent() {
        if actor.tier == Some(Tier::Leader) {
            return Ok(());
        }
        return Err(HubError::Forbidden {
            action: "canvas_edit_live_map".into(),
            actor: actor.kind.as_str().to_string(),
        });
    }
    Err(HubError::Forbidden {
        action: "canvas_edit_live_map".into(),
        actor: actor.kind.as_str().to_string(),
    })
}

pub fn check_role_for_kind(
    hub: &Hub,
    project_id: ProjectId,
    kind: GraphKind,
    actor: &Actor,
) -> HubResult<()> {
    match kind {
        GraphKind::Blueprint => ensure_blueprint_editable(hub, project_id, actor),
        GraphKind::Live => ensure_live_editable(actor),
    }
}

fn publish_delta(hub: &Hub, project: ProjectId, kind: GraphKind, revision: &str, extra: Value) {
    let now = hub.clock().now_ms();
    let mut payload = json!({
        "graph_kind": kind.as_str(),
        "revision": revision,
    });
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("delta".into(), extra);
    }
    hub.events().publish(
        HubEvent::new(
            now,
            "graph.delta",
            EntityRef::new("project", project.to_string()),
            payload,
        )
        .project(project.to_string()),
    );
}

fn validate_parent(
    conn: &rusqlite::Connection,
    project_id: ProjectId,
    kind: GraphKind,
    parent_id: Option<GraphNodeId>,
    zoom_level: i64,
) -> HubResult<()> {
    let Some(parent_id) = parent_id else {
        return Ok(());
    };
    let parent = repo::get_node(conn, parent_id)?
        .ok_or_else(|| HubError::invalid_input("parent node does not exist"))?;
    if parent.project_id != project_id || parent.graph_kind != kind {
        return Err(HubError::invalid_input(
            "parent node must belong to the same project and graph kind",
        ));
    }
    if zoom_level < parent.zoom_level {
        return Err(HubError::invalid_input(
            "child zoom level cannot be smaller than parent zoom level",
        ));
    }
    Ok(())
}

fn validate_icon(
    conn: &rusqlite::Connection,
    library: Option<&str>,
    name: Option<&str>,
) -> HubResult<()> {
    match (library, name) {
        (None, None) => Ok(()),
        (Some(lib), Some(name)) => {
            let core = super::icons::core_icon(lib, name).is_some();
            let cached: i64 = conn.query_row(
                "SELECT count(*) FROM icon_cache WHERE library = ?1 AND name = ?2",
                params![lib, name],
                |row| row.get(0),
            )?;
            if core || cached > 0 {
                Ok(())
            } else {
                Err(HubError::CanvasIconNotFound {
                    library: lib.to_string(),
                    name: name.to_string(),
                })
            }
        }
        _ => Err(HubError::invalid_input(
            "icon_library and icon_name must be set together",
        )),
    }
}

fn validate_path_globs(raw: &str) -> HubResult<()> {
    let values: Vec<String> = serde_json::from_str(raw)
        .map_err(|_| HubError::invalid_input("path_globs_json must be a JSON string array"))?;
    for value in values {
        globset::Glob::new(&value)
            .map_err(|err| HubError::invalid_input(format!("bad glob '{value}': {err}")))?;
    }
    Ok(())
}

fn verify_path_exists(hub: &Hub, project_id: ProjectId, path: &str) -> HubResult<()> {
    let cleaned = path.trim().replace('\\', "/");
    if cleaned.is_empty()
        || cleaned.starts_with('/')
        || cleaned.split('/').any(|p| p == "..")
        || cleaned.contains(':')
    {
        return Err(HubError::CanvasFileNotFound {
            path: path.to_string(),
        });
    }
    let project = crate::project::get(hub, project_id)?;
    let Some(repo_path) = project.repo_path else {
        return Err(HubError::CanvasFileNotFound {
            path: path.to_string(),
        });
    };
    let root = std::path::PathBuf::from(&repo_path);
    if !root.join(&cleaned).exists() {
        return Err(HubError::CanvasFileNotFound {
            path: path.to_string(),
        });
    }
    Ok(())
}

fn check_live_paths(
    hub: &Hub,
    project_id: ProjectId,
    kind: GraphKind,
    item: &Value,
) -> HubResult<()> {
    if kind != GraphKind::Live {
        return Ok(());
    }
    if let Some(path) = item.get("path").and_then(Value::as_str) {
        verify_path_exists(hub, project_id, path)?;
    }
    if let Some(raw) = item.get("evidence_paths_json") {
        let paths: Vec<String> = match raw {
            Value::String(s) => serde_json::from_str(s).unwrap_or_default(),
            Value::Array(items) => items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            _ => vec![],
        };
        for path in paths {
            verify_path_exists(hub, project_id, &path)?;
        }
    }
    Ok(())
}

fn node_patch_from_item(item: &Value) -> NodePatch {
    let parse_node = |key: &str| -> Option<Option<GraphNodeId>> {
        match item.get(key) {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::String(raw)) => Some(raw.parse().ok()),
            _ => None,
        }
    };
    let parse_task = |key: &str| -> Option<Option<TaskId>> {
        match item.get(key) {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::String(raw)) => Some(raw.parse().ok()),
            _ => None,
        }
    };
    NodePatch {
        label: item
            .get("label")
            .and_then(Value::as_str)
            .map(str::to_string),
        node_type: item
            .get("node_type")
            .and_then(Value::as_str)
            .map(str::to_string),
        parent_id: parse_node("parent_id"),
        path: item.get("path").map(|v| v.as_str().map(str::to_string)),
        plan_task_id: parse_task("plan_task_id"),
        status: item.get("status").map(|v| v.as_str().map(str::to_string)),
        metadata_json: item
            .get("metadata_json")
            .and_then(Value::as_str)
            .map(str::to_string),
        zoom_level: item.get("zoom_level").and_then(Value::as_i64),
        lane: item.get("lane").map(|v| v.as_str().map(str::to_string)),
        icon_library: item
            .get("icon_library")
            .map(|v| v.as_str().map(str::to_string)),
        icon_name: item
            .get("icon_name")
            .map(|v| v.as_str().map(str::to_string)),
        icon_palette: item.get("icon_palette").and_then(Value::as_bool),
        pinned: item.get("pinned").and_then(Value::as_bool),
        mapped_state: item
            .get("mapped_state")
            .and_then(Value::as_str)
            .map(str::to_string),
        blueprint_node_id: parse_node("blueprint_node_id"),
        path_globs_json: item.get("path_globs_json").and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| serde_json::to_string(v).ok())
        }),
        contract_kind: item
            .get("contract_kind")
            .map(|v| v.as_str().map(str::to_string)),
        agent_id: item.get("agent_id").map(|v| v.as_str().map(str::to_string)),
        phase_id: item.get("phase_id").map(|v| v.as_str().map(str::to_string)),
        x: item.get("x").and_then(Value::as_f64),
        y: item.get("y").and_then(Value::as_f64),
        w: item.get("w").and_then(Value::as_f64),
        h: item.get("h").and_then(Value::as_f64),
        updated_by: item
            .get("updated_by")
            .and_then(Value::as_str)
            .map(str::to_string),
    }
}

fn edge_patch_from_item(item: &Value) -> EdgePatch {
    let parse_edge = |key: &str| -> Option<Option<GraphEdgeId>> {
        match item.get(key) {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::String(raw)) => Some(raw.parse().ok()),
            _ => None,
        }
    };
    EdgePatch {
        edge_type: item
            .get("edge_type")
            .and_then(Value::as_str)
            .map(str::to_string),
        metadata_json: item
            .get("metadata_json")
            .and_then(Value::as_str)
            .map(str::to_string),
        label: item.get("label").map(|v| v.as_str().map(str::to_string)),
        direction: item
            .get("direction")
            .and_then(Value::as_str)
            .map(str::to_string),
        source_port: item
            .get("source_port")
            .and_then(Value::as_str)
            .map(str::to_string),
        target_port: item
            .get("target_port")
            .and_then(Value::as_str)
            .map(str::to_string),
        waypoints_json: item.get("waypoints_json").map(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| serde_json::to_string(v).ok())
        }),
        drift_status: item
            .get("drift_status")
            .and_then(Value::as_str)
            .map(str::to_string),
        blueprint_edge_id: parse_edge("blueprint_edge_id"),
        evidence_paths_json: item.get("evidence_paths_json").and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| serde_json::to_string(v).ok())
        }),
        updated_by: item
            .get("updated_by")
            .and_then(Value::as_str)
            .map(str::to_string),
    }
}

/// Create or update one canvas node from JSON-shaped fields.
pub fn upsert_node_json(
    hub: &Hub,
    project_id: ProjectId,
    kind: GraphKind,
    item: &Value,
    actor: &Actor,
) -> HubResult<Value> {
    check_role_for_kind(hub, project_id, kind, actor)?;
    check_live_paths(hub, project_id, kind, item)?;
    let existing_id = item
        .get("id")
        .and_then(Value::as_str)
        .map(|raw| {
            raw.parse::<GraphNodeId>()
                .map_err(|_| HubError::invalid_input("bad node id"))
        })
        .transpose()?;
    let now = hub.clock().now_ms();
    let updated = hub.db().write(|tx| {
        let node = if let Some(id) = existing_id {
            let current = repo::get_node(tx, id)?
                .ok_or_else(|| HubError::GraphNodeNotFound { id: id.to_string() })?;
            if current.project_id != project_id || current.graph_kind != kind {
                return Err(HubError::invalid_input("node belongs to another graph"));
            }
            let patch = node_patch_from_item(item);
            let next_zoom = patch.zoom_level.unwrap_or(current.zoom_level);
            if let Some(parent) = patch.parent_id {
                validate_parent(tx, project_id, kind, parent, next_zoom)?;
            }
            let merged_icon_lib = patch
                .icon_library
                .clone()
                .unwrap_or(current.icon_library.clone());
            let merged_icon_name = patch.icon_name.clone().unwrap_or(current.icon_name.clone());
            validate_icon(tx, merged_icon_lib.as_deref(), merged_icon_name.as_deref())?;
            if let Some(globs) = &patch.path_globs_json {
                validate_path_globs(globs)?;
            }
            repo::update_node_patch(tx, id, &patch, now)?
        } else {
            let mut input = drift::new_node_from_json(project_id, kind, item, &actor_label(actor))?;
            if input.updated_by.is_none() {
                input.updated_by = Some(actor_label(actor));
            }
            if let Some(parent) = input.parent_id {
                validate_parent(tx, project_id, kind, Some(parent), input.zoom_level)?;
            }
            validate_icon(
                tx,
                input.icon_library.as_deref(),
                input.icon_name.as_deref(),
            )?;
            validate_path_globs(input.path_globs_json.as_deref().unwrap_or("[]"))?;
            repo::insert_canvas_node(tx, input, now)?
        };
        audit::append(
            tx,
            AuditEntry {
                actor_type: actor.kind.audit_type(),
                actor_id: actor.id_str().map(str::to_string),
                ..AuditEntry::new(
                    now,
                    actor.kind.audit_type(),
                    "canvas.node_upserted",
                    "graph_node",
                )
                .entity_id(node.id.to_string())
                .project(project_id)
                .payload(json!({ "graph_kind": kind.as_str(), "label": node.label }))
            },
        )?;
        Ok(node)
    })?;
    publish_delta(
        hub,
        project_id,
        kind,
        "node_upserted",
        json!({ "node": drift::node_json(updated.clone()) }),
    );
    if kind == GraphKind::Live {
        let outcome = drift::run_drift_check(hub, project_id, None)?;
        if !outcome.violations.is_empty() {
            return Err(HubError::ArchitectureDrift {
                message: outcome.violations[0].message.clone(),
                violations: outcome
                    .violations
                    .into_iter()
                    .map(|v| serde_json::to_value(v).unwrap_or(Value::Null))
                    .collect(),
            });
        }
    }
    Ok(json!({ "node": drift::node_json(updated) }))
}

/// Delete a node and its incident edges.
pub fn delete_node_service(
    hub: &Hub,
    project_id: ProjectId,
    kind: GraphKind,
    node_id: GraphNodeId,
    actor: &Actor,
) -> HubResult<()> {
    check_role_for_kind(hub, project_id, kind, actor)?;
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        let node = repo::get_node(tx, node_id)?.ok_or_else(|| HubError::GraphNodeNotFound {
            id: node_id.to_string(),
        })?;
        if node.project_id != project_id || node.graph_kind != kind {
            return Err(HubError::invalid_input("node belongs to another graph"));
        }
        let child_count: i64 = tx.query_row(
            "SELECT count(*) FROM graph_nodes WHERE parent_id = ?1",
            params![node_id.to_string()],
            |row| row.get(0),
        )?;
        if child_count > 0 {
            return Err(HubError::GraphNodeInUse {
                id: node_id.to_string(),
            });
        }
        for edge in repo::list_edges(tx, project_id, kind)? {
            if edge.source_id == node_id || edge.target_id == node_id {
                repo::delete_edge(tx, edge.id)?;
            }
        }
        repo::delete_node(tx, node_id)?;
        audit::append(
            tx,
            AuditEntry {
                actor_type: actor.kind.audit_type(),
                actor_id: actor.id_str().map(str::to_string),
                ..AuditEntry::new(
                    now,
                    actor.kind.audit_type(),
                    "canvas.node_deleted",
                    "graph_node",
                )
                .entity_id(node_id.to_string())
                .project(project_id)
                .payload(json!({ "graph_kind": kind.as_str() }))
            },
        )?;
        Ok(())
    })?;
    publish_delta(
        hub,
        project_id,
        kind,
        "node_deleted",
        json!({ "node_id": node_id.to_string() }),
    );
    Ok(())
}

/// Persist drag-end positions for one or more nodes (pins them by default).
pub fn move_nodes_batch(
    hub: &Hub,
    project_id: ProjectId,
    kind: GraphKind,
    moves: &[Value],
    pin: bool,
    actor: &Actor,
) -> HubResult<Vec<Value>> {
    check_role_for_kind(hub, project_id, kind, actor)?;
    let now = hub.clock().now_ms();
    let nodes = hub.db().write(|tx| {
        let mut out = Vec::new();
        for item in moves {
            let raw = item
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| HubError::invalid_input("move needs node id"))?;
            let id: GraphNodeId = raw
                .parse()
                .map_err(|_| HubError::invalid_input("bad node id"))?;
            let node = repo::get_node(tx, id)?.ok_or_else(|| HubError::GraphNodeNotFound {
                id: raw.to_string(),
            })?;
            if node.project_id != project_id || node.graph_kind != kind {
                return Err(HubError::invalid_input("node belongs to another graph"));
            }
            let x = item
                .get("x")
                .and_then(Value::as_f64)
                .unwrap_or(node.x.unwrap_or(0.0));
            let y = item
                .get("y")
                .and_then(Value::as_f64)
                .unwrap_or(node.y.unwrap_or(0.0));
            let w = item
                .get("w")
                .and_then(Value::as_f64)
                .unwrap_or(node.w.unwrap_or(240.0));
            let h = item
                .get("h")
                .and_then(Value::as_f64)
                .unwrap_or(node.h.unwrap_or(110.0));
            let pinned = item.get("pinned").and_then(Value::as_bool).unwrap_or(pin);
            repo::update_node_layout(tx, id, repo::Layout { x, y, w, h }, now)?;
            let patch = NodePatch {
                pinned: Some(pinned),
                updated_by: Some(actor_label(actor)),
                ..Default::default()
            };
            let updated = repo::update_node_patch(tx, id, &patch, now)?;
            out.push(updated);
        }
        audit::append(
            tx,
            AuditEntry {
                actor_type: actor.kind.audit_type(),
                actor_id: actor.id_str().map(str::to_string),
                ..AuditEntry::new(
                    now,
                    actor.kind.audit_type(),
                    "graph.layout_saved",
                    "project",
                )
                .entity_id(project_id.to_string())
                .project(project_id)
                .payload(json!({ "graph_kind": kind.as_str(), "count": out.len() }))
            },
        )?;
        Ok(out)
    })?;
    publish_delta(
        hub,
        project_id,
        kind,
        "layout_saved",
        json!({ "nodes": nodes.iter().map(|n| drift::node_json(n.clone())).collect::<Vec<_>>() }),
    );
    Ok(nodes
        .iter()
        .map(|node| drift::node_json(node.clone()))
        .collect())
}

pub fn unpin_node(
    hub: &Hub,
    project_id: ProjectId,
    kind: GraphKind,
    node_id: GraphNodeId,
    actor: &Actor,
) -> HubResult<Value> {
    check_role_for_kind(hub, project_id, kind, actor)?;
    let now = hub.clock().now_ms();
    let node = hub.db().write(|tx| {
        let current = repo::get_node(tx, node_id)?.ok_or_else(|| HubError::GraphNodeNotFound {
            id: node_id.to_string(),
        })?;
        if current.project_id != project_id || current.graph_kind != kind {
            return Err(HubError::invalid_input("node belongs to another graph"));
        }
        let patch = NodePatch {
            pinned: Some(false),
            updated_by: Some(actor_label(actor)),
            ..Default::default()
        };
        let updated = repo::update_node_patch(tx, node_id, &patch, now)?;
        audit::append(
            tx,
            AuditEntry {
                actor_type: actor.kind.audit_type(),
                actor_id: actor.id_str().map(str::to_string),
                ..AuditEntry::new(
                    now,
                    actor.kind.audit_type(),
                    "canvas.node_unpinned",
                    "graph_node",
                )
                .entity_id(node_id.to_string())
                .project(project_id)
            },
        )?;
        Ok(updated)
    })?;
    publish_delta(
        hub,
        project_id,
        kind,
        "node_unpinned",
        json!({ "node": drift::node_json(node.clone()) }),
    );
    Ok(drift::node_json(node))
}

pub fn upsert_edge_json(
    hub: &Hub,
    project_id: ProjectId,
    kind: GraphKind,
    item: &Value,
    actor: &Actor,
) -> HubResult<Value> {
    check_role_for_kind(hub, project_id, kind, actor)?;
    check_live_paths(hub, project_id, kind, item)?;
    let existing_id = item
        .get("id")
        .and_then(Value::as_str)
        .map(|raw| {
            raw.parse::<GraphEdgeId>()
                .map_err(|_| HubError::invalid_input("bad edge id"))
        })
        .transpose()?;
    let now = hub.clock().now_ms();
    let edge = hub.db().write(|tx| {
        let edge = if let Some(id) = existing_id {
            let current = repo::get_edge(tx, id)?
                .ok_or_else(|| HubError::GraphEdgeNotFound { id: id.to_string() })?;
            if current.project_id != project_id || current.graph_kind != kind {
                return Err(HubError::invalid_input("edge belongs to another graph"));
            }
            let patch = edge_patch_from_item(item);
            repo::update_edge_patch(tx, id, &patch, now)?
        } else {
            let source_raw = item
                .get("source_id")
                .and_then(Value::as_str)
                .ok_or_else(|| HubError::invalid_input("edge needs source_id"))?;
            let target_raw = item
                .get("target_id")
                .and_then(Value::as_str)
                .ok_or_else(|| HubError::invalid_input("edge needs target_id"))?;
            let source_id: GraphNodeId = source_raw
                .parse()
                .map_err(|_| HubError::invalid_input("bad source id"))?;
            let target_id: GraphNodeId = target_raw
                .parse()
                .map_err(|_| HubError::invalid_input("bad target id"))?;
            let source =
                repo::get_node(tx, source_id)?.ok_or_else(|| HubError::GraphNodeNotFound {
                    id: source_raw.to_string(),
                })?;
            let target =
                repo::get_node(tx, target_id)?.ok_or_else(|| HubError::GraphNodeNotFound {
                    id: target_raw.to_string(),
                })?;
            if source.project_id != project_id
                || target.project_id != project_id
                || source.graph_kind != kind
                || target.graph_kind != kind
            {
                return Err(HubError::invalid_input(
                    "edge endpoints must belong to same graph",
                ));
            }
            let edge_type = item
                .get("edge_type")
                .and_then(Value::as_str)
                .unwrap_or("depends_on")
                .to_string();
            let input = NewCanvasEdge {
                project_id,
                graph_kind: kind,
                source_id,
                target_id,
                edge_type,
                metadata_json: item
                    .get("metadata_json")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                label: item
                    .get("label")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                direction: item
                    .get("direction")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                source_port: item
                    .get("source_port")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                target_port: item
                    .get("target_port")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                waypoints_json: item.get("waypoints_json").and_then(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .or_else(|| serde_json::to_string(v).ok())
                }),
                drift_status: item
                    .get("drift_status")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                blueprint_edge_id: item
                    .get("blueprint_edge_id")
                    .and_then(Value::as_str)
                    .map(|raw| {
                        raw.parse::<GraphEdgeId>()
                            .map_err(|_| HubError::invalid_input("bad blueprint_edge_id"))
                    })
                    .transpose()?,
                evidence_paths_json: item.get("evidence_paths_json").and_then(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .or_else(|| serde_json::to_string(v).ok())
                }),
                updated_by: Some(actor_label(actor)),
            };
            repo::insert_canvas_edge(tx, input, now)?
        };
        audit::append(
            tx,
            AuditEntry {
                actor_type: actor.kind.audit_type(),
                actor_id: actor.id_str().map(str::to_string),
                ..AuditEntry::new(
                    now,
                    actor.kind.audit_type(),
                    "canvas.edge_upserted",
                    "graph_edge",
                )
                .entity_id(edge.id.to_string())
                .project(project_id)
                .payload(json!({ "graph_kind": kind.as_str(), "edge_type": edge.edge_type }))
            },
        )?;
        Ok(edge)
    })?;
    publish_delta(
        hub,
        project_id,
        kind,
        "edge_upserted",
        json!({ "edge": drift::edge_json(edge.clone()) }),
    );
    if kind == GraphKind::Live {
        let outcome = drift::run_drift_check(hub, project_id, None)?;
        if !outcome.violations.is_empty() {
            return Err(HubError::ArchitectureDrift {
                message: outcome.violations[0].message.clone(),
                violations: outcome
                    .violations
                    .into_iter()
                    .map(|v| serde_json::to_value(v).unwrap_or(Value::Null))
                    .collect(),
            });
        }
    }
    Ok(json!({ "edge": drift::edge_json(edge) }))
}

pub fn delete_edge_service(
    hub: &Hub,
    project_id: ProjectId,
    kind: GraphKind,
    edge_id: GraphEdgeId,
    actor: &Actor,
) -> HubResult<()> {
    check_role_for_kind(hub, project_id, kind, actor)?;
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        let edge = repo::get_edge(tx, edge_id)?.ok_or_else(|| HubError::GraphEdgeNotFound {
            id: edge_id.to_string(),
        })?;
        if edge.project_id != project_id || edge.graph_kind != kind {
            return Err(HubError::invalid_input("edge belongs to another graph"));
        }
        repo::delete_edge(tx, edge_id)?;
        tx.execute(
            "UPDATE graph_drift_violations SET status = 'fixed', resolved_by = ?2, resolved_at = ?3
             WHERE project_id = ?1 AND live_edge_id = ?4 AND status = 'open'",
            params![
                project_id.to_string(),
                actor_label(actor),
                now,
                edge_id.to_string()
            ],
        )?;
        audit::append(
            tx,
            AuditEntry {
                actor_type: actor.kind.audit_type(),
                actor_id: actor.id_str().map(str::to_string),
                ..AuditEntry::new(
                    now,
                    actor.kind.audit_type(),
                    "canvas.edge_deleted",
                    "graph_edge",
                )
                .entity_id(edge_id.to_string())
                .project(project_id)
                .payload(json!({ "graph_kind": kind.as_str() }))
            },
        )?;
        Ok(())
    })?;
    publish_delta(
        hub,
        project_id,
        kind,
        "edge_deleted",
        json!({ "edge_id": edge_id.to_string() }),
    );
    Ok(())
}

pub fn set_edge_waypoints(
    hub: &Hub,
    project_id: ProjectId,
    kind: GraphKind,
    edge_id: GraphEdgeId,
    waypoints: Option<&Value>,
    actor: &Actor,
) -> HubResult<Value> {
    check_role_for_kind(hub, project_id, kind, actor)?;
    let raw = match waypoints {
        Some(Value::Null) | None => None,
        Some(value) => {
            let points = value
                .as_array()
                .ok_or_else(|| HubError::invalid_input("waypoints must be an array of {x,y}"))?;
            for point in points {
                if point.get("x").and_then(Value::as_f64).is_none()
                    || point.get("y").and_then(Value::as_f64).is_none()
                {
                    return Err(HubError::invalid_input("waypoint needs numeric x and y"));
                }
            }
            Some(serde_json::to_string(value).map_err(|e| HubError::internal(e.to_string()))?)
        }
    };
    let now = hub.clock().now_ms();
    let edge = hub.db().write(|tx| {
        let current = repo::get_edge(tx, edge_id)?.ok_or_else(|| HubError::GraphEdgeNotFound {
            id: edge_id.to_string(),
        })?;
        if current.project_id != project_id || current.graph_kind != kind {
            return Err(HubError::invalid_input("edge belongs to another graph"));
        }
        let patch = EdgePatch {
            waypoints_json: Some(raw),
            updated_by: Some(actor_label(actor)),
            ..Default::default()
        };
        let updated = repo::update_edge_patch(tx, edge_id, &patch, now)?;
        audit::append(
            tx,
            AuditEntry {
                actor_type: actor.kind.audit_type(),
                actor_id: actor.id_str().map(str::to_string),
                ..AuditEntry::new(
                    now,
                    actor.kind.audit_type(),
                    "canvas.edge_waypoints_saved",
                    "graph_edge",
                )
                .entity_id(edge_id.to_string())
                .project(project_id)
            },
        )?;
        Ok(updated)
    })?;
    publish_delta(
        hub,
        project_id,
        kind,
        "waypoints_saved",
        json!({ "edge": drift::edge_json(edge.clone()) }),
    );
    Ok(json!({ "edge": drift::edge_json(edge) }))
}

/// Deterministic lane auto-layout. Pinned nodes never move.
pub fn auto_layout(
    hub: &Hub,
    project_id: ProjectId,
    kind: GraphKind,
    respect_pins: bool,
    actor: &Actor,
) -> HubResult<Vec<Value>> {
    check_role_for_kind(hub, project_id, kind, actor)?;
    let lanes = [
        "client", "edge", "api", "service", "worker", "data", "external",
    ];
    let now = hub.clock().now_ms();
    let nodes = hub.db().write(|tx| {
        let all = repo::list_nodes(tx, project_id, kind)?;
        let mut by_lane: HashMap<String, Vec<GraphNode>> = HashMap::new();
        for node in &all {
            let lane = node.lane.clone().unwrap_or_else(|| "service".into());
            by_lane.entry(lane).or_default().push(node.clone());
        }
        let mut updated_nodes = Vec::new();
        for node in all {
            if node.pinned && respect_pins {
                continue;
            }
            let lane = node.lane.clone().unwrap_or_else(|| "service".into());
            let lane_index = lanes.iter().position(|l| *l == lane).unwrap_or(3) as f64;
            let siblings = by_lane.get(&lane).cloned().unwrap_or_default();
            let index = siblings
                .iter()
                .position(|candidate| candidate.id == node.id)
                .unwrap_or(0) as f64;
            let zoom = node.zoom_level.clamp(0, 3) as f64;
            let x = 120.0 + lane_index * (380.0 + zoom * 24.0);
            let y = 140.0 + index * (130.0 + zoom * 18.0) + zoom * 40.0;
            let w = node.w.unwrap_or(240.0 + zoom * 40.0);
            let h = node.h.unwrap_or(110.0 + zoom * 20.0);
            repo::update_node_layout(tx, node.id, repo::Layout { x, y, w, h }, now)?;
            let patch = NodePatch {
                x: Some(x),
                y: Some(y),
                w: Some(w),
                h: Some(h),
                updated_by: Some(actor_label(actor)),
                ..Default::default()
            };
            updated_nodes.push(repo::update_node_patch(tx, node.id, &patch, now)?);
        }
        audit::append(
            tx,
            AuditEntry {
                actor_type: actor.kind.audit_type(),
                actor_id: actor.id_str().map(str::to_string),
                ..AuditEntry::new(now, actor.kind.audit_type(), "graph.layout_saved", "project")
                    .entity_id(project_id.to_string())
                    .project(project_id)
                    .payload(json!({ "graph_kind": kind.as_str(), "auto": true, "moved": updated_nodes.len() }))
            },
        )?;
        Ok(updated_nodes)
    })?;
    let values: Vec<Value> = nodes.iter().map(|n| drift::node_json(n.clone())).collect();
    publish_delta(
        hub,
        project_id,
        kind,
        "layout_saved",
        json!({ "nodes": values }),
    );
    hub.events().publish(
        HubEvent::new(
            now,
            "graph.layout_saved",
            EntityRef::new("project", project_id.to_string()),
            json!({ "graph_kind": kind.as_str() }),
        )
        .project(project_id.to_string()),
    );
    Ok(values)
}

pub fn load_scene(hub: &Hub, project_id: ProjectId, kind: GraphKind) -> HubResult<GraphScene> {
    let project = crate::project::get(hub, project_id)?;
    let (locked, plan_version_id) = plan_lock_state(hub, project_id)?;
    let (nodes, edges, violations, unmapped_count) = hub.db().read(|conn| {
        let nodes = repo::list_nodes(conn, project_id, kind)?;
        let edges = repo::list_edges(conn, project_id, kind)?;
        let violations = if kind == GraphKind::Live {
            drift::list_violations(conn, project_id)?
        } else {
            vec![]
        };
        let unmapped_count: i64 = conn.query_row(
            "SELECT count(*) FROM graph_nodes WHERE project_id = ?1 AND graph_kind = 'live'
               AND zoom_level = 2 AND mapped_state = 'unmapped'",
            params![project_id.to_string()],
            |row| row.get(0),
        )?;
        Ok((nodes, edges, violations, unmapped_count as usize))
    })?;
    let _ = project;
    Ok(GraphScene {
        project_id: project_id.to_string(),
        graph_kind: kind.as_str().to_string(),
        nodes: nodes.into_iter().map(drift::node_json).collect(),
        edges: edges.into_iter().map(drift::edge_json).collect(),
        violations: violations.into_iter().map(Into::into).collect(),
        unmapped_count,
        plan_locked: locked,
        plan_version_id,
    })
}

pub fn check_graph_drift(hub: &Hub, project_id: ProjectId) -> HubResult<Value> {
    let outcome = drift::run_drift_check(hub, project_id, None)?;
    let (unmapped, paths) = hub.db().read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT label, path FROM graph_nodes WHERE project_id = ?1 AND graph_kind = 'live'
               AND zoom_level = 2 AND mapped_state = 'unmapped' ORDER BY path, label",
        )?;
        let rows = stmt
            .query_map(params![project_id.to_string()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let paths: Vec<String> = rows
            .into_iter()
            .map(|(label, path)| path.unwrap_or(label))
            .collect();
        Ok((paths.len(), paths))
    })?;
    Ok(json!({
        "violations": outcome.violations,
        "unmapped_count": unmapped,
        "unmapped_paths": paths,
    }))
}

/// Return live Z2 merged files that still need a Leader mapping.
pub fn get_unmapped(
    hub: &Hub,
    project_id: ProjectId,
    phase_id: Option<&str>,
) -> HubResult<Vec<Value>> {
    let nodes = hub.db().read(|conn| {
        let nodes = repo::list_nodes(conn, project_id, GraphKind::Live)?;
        Ok(nodes)
    })?;
    Ok(nodes
        .into_iter()
        .filter(|node| {
            node.zoom_level == 2
                && node.mapped_state == "unmapped"
                && phase_id.is_none_or(|phase| node.phase_id.as_deref() == Some(phase))
        })
        .map(drift::node_json)
        .collect())
}

/// Validate an entire live-map batch against real files before any write.
pub fn sync_live_map(
    hub: &Hub,
    project_id: ProjectId,
    batch: &Value,
    actor: &Actor,
) -> HubResult<Value> {
    if actor.tier != Some(Tier::Leader) && !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "canvas_sync_live_map".into(),
            actor: actor.kind.as_str().to_string(),
        });
    }
    // Anti-fake path check: validate every live path before opening the write.
    if let Some(nodes) = batch.get("nodes").and_then(Value::as_array) {
        for item in nodes {
            check_live_paths(hub, project_id, GraphKind::Live, item)?;
        }
    }
    if let Some(edges) = batch.get("edges").and_then(Value::as_array) {
        for item in edges {
            check_live_paths(hub, project_id, GraphKind::Live, item)?;
        }
    }
    if let Some(map_files) = batch.get("map_files").and_then(Value::as_array) {
        for item in map_files {
            if let Some(path) = item.get("path").and_then(Value::as_str) {
                verify_path_exists(hub, project_id, path)?;
            }
        }
    }
    let now = hub.clock().now_ms();
    let mut changed = Vec::new();
    hub.db().write(|tx| {
        if let Some(nodes) = batch.get("nodes").and_then(Value::as_array) {
            for item in nodes {
                let existing_id = item
                    .get("id")
                    .and_then(Value::as_str)
                    .map(|raw| {
                        raw.parse::<GraphNodeId>()
                            .map_err(|_| HubError::invalid_input("bad node id"))
                    })
                    .transpose()?;
                if let Some(id) = existing_id
                    && repo::get_node(tx, id)?.is_some()
                {
                    let patch = node_patch_from_item(item);
                    if let Some(globs) = &patch.path_globs_json {
                        validate_path_globs(globs)?;
                    }
                    let updated = repo::update_node_patch(tx, id, &patch, now)?;
                    changed.push(json!({ "op": "node_updated", "id": updated.id.to_string() }));
                    continue;
                }
                let input = drift::new_node_from_json(
                    project_id,
                    GraphKind::Live,
                    item,
                    &actor_label(actor),
                )?;
                validate_path_globs(input.path_globs_json.as_deref().unwrap_or("[]"))?;
                let created = repo::insert_canvas_node(tx, input, now)?;
                changed.push(json!({ "op": "node_created", "id": created.id.to_string() }));
            }
        }
        if let Some(map_files) = batch.get("map_files").and_then(Value::as_array) {
            for item in map_files {
                let id_raw = item
                    .get("id")
                    .or_else(|| item.get("node_id"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| HubError::invalid_input("map_files entry needs node_id"))?;
                let id: GraphNodeId = id_raw
                    .parse()
                    .map_err(|_| HubError::invalid_input("bad node id"))?;
                let current =
                    repo::get_node(tx, id)?.ok_or_else(|| HubError::GraphNodeNotFound {
                        id: id_raw.to_string(),
                    })?;
                if current.project_id != project_id || current.graph_kind != GraphKind::Live {
                    return Err(HubError::invalid_input("node belongs to another graph"));
                }
                if let Some(parent_raw) = item.get("parent_id").and_then(Value::as_str) {
                    let parent_id: GraphNodeId = parent_raw
                        .parse()
                        .map_err(|_| HubError::invalid_input("bad parent_id"))?;
                    validate_parent(
                        tx,
                        project_id,
                        GraphKind::Live,
                        Some(parent_id),
                        current.zoom_level,
                    )?;
                }
                let mut patch = node_patch_from_item(item);
                patch.mapped_state = Some(
                    item.get("mapped_state")
                        .and_then(Value::as_str)
                        .unwrap_or("mapped")
                        .to_string(),
                );
                patch.updated_by = Some(actor_label(actor));
                let updated = repo::update_node_patch(tx, id, &patch, now)?;
                changed.push(json!({ "op": "file_mapped", "id": updated.id.to_string() }));
            }
        }
        if let Some(edges) = batch.get("edges").and_then(Value::as_array) {
            for item in edges {
                let existing_id = item
                    .get("id")
                    .and_then(Value::as_str)
                    .map(|raw| {
                        raw.parse::<GraphEdgeId>()
                            .map_err(|_| HubError::invalid_input("bad edge id"))
                    })
                    .transpose()?;
                if let Some(id) = existing_id
                    && let Some(_) = repo::get_edge(tx, id)?
                {
                    let patch = edge_patch_from_item(item);
                    let updated = repo::update_edge_patch(tx, id, &patch, now)?;
                    changed.push(json!({ "op": "edge_updated", "id": updated.id.to_string() }));
                    continue;
                }
                let source: GraphNodeId = item
                    .get("source_id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| HubError::invalid_input("edge needs source_id"))?
                    .parse()
                    .map_err(|_| HubError::invalid_input("bad source_id"))?;
                let target: GraphNodeId = item
                    .get("target_id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| HubError::invalid_input("edge needs target_id"))?
                    .parse()
                    .map_err(|_| HubError::invalid_input("bad target_id"))?;
                let edge = repo::insert_canvas_edge(
                    tx,
                    NewCanvasEdge {
                        project_id,
                        graph_kind: GraphKind::Live,
                        source_id: source,
                        target_id: target,
                        edge_type: item
                            .get("edge_type")
                            .and_then(Value::as_str)
                            .unwrap_or("calls")
                            .to_string(),
                        metadata_json: item
                            .get("metadata_json")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        label: item
                            .get("label")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        direction: item
                            .get("direction")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        source_port: item
                            .get("source_port")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        target_port: item
                            .get("target_port")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        waypoints_json: None,
                        drift_status: Some("ok".into()),
                        blueprint_edge_id: None,
                        evidence_paths_json: item.get("evidence_paths_json").and_then(|v| {
                            v.as_str()
                                .map(str::to_string)
                                .or_else(|| serde_json::to_string(v).ok())
                        }),
                        updated_by: Some(actor_label(actor)),
                    },
                    now,
                )?;
                changed.push(json!({ "op": "edge_created", "id": edge.id.to_string() }));
            }
        }
        if let Some(remove_edges) = batch.get("remove_edges").and_then(Value::as_array) {
            for raw in remove_edges {
                if let Some(raw) = raw
                    .as_str()
                    .or_else(|| raw.get("id").and_then(Value::as_str))
                    && let Ok(id) = raw.parse::<GraphEdgeId>()
                {
                    let _ = repo::delete_edge(tx, id);
                    changed.push(json!({ "op": "edge_removed", "id": raw }));
                }
            }
        }
        audit::append(
            tx,
            AuditEntry {
                actor_type: actor.kind.audit_type(),
                actor_id: actor.id_str().map(str::to_string),
                ..AuditEntry::new(
                    now,
                    actor.kind.audit_type(),
                    "graph.live_map_synced",
                    "project",
                )
                .entity_id(project_id.to_string())
                .project(project_id)
                .payload(json!({ "changes": changed }))
            },
        )?;
        Ok(())
    })?;
    publish_delta(
        hub,
        project_id,
        GraphKind::Live,
        "live_map_synced",
        json!({ "changes": changed }),
    );
    let outcome = drift::run_drift_check(hub, project_id, None)?;
    if !outcome.violations.is_empty() {
        return Err(HubError::ArchitectureDrift {
            message: outcome.violations[0].message.clone(),
            violations: outcome
                .violations
                .into_iter()
                .map(|v| serde_json::to_value(v).unwrap_or(Value::Null))
                .collect(),
        });
    }
    Ok(json!({
        "changes": changed,
        "unmapped": get_unmapped(hub, project_id, None)?.len(),
    }))
}

pub fn search_icons_json(
    hub: &Hub,
    query: &str,
    category: Option<&str>,
    limit: Option<i64>,
) -> HubResult<Vec<super::icons::IconEntry>> {
    super::icons::search_icons(hub, query, category, limit.unwrap_or(40) as usize)
}

pub fn fetch_icon_json(hub: &Hub, library: &str, name: &str) -> HubResult<super::icons::IconEntry> {
    super::icons::fetch_icon(hub, library, name)
}

pub fn upload_icon_json(
    hub: &Hub,
    name: &str,
    svg_text: &str,
    actor: &Actor,
) -> HubResult<super::icons::IconEntry> {
    super::icons::upload_custom_icon(hub, name, svg_text, actor)
}

pub fn trace_path_json(
    hub: &Hub,
    project_id: ProjectId,
    kind: GraphKind,
    start: GraphNodeId,
    direction: &str,
    max_depth: Option<i64>,
) -> HubResult<Value> {
    super::analyze::trace_json(hub, project_id, kind, start, direction, max_depth)
}

pub fn latest_snapshot(hub: &Hub, project_id: ProjectId) -> HubResult<Option<Value>> {
    hub.db().read(|conn| {
        use rusqlite::OptionalExtension;
        let row = conn
            .query_row(
                "SELECT id, plan_version_id, checksum_sha256, locked_by, locked_at
                 FROM graph_snapshots WHERE project_id = ?1 ORDER BY locked_at DESC, id DESC LIMIT 1",
                params![project_id.to_string()],
                |row| {
                    Ok(json!({
                        "id": row.get::<_, String>(0)?,
                        "plan_version_id": row.get::<_, String>(1)?,
                        "checksum_sha256": row.get::<_, String>(2)?,
                        "locked_by": row.get::<_, String>(3)?,
                        "locked_at": row.get::<_, i64>(4)?,
                    }))
                },
            )
            .optional()?;
        Ok(row)
    })
}
