//! Phase 4 Track C Tauri commands: WebGL2 System Canvas graph, layout, path
//! tracing, drift, change orders and architecture icons.

use std::collections::BTreeMap;
use std::sync::Arc;

use hierarchy_hub::Hub;
use hierarchy_hub::actor::Actor;
use hierarchy_hub::error::HubError;
use hierarchy_hub::graph::GraphKind;
use hierarchy_hub::graph::{analyze, drift, icons, service};
use hierarchy_hub::ids::{GraphEdgeId, GraphNodeId, ProjectId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;
use ts_rs::TS;

use super::hub_blocking;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct GraphNodeDto {
    pub id: String,
    pub project_id: String,
    pub graph_kind: String,
    pub node_type: String,
    pub label: String,
    pub parent_id: Option<String>,
    pub path: Option<String>,
    pub plan_task_id: Option<String>,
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
    pub blueprint_node_id: Option<String>,
    pub path_globs_json: String,
    pub contract_kind: Option<String>,
    pub agent_id: Option<String>,
    pub phase_id: Option<String>,
    pub updated_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct GraphEdgeDto {
    pub id: String,
    pub project_id: String,
    pub graph_kind: String,
    pub source_id: String,
    pub target_id: String,
    pub edge_type: String,
    pub metadata_json: String,
    pub created_at: i64,
    pub label: Option<String>,
    pub direction: String,
    pub source_port: String,
    pub target_port: String,
    pub waypoints_json: Option<String>,
    pub drift_status: String,
    pub blueprint_edge_id: Option<String>,
    pub evidence_paths_json: String,
    pub updated_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct GraphViolationDto {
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

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct GraphSceneDto {
    pub project_id: String,
    pub graph_kind: String,
    pub nodes: Vec<GraphNodeDto>,
    pub edges: Vec<GraphEdgeDto>,
    pub violations: Vec<GraphViolationDto>,
    pub unmapped_count: i64,
    pub plan_locked: bool,
    pub plan_version_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct TraceDiagnosticDto {
    pub kind: String,
    pub message: String,
    pub node_ids: Vec<String>,
    pub edge_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct PathTraceDto {
    pub start_node_id: String,
    pub direction: String,
    pub visited_node_ids: Vec<String>,
    pub hop_distance: BTreeMap<String, i64>,
    pub traversed_edge_ids: Vec<String>,
    pub diagnostics: Vec<TraceDiagnosticDto>,
    pub visited_nodes: Vec<GraphNodeDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct IconDto {
    pub library: String,
    pub name: String,
    pub palette: bool,
    pub category: Option<String>,
    pub svg_body: Option<String>,
    pub view_box: Option<String>,
    pub source: Option<String>,
}

impl From<icons::IconEntry> for IconDto {
    fn from(value: icons::IconEntry) -> Self {
        Self {
            library: value.library,
            name: value.name,
            palette: value.palette,
            category: value.category,
            svg_body: value.svg_body,
            view_box: value.view_box,
            source: value.source,
        }
    }
}

fn parse_project_id(raw: &str) -> Result<ProjectId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("project_id".into()),
        message: "not a valid project id".into(),
    })
}

fn parse_kind(raw: &str) -> Result<GraphKind, HubError> {
    raw.parse()
        .map_err(|message: String| HubError::InvalidInput {
            field: Some("graph_kind".into()),
            message,
        })
}

fn parse_node_id(raw: &str) -> Result<GraphNodeId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("node_id".into()),
        message: "not a valid node id".into(),
    })
}

fn parse_edge_id(raw: &str) -> Result<GraphEdgeId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("edge_id".into()),
        message: "not a valid edge id".into(),
    })
}

fn human_actor() -> Actor {
    Actor::human()
}

fn to_dto<T: for<'de> Deserialize<'de>>(value: Value) -> Result<T, HubError> {
    serde_json::from_value(value).map_err(|err| HubError::internal(err.to_string()))
}

