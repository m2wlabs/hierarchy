//! Interactive flow and path tracer: downstream/upstream BFS plus deterministic
//! graph diagnostics (Tarjan cycles, dead ends, orphans, unguarded entrypoints,
//! and high fan-in hotspots).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Hub;
use crate::error::{HubError, HubResult};
use crate::ids::{GraphNodeId, ProjectId};

use super::drift::node_json;
use super::repo::{self, GraphEdge, GraphKind, GraphNode};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceDiagnostic {
    pub kind: String,
    pub message: String,
    pub node_ids: Vec<String>,
    pub edge_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathTraceReport {
    pub start_node_id: String,
    pub direction: String,
    pub visited_node_ids: Vec<String>,
    pub hop_distance: BTreeMap<String, i64>,
    pub traversed_edge_ids: Vec<String>,
    pub diagnostics: Vec<TraceDiagnostic>,
}

const GUARD_LANE: &str = "edge";

fn is_guard(node: &GraphNode) -> bool {
    if node.lane.as_deref() == Some(GUARD_LANE) {
        return true;
    }
    let label = node.label.to_lowercase();
    let meta = node.metadata_json.to_lowercase();
    label.contains("auth")
        || label.contains("gateway")
        || meta.contains("\"auth\"")
        || meta.contains("\"gateway\"")
        || meta.contains("\"guard\"")
        || matches!(
            node.icon_name.as_deref(),
            Some("auth") | Some("oauth") | Some("waf") | Some("gateway") | Some("proxy")
        )
        || node.contract_kind.as_deref() == Some("api_route") && label.contains("login")
}

/// Trace reachable nodes and edges from a start node. Callers can use this in
/// both blueprint draft mode and the live map.
pub fn trace_path(
    hub: &Hub,
    project_id: ProjectId,
    graph_kind: GraphKind,
    start_node_id: GraphNodeId,
    direction: &str,
    max_depth: Option<i64>,
) -> HubResult<PathTraceReport> {
    let direction = match direction.trim().to_lowercase().as_str() {
        "downstream" | "out" | "outgoing" => "downstream",
        "upstream" | "in" | "incoming" => "upstream",
        "both" | "all" => "both",
        other => {
            return Err(HubError::invalid_input(format!(
                "direction must be downstream, upstream or both (got '{other}')"
            )));
        }
    };
    let (nodes, edges) = hub.db().read(|conn| {
        Ok((
            repo::list_nodes(conn, project_id, graph_kind)?,
            repo::list_edges(conn, project_id, graph_kind)?,
        ))
    })?;
    if !nodes.iter().any(|node| node.id == start_node_id) {
        return Err(HubError::GraphNodeNotFound {
            id: start_node_id.to_string(),
        });
    }
    let node_ids: HashSet<GraphNodeId> = nodes.iter().map(|node| node.id).collect();
    let depth_limit = max_depth.unwrap_or(64).clamp(1, 256);
    let mut hop_distance: BTreeMap<String, i64> = BTreeMap::new();
    let mut visited_order = vec![start_node_id];
    hop_distance.insert(start_node_id.to_string(), 0);
    let mut queue = VecDeque::from([(start_node_id, 0i64)]);
    let mut traversed_edges: Vec<String> = Vec::new();
    let mut traversed_set: HashSet<String> = HashSet::new();
    while let Some((current, depth)) = queue.pop_front() {
        if depth >= depth_limit {
            continue;
        }
        for edge in &edges {
            let next = match direction {
                "downstream" if edge.source_id == current => Some((edge.target_id, &edge.id)),
                "upstream" if edge.target_id == current => Some((edge.source_id, &edge.id)),
                "both" if edge.source_id == current => Some((edge.target_id, &edge.id)),
                "both" if edge.target_id == current => Some((edge.source_id, &edge.id)),
                _ => None,
            };
            let Some((next_node, edge_id)) = next else {
                continue;
            };
            if !node_ids.contains(&next_node) {
                continue;
            }
            if traversed_set.insert(edge_id.to_string()) {
                traversed_edges.push(edge_id.to_string());
            }
            if let std::collections::btree_map::Entry::Vacant(entry) =
                hop_distance.entry(next_node.to_string())
            {
                entry.insert(depth + 1);
                visited_order.push(next_node);
                queue.push_back((next_node, depth + 1));
            }
        }
    }
    let diagnostics = analyze_graph(&nodes, &edges);
    Ok(PathTraceReport {
        start_node_id: start_node_id.to_string(),
        direction: direction.to_string(),
        visited_node_ids: visited_order.into_iter().map(|id| id.to_string()).collect(),
        hop_distance,
        traversed_edge_ids: traversed_edges,
        diagnostics,
    })
}

/// Deterministic structural diagnostics over a graph.
pub fn analyze_graph(nodes: &[GraphNode], edges: &[GraphEdge]) -> Vec<TraceDiagnostic> {
    let node_ids: HashSet<GraphNodeId> = nodes.iter().map(|node| node.id).collect();
    let edges: Vec<&GraphEdge> = edges
        .iter()
        .filter(|edge| node_ids.contains(&edge.source_id) && node_ids.contains(&edge.target_id))
        .collect();
    let mut out_degree: HashMap<GraphNodeId, usize> = HashMap::new();
    let mut in_degree: HashMap<GraphNodeId, usize> = HashMap::new();
    let mut out_adj: HashMap<GraphNodeId, Vec<GraphNodeId>> = HashMap::new();
    for edge in &edges {
        *out_degree.entry(edge.source_id).or_default() += 1;
        *in_degree.entry(edge.target_id).or_default() += 1;
        out_adj
            .entry(edge.source_id)
            .or_default()
            .push(edge.target_id);
    }
    let mut diagnostics = Vec::new();

    // Tarjan strongly connected components (iterative for deep graphs).
    for component in tarjan_scc(nodes, &out_adj) {
        let has_self_loop = component.len() == 1
            && edges
                .iter()
                .any(|edge| edge.source_id == component[0] && edge.target_id == component[0]);
        if component.len() > 1 || has_self_loop {
            let set: HashSet<GraphNodeId> = component.iter().copied().collect();
            let cycle_edges: Vec<String> = edges
                .iter()
                .filter(|edge| set.contains(&edge.source_id) && set.contains(&edge.target_id))
                .map(|edge| edge.id.to_string())
                .collect();
            diagnostics.push(TraceDiagnostic {
                kind: "cycle".into(),
                message: format!("cycle across {} nodes", component.len()),
                node_ids: component.iter().map(|id| id.to_string()).collect(),
                edge_ids: cycle_edges,
            });
        }
    }

    for node in nodes {
        let incoming = in_degree.get(&node.id).copied().unwrap_or(0);
        let outgoing = out_degree.get(&node.id).copied().unwrap_or(0);
        if incoming == 0 && outgoing == 0 {
            diagnostics.push(TraceDiagnostic {
                kind: "orphan".into(),
                message: format!("{} has no connections", node.label),
                node_ids: vec![node.id.to_string()],
                edge_ids: vec![],
            });
        } else if outgoing == 0
            && matches!(
                node.lane.as_deref(),
                Some("client") | Some("edge") | Some("api") | Some("service") | Some("worker")
            )
        {
            let has_outgoing = out_adj
                .get(&node.id)
                .is_some_and(|targets| !targets.is_empty());
            if !has_outgoing {
                diagnostics.push(TraceDiagnostic {
                    kind: "dead_end".into(),
                    message: format!("{} has no downstream target", node.label),
                    node_ids: vec![node.id.to_string()],
                    edge_ids: vec![],
                });
            }
        }
        if incoming >= 5 {
            diagnostics.push(TraceDiagnostic {
                kind: "hotspot".into(),
                message: format!("{} has {} incoming edges", node.label, incoming),
                node_ids: vec![node.id.to_string()],
                edge_ids: edges
                    .iter()
                    .filter(|edge| edge.target_id == node.id)
                    .map(|edge| edge.id.to_string())
                    .collect(),
            });
        }
    }

    // Unguarded entrypoints: client/external -> data/service without an auth,
    // gateway or edge node on the path.
    for start in nodes
        .iter()
        .filter(|node| matches!(node.lane.as_deref(), Some("client") | Some("external")))
    {
        let mut queue = VecDeque::from([(start.id, is_guard(start))]);
        let mut seen: HashSet<(GraphNodeId, bool)> = HashSet::new();
        let mut flagged: HashSet<GraphNodeId> = HashSet::new();
        let mut path_edges: Vec<String> = Vec::new();
        while let Some((current, guarded)) = queue.pop_front() {
            if !seen.insert((current, guarded)) {
                continue;
            }
            for edge in &edges {
                if edge.source_id != current {
                    continue;
                }
                let target = edge.target_id;
                let Some(target_node) = nodes.iter().find(|node| node.id == target) else {
                    continue;
                };
                let next_guarded = guarded || is_guard(target_node);
                let is_sink = matches!(target_node.lane.as_deref(), Some("data") | Some("service"));
                if is_sink && !next_guarded && flagged.insert(target) {
                    path_edges.push(edge.id.to_string());
                    diagnostics.push(TraceDiagnostic {
                        kind: "unguarded_entrypoint".into(),
                        message: format!(
                            "{} can reach {} without an auth, gateway or edge node",
                            start.label, target_node.label
                        ),
                        node_ids: vec![start.id.to_string(), target.to_string()],
                        edge_ids: vec![edge.id.to_string()],
                    });
                }
                if !seen.contains(&(target, next_guarded)) {
                    queue.push_back((target, next_guarded));
                }
            }
        }
        let _ = path_edges;
    }

    diagnostics.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| a.node_ids.cmp(&b.node_ids))
            .then_with(|| a.message.cmp(&b.message))
    });
    diagnostics
}

fn tarjan_scc(
    nodes: &[GraphNode],
    out_adj: &HashMap<GraphNodeId, Vec<GraphNodeId>>,
) -> Vec<Vec<GraphNodeId>> {
    let mut index = 0i64;
    let mut indices: HashMap<GraphNodeId, i64> = HashMap::new();
    let mut lowlink: HashMap<GraphNodeId, i64> = HashMap::new();
    let mut stack: Vec<GraphNodeId> = Vec::new();
    let mut on_stack: HashSet<GraphNodeId> = HashSet::new();
    let mut components = Vec::new();
    for node in nodes {
        if !indices.contains_key(&node.id) {
            strongconnect(
                node.id,
                out_adj,
                &mut index,
                &mut indices,
                &mut lowlink,
                &mut stack,
                &mut on_stack,
                &mut components,
            );
        }
    }
    components
}

#[allow(clippy::too_many_arguments)]
fn strongconnect(
    v: GraphNodeId,
    out_adj: &HashMap<GraphNodeId, Vec<GraphNodeId>>,
    index: &mut i64,
    indices: &mut HashMap<GraphNodeId, i64>,
    lowlink: &mut HashMap<GraphNodeId, i64>,
    stack: &mut Vec<GraphNodeId>,
    on_stack: &mut HashSet<GraphNodeId>,
    components: &mut Vec<Vec<GraphNodeId>>,
) {
    indices.insert(v, *index);
    lowlink.insert(v, *index);
    *index += 1;
    stack.push(v);
    on_stack.insert(v);
    if let Some(neighbors) = out_adj.get(&v) {
        for &w in neighbors {
            if !indices.contains_key(&w) {
                strongconnect(
                    w, out_adj, index, indices, lowlink, stack, on_stack, components,
                );
                let low_v = lowlink[&v];
                let low_w = lowlink[&w];
                lowlink.insert(v, low_v.min(low_w));
            } else if on_stack.contains(&w) {
                let low_v = lowlink[&v];
                let idx_w = indices[&w];
                lowlink.insert(v, low_v.min(idx_w));
            }
        }
    }
    if lowlink[&v] == indices[&v] {
        let mut component = Vec::new();
        while let Some(w) = stack.pop() {
            on_stack.remove(&w);
            component.push(w);
            if w == v {
                break;
            }
        }
        components.push(component);
    }
}