#[tauri::command]
pub async fn canvas_graph_load(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    graph_kind: String,
) -> Result<GraphSceneDto, HubError> {
    let project = parse_project_id(&project_id)?;
    let kind = parse_kind(&graph_kind)?;
    hub_blocking(&state, move |hub| {
        let scene = service::load_scene(hub, project, kind)?;
        Ok(GraphSceneDto {
            project_id: scene.project_id,
            graph_kind: scene.graph_kind,
            nodes: scene
                .nodes
                .into_iter()
                .map(to_dto)
                .collect::<Result<Vec<GraphNodeDto>, _>>()?,
            edges: scene
                .edges
                .into_iter()
                .map(to_dto)
                .collect::<Result<Vec<GraphEdgeDto>, _>>()?,
            violations: scene
                .violations
                .into_iter()
                .map(|v| GraphViolationDto {
                    id: v.id,
                    project_id: v.project_id,
                    task_id: v.task_id,
                    kind: v.kind,
                    source_node_id: v.source_node_id,
                    target_node_id: v.target_node_id,
                    live_edge_id: v.live_edge_id,
                    message: v.message,
                    status: v.status,
                    resolved_by: v.resolved_by,
                    resolved_at: v.resolved_at,
                    created_at: v.created_at,
                })
                .collect(),
            unmapped_count: scene.unmapped_count as i64,
            plan_locked: scene.plan_locked,
            plan_version_id: scene.plan_version_id,
        })
    })
    .await
}

#[tauri::command]
pub async fn canvas_node_upsert(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    graph_kind: String,
    node: Value,
) -> Result<GraphNodeDto, HubError> {
    let project = parse_project_id(&project_id)?;
    let kind = parse_kind(&graph_kind)?;
    hub_blocking(&state, move |hub| {
        let result = service::upsert_node_json(hub, project, kind, &node, &human_actor())?;
        let value = result.get("node").cloned().unwrap_or(result);
        to_dto(value)
    })
    .await
}

#[tauri::command]
pub async fn canvas_node_delete(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    graph_kind: String,
    node_id: String,
) -> Result<(), HubError> {
    let project = parse_project_id(&project_id)?;
    let kind = parse_kind(&graph_kind)?;
    let node = parse_node_id(&node_id)?;
    hub_blocking(&state, move |hub| {
        service::delete_node_service(hub, project, kind, node, &human_actor())
    })
    .await
}

#[tauri::command]
pub async fn canvas_node_move_batch(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    graph_kind: String,
    moves: Vec<Value>,
    pin: Option<bool>,
) -> Result<Vec<GraphNodeDto>, HubError> {
    let project = parse_project_id(&project_id)?;
    let kind = parse_kind(&graph_kind)?;
    let pin = pin.unwrap_or(true);
    hub_blocking(&state, move |hub| {
        let nodes = service::move_nodes_batch(hub, project, kind, &moves, pin, &human_actor())?;
        nodes.into_iter().map(to_dto).collect()
    })
    .await
}

#[tauri::command]
pub async fn canvas_node_unpin(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    graph_kind: String,
    node_id: String,
) -> Result<GraphNodeDto, HubError> {
    let project = parse_project_id(&project_id)?;
    let kind = parse_kind(&graph_kind)?;
    let node = parse_node_id(&node_id)?;
    hub_blocking(&state, move |hub| {
        to_dto(service::unpin_node(
            hub,
            project,
            kind,
            node,
            &human_actor(),
        )?)
    })
    .await
}

#[tauri::command]
pub async fn canvas_edge_upsert(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    graph_kind: String,
    edge: Value,
) -> Result<GraphEdgeDto, HubError> {
    let project = parse_project_id(&project_id)?;
    let kind = parse_kind(&graph_kind)?;
    hub_blocking(&state, move |hub| {
        let result = service::upsert_edge_json(hub, project, kind, &edge, &human_actor())?;
        let value = result.get("edge").cloned().unwrap_or(result);
        to_dto(value)
    })
    .await
}

#[tauri::command]
pub async fn canvas_edge_delete(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    graph_kind: String,
    edge_id: String,
) -> Result<(), HubError> {
    let project = parse_project_id(&project_id)?;
    let kind = parse_kind(&graph_kind)?;
    let edge = parse_edge_id(&edge_id)?;
    hub_blocking(&state, move |hub| {
        service::delete_edge_service(hub, project, kind, edge, &human_actor())
    })
    .await
}

#[tauri::command]
pub async fn canvas_edge_set_waypoints(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    graph_kind: String,
    edge_id: String,
    waypoints: Option<Value>,
) -> Result<GraphEdgeDto, HubError> {
    let project = parse_project_id(&project_id)?;
    let kind = parse_kind(&graph_kind)?;
    let edge = parse_edge_id(&edge_id)?;
    hub_blocking(&state, move |hub| {
        let result = service::set_edge_waypoints(
            hub,
            project,
            kind,
            edge,
            waypoints.as_ref(),
            &human_actor(),
        )?;
        let value = result.get("edge").cloned().unwrap_or(result);
        to_dto(value)
    })
    .await
}