pub fn report_json(report: &PathTraceReport) -> Value {
    json!(report)
}

pub fn trace_json(
    hub: &Hub,
    project_id: ProjectId,
    graph_kind: GraphKind,
    start: GraphNodeId,
    direction: &str,
    max_depth: Option<i64>,
) -> HubResult<Value> {
    let report = trace_path(hub, project_id, graph_kind, start, direction, max_depth)?;
    let nodes = hub
        .db()
        .read(|conn| repo::list_nodes(conn, project_id, graph_kind))?;
    let by_id: HashMap<GraphNodeId, GraphNode> = nodes.into_iter().map(|n| (n.id, n)).collect();
    let visited_nodes: Vec<Value> = report
        .visited_node_ids
        .iter()
        .filter_map(|raw| raw.parse::<GraphNodeId>().ok())
        .filter_map(|id| by_id.get(&id).cloned())
        .map(node_json)
        .collect();
    Ok(json!({
        "start_node_id": report.start_node_id,
        "direction": report.direction,
        "visited_node_ids": report.visited_node_ids,
        "hop_distance": report.hop_distance,
        "traversed_edge_ids": report.traversed_edge_ids,
        "diagnostics": report.diagnostics,
        "visited_nodes": visited_nodes,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::repo::{GraphKind, GraphNode};

    fn node(id: GraphNodeId, label: &str, lane: &str) -> GraphNode {
        GraphNode {
            id,
            project_id: ProjectId::new(),
            graph_kind: GraphKind::Blueprint,
            node_type: "system".into(),
            label: label.into(),
            parent_id: None,
            path: None,
            plan_task_id: None,
            x: None,
            y: None,
            w: None,
            h: None,
            status: None,
            metadata_json: "{}".into(),
            created_at: 0,
            updated_at: 0,
            zoom_level: 0,
            lane: Some(lane.into()),
            icon_library: None,
            icon_name: None,
            icon_palette: false,
            pinned: false,
            mapped_state: "mapped".into(),
            blueprint_node_id: None,
            path_globs_json: "[]".into(),
            contract_kind: None,
            agent_id: None,
            phase_id: None,
            updated_by: "test".into(),
        }
    }

    fn edge(from: GraphNodeId, to: GraphNodeId) -> GraphEdge {
        GraphEdge {
            id: crate::ids::GraphEdgeId::new(),
            project_id: ProjectId::new(),
            graph_kind: GraphKind::Blueprint,
            source_id: from,
            target_id: to,
            edge_type: "calls".into(),
            metadata_json: "{}".into(),
            created_at: 0,
            label: None,
            direction: "uni".into(),
            source_port: "E".into(),
            target_port: "W".into(),
            waypoints_json: None,
            drift_status: "ok".into(),
            blueprint_edge_id: None,
            evidence_paths_json: "[]".into(),
            updated_by: "test".into(),
        }
    }

    #[test]
    fn detects_cycles_dead_ends_orphans_unguarded_and_hotspots() {
        let client = node(GraphNodeId::new(), "Browser", "client");
        let api = node(GraphNodeId::new(), "Orders API", "api");
        let db = node(GraphNodeId::new(), "Orders DB", "data");
        let dead = node(GraphNodeId::new(), "Stuck Worker", "worker");
        let orphan = node(GraphNodeId::new(), "Lonely", "service");
        let nodes = vec![
            client.clone(),
            api.clone(),
            db.clone(),
            dead.clone(),
            orphan.clone(),
        ];
        let mut edges = vec![
            edge(client.id, api.id),
            edge(api.id, db.id),
            edge(api.id, api.id),
            edge(api.id, dead.id),
        ];
        for _ in 0..5 {
            edges.push(edge(db.id, api.id));
        }
        let diags = analyze_graph(&nodes, &edges);
        let kinds: HashSet<&str> = diags.iter().map(|d| d.kind.as_str()).collect();
        assert!(kinds.contains("cycle"), "{diags:?}");
        assert!(kinds.contains("orphan"), "{diags:?}");
        assert!(kinds.contains("dead_end"), "{diags:?}");
        assert!(kinds.contains("unguarded_entrypoint"), "{diags:?}");
        assert!(kinds.contains("hotspot"), "{diags:?}");
    }

    #[test]
    fn guarded_path_is_not_flagged_as_unguarded() {
        let client = node(GraphNodeId::new(), "Browser", "client");
        let gateway = node(GraphNodeId::new(), "Auth Gateway", "edge");
        let db = node(GraphNodeId::new(), "Orders DB", "data");
        let nodes = vec![client.clone(), gateway.clone(), db.clone()];
        let edges = vec![edge(client.id, gateway.id), edge(gateway.id, db.id)];
        let diags = analyze_graph(&nodes, &edges);
        assert!(!diags.iter().any(|d| d.kind == "unguarded_entrypoint"));
    }
}