#[tauri::command]
pub async fn canvas_auto_layout(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    graph_kind: String,
    respect_pins: bool,
) -> Result<Vec<GraphNodeDto>, HubError> {
    let project = parse_project_id(&project_id)?;
    let kind = parse_kind(&graph_kind)?;
    hub_blocking(&state, move |hub| {
        let nodes = service::auto_layout(hub, project, kind, respect_pins, &human_actor())?;
        nodes.into_iter().map(to_dto).collect()
    })
    .await
}

#[tauri::command]
pub async fn canvas_path_trace(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    graph_kind: String,
    start_node_id: String,
    direction: String,
) -> Result<PathTraceDto, HubError> {
    let project = parse_project_id(&project_id)?;
    let kind = parse_kind(&graph_kind)?;
    let start = parse_node_id(&start_node_id)?;
    hub_blocking(&state, move |hub| {
        let report = analyze::trace_path(hub, project, kind, start, &direction, None)?;
        let mut visited_nodes = Vec::with_capacity(report.visited_node_ids.len());
        let nodes = hub
            .db()
            .read(|conn| hierarchy_hub::graph::repo::list_nodes(conn, project, kind))?;
        for raw in &report.visited_node_ids {
            let Some(node) = nodes.iter().find(|node| node.id.to_string() == *raw) else {
                continue;
            };
            let value = drift::node_json(node.clone());
            visited_nodes.push(to_dto(value)?);
        }
        Ok(PathTraceDto {
            start_node_id: report.start_node_id,
            direction: report.direction,
            visited_node_ids: report.visited_node_ids,
            hop_distance: report.hop_distance,
            traversed_edge_ids: report.traversed_edge_ids,
            diagnostics: report
                .diagnostics
                .into_iter()
                .map(|d| TraceDiagnosticDto {
                    kind: d.kind,
                    message: d.message,
                    node_ids: d.node_ids,
                    edge_ids: d.edge_ids,
                })
                .collect(),
            visited_nodes,
        })
    })
    .await
}

#[tauri::command]
pub async fn canvas_plan_lock_snapshot(
    state: State<'_, Arc<Hub>>,
    project_id: String,
) -> Result<String, HubError> {
    let project = parse_project_id(&project_id)?;
    hub_blocking(&state, move |hub| {
        drift::snapshot_for_current_plan(hub, project, "local-owner")
    })
    .await
}

#[tauri::command]
pub async fn canvas_change_order_propose(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    rationale: String,
    proposal: Value,
) -> Result<Value, HubError> {
    let project = parse_project_id(&project_id)?;
    hub_blocking(&state, move |hub| {
        drift::propose_change_order(hub, project, &rationale, proposal, &human_actor())
    })
    .await
}

#[tauri::command]
pub async fn canvas_change_order_apply(
    state: State<'_, Arc<Hub>>,
    proposal_id: String,
    approved: bool,
    reason: Option<String>,
) -> Result<Value, HubError> {
    hub_blocking(&state, move |hub| {
        drift::apply_change_order(
            hub,
            &proposal_id,
            approved,
            reason.as_deref(),
            &human_actor(),
        )
    })
    .await
}

#[tauri::command]
pub async fn canvas_icon_search(
    state: State<'_, Arc<Hub>>,
    query: String,
    category: Option<String>,
    allow_online: Option<bool>,
) -> Result<Vec<IconDto>, HubError> {
    let _ = allow_online;
    hub_blocking(&state, move |hub| {
        let entries = service::search_icons_json(hub, &query, category.as_deref(), Some(60))?;
        Ok(entries.into_iter().map(IconDto::from).collect())
    })
    .await
}

#[tauri::command]
pub async fn canvas_icon_fetch(
    state: State<'_, Arc<Hub>>,
    library: String,
    name: String,
) -> Result<IconDto, HubError> {
    hub_blocking(&state, move |hub| {
        Ok(IconDto::from(service::fetch_icon_json(
            hub, &library, &name,
        )?))
    })
    .await
}

#[tauri::command]
pub async fn canvas_icon_upload(
    state: State<'_, Arc<Hub>>,
    name: String,
    svg_text: String,
) -> Result<IconDto, HubError> {
    hub_blocking(&state, move |hub| {
        Ok(IconDto::from(service::upload_icon_json(
            hub,
            &name,
            &svg_text,
            &human_actor(),
        )?))
    })
    .await
}
