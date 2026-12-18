//! Always hard-block architectural drift: compare live edges against the
//! locked Architecture Plan and record every violation in the append-only
//! drift ledger until code is fixed or a human approves a Change Order.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::{GraphEdgeId, GraphNodeId, ProjectId, TaskId};

use sha2::Digest;

use super::ZoomLevel;
use super::repo::{
    self, EdgePatch, GraphEdge, GraphKind, GraphNode, NewCanvasEdge, NewCanvasNode, NodePatch,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriftViolation {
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

fn violation_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DriftViolation> {
    Ok(DriftViolation {
        id: row.get(0)?,
        project_id: row.get(1)?,
        task_id: row.get(2)?,
        kind: row.get(3)?,
        source_node_id: row.get(4)?,
        target_node_id: row.get(5)?,
        live_edge_id: row.get(6)?,
        message: row.get(7)?,
        status: row.get(8)?,
        resolved_by: row.get(9)?,
        resolved_at: row.get(10)?,
        created_at: row.get(11)?,
    })
}

const VIOLATION_COLUMNS: &str = "id, project_id, task_id, kind, source_node_id, target_node_id, \
     live_edge_id, message, status, resolved_by, resolved_at, created_at";

/// Return open violations for a project (and optionally task), including
/// legacy rows created with a task filter.
pub fn open_violations(
    conn: &Connection,
    project_id: ProjectId,
    task_id: Option<TaskId>,
) -> HubResult<Vec<DriftViolation>> {
    let sql = format!(
        "SELECT {VIOLATION_COLUMNS} FROM graph_drift_violations
         WHERE project_id = ?1 AND status = 'open' ORDER BY created_at, id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let all = stmt
        .query_map(params![project_id.to_string()], violation_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(match task_id {
        Some(task) => all
            .into_iter()
            .filter(|row| {
                row.task_id.is_none() || row.task_id.as_deref() == Some(&task.to_string())
            })
            .collect(),
        None => all,
    })
}

pub fn list_violations(conn: &Connection, project_id: ProjectId) -> HubResult<Vec<DriftViolation>> {
    let sql = format!(
        "SELECT {VIOLATION_COLUMNS} FROM graph_drift_violations
         WHERE project_id = ?1 ORDER BY created_at DESC, id DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(params![project_id.to_string()], violation_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Climb a blueprint node to its enclosing Z0 system box. A live node links to
/// a blueprint node through `blueprint_node_id`; its container chain is
/// followed up to the topmost blueprint ancestor.
pub fn blueprint_box_of(
    node_id: GraphNodeId,
    live_nodes: &HashMap<GraphNodeId, GraphNode>,
    blueprint_nodes: &HashMap<GraphNodeId, GraphNode>,
    blueprint_edges: &[GraphEdge],
) -> Option<GraphNodeId> {
    let live = live_nodes.get(&node_id)?;
    // Walk up live containers first; any level may carry a blueprint link.
    let mut current = Some(live);
    let mut blueprint_start: Option<GraphNodeId> = None;
    while let Some(node) = current {
        if let Some(link) = node.blueprint_node_id {
            blueprint_start = Some(link);
            break;
        }
        current = node.parent_id.and_then(|id| live_nodes.get(&id));
    }
    if blueprint_start.is_none() {
        // A live node created from a blueprint node may share the id or link
        // via blueprint edges.
        if blueprint_nodes.contains_key(&node_id) {
            blueprint_start = Some(node_id);
        } else if let Some(link) = blueprint_edges
            .iter()
            .find(|edge| edge.source_id == node_id || edge.target_id == node_id)
            .map(|edge| {
                if edge.source_id == node_id {
                    edge.target_id
                } else {
                    edge.source_id
                }
            })
        {
            blueprint_start = Some(link);
        }
    }
    let mut box_id = blueprint_start?;
    let mut guard = 0;
    while guard < 64 {
        guard += 1;
        let Some(node) = blueprint_nodes.get(&box_id) else {
            break;
        };
        if node.zoom_level == 0 {
            return Some(box_id);
        }
        match node.parent_id.and_then(|id| blueprint_nodes.get(&id)) {
            Some(parent) => box_id = parent.id,
            None => return Some(box_id),
        }
    }
    Some(box_id)
}

fn blueprint_allows(blueprint_edges: &[GraphEdge], from: GraphNodeId, to: GraphNodeId) -> bool {
    blueprint_edges.iter().any(|edge| {
        (edge.source_id == from && edge.target_id == to)
            || (edge.source_id == to && edge.target_id == from && edge.direction == "bi")
    })
}

pub struct DriftOutcome {
    pub violations: Vec<DriftViolation>,
}

/// Re-evaluate every live edge against the locked blueprint. Inserts new
/// violations once per edge, resolves fixed rows, and returns open violations.
pub fn run_drift_check(
    hub: &Hub,
    project_id: ProjectId,
    task_id: Option<TaskId>,
) -> HubResult<DriftOutcome> {
    let now = hub.clock().now_ms();
    let (live_nodes, live_edges, blueprint_nodes, blueprint_edges, existing_open) =
        hub.db().read(|conn| {
            Ok((
                as_node_map(repo::list_nodes(conn, project_id, GraphKind::Live)?),
                repo::list_edges(conn, project_id, GraphKind::Live)?,
                as_node_map(repo::list_nodes(conn, project_id, GraphKind::Blueprint)?),
                repo::list_edges(conn, project_id, GraphKind::Blueprint)?,
                open_violations(conn, project_id, task_id)?,
            ))
        })?;
    let mut new_violations: Vec<DriftViolation> = Vec::new();
    let mut drifted_edges: HashSet<GraphEdgeId> = HashSet::new();
    let mut allowed_edges: Vec<GraphEdgeId> = Vec::new();
    for edge in &live_edges {
        let source_box = blueprint_box_of(
            edge.source_id,
            &live_nodes,
            &blueprint_nodes,
            &blueprint_edges,
        );
        let target_box = blueprint_box_of(
            edge.target_id,
            &live_nodes,
            &blueprint_nodes,
            &blueprint_edges,
        );
        let forbidden = match (source_box, target_box) {
            (Some(from), Some(to)) if from != to => !blueprint_allows(&blueprint_edges, from, to),
            _ => false,
        };
        if forbidden {
            drifted_edges.insert(edge.id);
            let key_exists = existing_open.iter().any(|v| {
                v.live_edge_id.as_deref() == Some(&edge.id.to_string())
                    && v.kind == "forbidden_edge"
            }) || new_violations.iter().any(|v| {
                v.live_edge_id.as_deref() == Some(&edge.id.to_string())
                    && v.kind == "forbidden_edge"
            });
            if !key_exists {
                let message = format!(
                    "live edge {} -> {} connects boxes {:?} -> {:?} with no allowed blueprint edge",
                    edge.source_id, edge.target_id, source_box, target_box
                );
                let id = uuid::Uuid::now_v7().to_string();
                hub.db().write(|tx| {
                    tx.execute(
                        "INSERT INTO graph_drift_violations
                            (id, project_id, task_id, kind, source_node_id, target_node_id,
                             live_edge_id, message, status, created_at)
                         VALUES (?1, ?2, ?3, 'forbidden_edge', ?4, ?5, ?6, ?7, 'open', ?8)",
                        params![
                            id,
                            project_id.to_string(),
                            task_id.map(|t| t.to_string()),
                            edge.source_id.to_string(),
                            edge.target_id.to_string(),
                            edge.id.to_string(),
                            message,
                            now
                        ],
                    )?;
                    audit::append(
                        tx,
                        AuditEntry {
                            actor_type: crate::audit::ActorType::System,
                            ..AuditEntry::new(
                                now,
                                crate::audit::ActorType::System,
                                "graph.drift_detected",
                                "graph_edge",
                            )
                            .entity_id(edge.id.to_string())
                            .project(project_id)
                            .payload(json!({ "kind": "forbidden_edge", "message": message }))
                        },
                    )?;
                    Ok(())
                })?;
                new_violations.push(DriftViolation {
                    id,
                    project_id: project_id.to_string(),
                    task_id: task_id.map(|t| t.to_string()),
                    kind: "forbidden_edge".into(),
                    source_node_id: Some(edge.source_id.to_string()),
                    target_node_id: Some(edge.target_id.to_string()),
                    live_edge_id: Some(edge.id.to_string()),
                    message,
                    status: "open".into(),
                    resolved_by: None,
                    resolved_at: None,
                    created_at: now,
                });
            }
        } else {
            allowed_edges.push(edge.id);
        }
    }
    hub.db().write(|tx| {
        for edge_id in &drifted_edges {
            tx.execute(
                "UPDATE graph_edges SET drift_status = 'forbidden' WHERE id = ?1",
                params![edge_id.to_string()],
            )?;
        }
        for edge_id in &allowed_edges {
            tx.execute(
                "UPDATE graph_edges SET drift_status = 'ok' WHERE id = ?1 AND drift_status = 'forbidden'",
                params![edge_id.to_string()],
            )?;
            // A violation on an edge that is now allowed is fixed by code.
            tx.execute(
                "UPDATE graph_drift_violations SET status = 'fixed', resolved_by = 'system', resolved_at = ?2
                 WHERE project_id = ?1 AND live_edge_id = ?3 AND kind = 'forbidden_edge' AND status = 'open'",
                params![project_id.to_string(), now, edge_id.to_string()],
            )?;
        }
        Ok(())
    })?;
    if !new_violations.is_empty() {
        hub.events().publish(
            HubEvent::new(
                now,
                "graph.drift_detected",
                EntityRef::new("project", project_id.to_string()),
                json!({ "violations": new_violations }),
            )
            .project(project_id.to_string()),
        );
    }
    let resolved_fixed = !allowed_edges.is_empty();
    if resolved_fixed {
        hub.events().publish(
            HubEvent::new(
                now,
                "graph.drift_resolved",
                EntityRef::new("project", project_id.to_string()),
                json!({ "resolved_by": "system" }),
            )
            .project(project_id.to_string()),
        );
    }
    let open = hub
        .db()
        .read(|conn| open_violations(conn, project_id, task_id))?;
    Ok(DriftOutcome { violations: open })
}

fn as_node_map(nodes: Vec<GraphNode>) -> HashMap<GraphNodeId, GraphNode> {
    nodes.into_iter().map(|node| (node.id, node)).collect()
}

/// Hard-block merge when violations are open or changed paths escape the
/// blueprint boxes they are allowed to touch.
pub fn ensure_merge_allowed(
    hub: &Hub,
    project_id: ProjectId,
    task_id: TaskId,
    changed_paths: &[String],
) -> HubResult<()> {
    let outcome = run_drift_check(hub, project_id, Some(task_id))?;
    let mut violations = outcome.violations;
    let boundary = check_boundary_escape(hub, project_id, task_id, changed_paths)?;
    violations.extend(boundary);
    if violations.is_empty() {
        return Ok(());
    }
    let message = violations
        .first()
        .map(|v| v.message.clone())
        .unwrap_or_else(|| "architectural drift".into());
    Err(HubError::ArchitectureDrift {
        message,
        violations: violations
            .into_iter()
            .map(|v| serde_json::to_value(v).unwrap_or(Value::Null))
            .collect(),
    })
}

/// A task that touches files assigned to more than one blueprint box needs an
/// allowed dependency edge between those boxes, otherwise the change is a
/// boundary escape.
pub fn check_boundary_escape(
    hub: &Hub,
    project_id: ProjectId,
    task_id: TaskId,
    changed_paths: &[String],
) -> HubResult<Vec<DriftViolation>> {
    if changed_paths.is_empty() {
        return Ok(vec![]);
    }
    let now = hub.clock().now_ms();
    let (blueprint_nodes, blueprint_edges) = hub.db().read(|conn| {
        Ok((
            repo::list_nodes(conn, project_id, GraphKind::Blueprint)?,
            repo::list_edges(conn, project_id, GraphKind::Blueprint)?,
        ))
    })?;
    let boxes: HashMap<GraphNodeId, GraphNode> = blueprint_nodes
        .into_iter()
        .filter(|n| n.zoom_level == 0)
        .map(|n| (n.id, n))
        .collect();
    let mut touched: HashMap<GraphNodeId, String> = HashMap::new();
    for path in changed_paths {
        let normalized = normalize_changed_path(path);
        let mut best: Option<(usize, GraphNodeId)> = None;
        for node in boxes.values() {
            if let Some(globs) = parse_globs(&node.path_globs_json)
                && let Some(score) = glob_match_score(&globs, &normalized)
                && best.is_none_or(|(best_score, _)| score > best_score)
            {
                best = Some((score, node.id));
            }
        }
        if let Some((_, box_id)) = best {
            touched.insert(box_id, normalized);
        }
    }
    if touched.len() < 2 {
        return Ok(vec![]);
    }
    let ids: Vec<GraphNodeId> = touched.keys().copied().collect();
    let mut violations = Vec::new();
    let existing = hub
        .db()
        .read(|conn| open_violations(conn, project_id, Some(task_id)))?;
    for i in 0..ids.len() {
        for j in (i + 1)..ids.len() {
            let a = ids[i];
            let b = ids[j];
            if blueprint_allows(&blueprint_edges, a, b) {
                continue;
            }
            let message = format!(
                "task changes files in blueprint boxes {} and {} with no allowed dependency edge",
                boxes.get(&a).map(|n| n.label.as_str()).unwrap_or("?"),
                boxes.get(&b).map(|n| n.label.as_str()).unwrap_or("?")
            );
            if existing.iter().any(|v| {
                v.kind == "boundary_escape"
                    && v.task_id.as_deref() == Some(&task_id.to_string())
                    && v.message == message
            }) {
                continue;
            }
            let id = uuid::Uuid::now_v7().to_string();
            hub.db().write(|tx| {
                tx.execute(
                    "INSERT INTO graph_drift_violations
                        (id, project_id, task_id, kind, source_node_id, target_node_id,
                         message, status, created_at)
                     VALUES (?1, ?2, ?3, 'boundary_escape', ?4, ?5, ?6, 'open', ?7)",
                    params![
                        id,
                        project_id.to_string(),
                        task_id.to_string(),
                        a.to_string(),
                        b.to_string(),
                        message,
                        now
                    ],
                )?;
                audit::append(
                    tx,
                    AuditEntry {
                        actor_type: crate::audit::ActorType::System,
                        ..AuditEntry::new(
                            now,
                            crate::audit::ActorType::System,
                            "graph.drift_detected",
                            "task",
                        )
                        .entity_id(task_id.to_string())
                        .project(project_id)
                        .payload(json!({ "kind": "boundary_escape", "message": message }))
                    },
                )?;
                Ok(())
            })?;
            violations.push(DriftViolation {
                id,
                project_id: project_id.to_string(),
                task_id: Some(task_id.to_string()),
                kind: "boundary_escape".into(),
                source_node_id: Some(a.to_string()),
                target_node_id: Some(b.to_string()),
                live_edge_id: None,
                message,
                status: "open".into(),
                resolved_by: None,
                resolved_at: None,
                created_at: now,
            });
        }
    }
    if !violations.is_empty() {
        hub.events().publish(
            HubEvent::new(
                now,
                "graph.drift_detected",
                EntityRef::new("task", task_id.to_string()),
                json!({ "violations": violations }),
            )
            .project(project_id.to_string()),
        );
    }
    Ok(violations)
}

fn normalize_changed_path(raw: &str) -> String {
    // git --name-status lines can be "M\tpath", "R100\told\tnew" or plain path.
    let line = raw.lines().next().unwrap_or(raw).trim();
    let parts: Vec<&str> = line.split('\t').collect();
    let path = if parts.len() >= 2 {
        parts[parts.len() - 1]
    } else {
        line
    };
    path.replace('\\', "/").trim_start_matches("./").to_string()
}

fn parse_globs(raw: &str) -> Option<Vec<globset::GlobMatcher>> {
    let values: Vec<String> = serde_json::from_str(raw).ok()?;
    let mut matchers = Vec::new();
    for value in values {
        if let Ok(glob) = globset::Glob::new(&value) {
            matchers.push(glob.compile_matcher());
        }
    }
    (!matchers.is_empty()).then_some(matchers)
}

fn glob_match_score(globs: &[globset::GlobMatcher], path: &str) -> Option<usize> {
    globs
        .iter()
        .filter(|matcher| matcher.is_match(path))
        .map(|matcher| matcher.glob().glob().len())
        .max()
}

/// Match a path against blueprint nodes' `path_globs_json`; most specific glob
/// wins. Returns the blueprint node and whether it is a Z0/Z1 container.
pub fn match_blueprint_box(
    conn: &Connection,
    project_id: ProjectId,
    path: &str,
) -> HubResult<Option<GraphNodeId>> {
    let nodes = repo::list_nodes(conn, project_id, GraphKind::Blueprint)?;
    let mut best: Option<(usize, GraphNodeId)> = None;
    for node in nodes {
        if !matches!(node.zoom_level, 0 | 1) {
            continue;
        }
        if let Some(globs) = parse_globs(&node.path_globs_json)
            && let Some(score) = glob_match_score(&globs, path)
            && best.is_none_or(|(best_score, _)| score > best_score)
        {
            best = Some((score, node.id));
        }
    }
    Ok(best.map(|(_, id)| id))
}

/// Pure check used by the merge gate for previously synced live edges.
pub fn project_merge_drift(
    hub: &Hub,
    project_id: ProjectId,
    task_id: Option<TaskId>,
) -> HubResult<Vec<DriftViolation>> {
    run_drift_check(hub, project_id, task_id).map(|outcome| outcome.violations)
}

/// Apply a human-approved (or rejected) Change Order. Approval creates a new
/// immutable snapshot, modifies the blueprint graph, and resolves open drift
/// violations as `amended_by_change_order`.
pub fn apply_change_order(
    hub: &Hub,
    order_id: &str,
    approved: bool,
    reason: Option<&str>,
    actor: &Actor,
) -> HubResult<Value> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "canvas_change_order_apply".into(),
            actor: actor.kind.as_str().to_string(),
        });
    }
    let now = hub.clock().now_ms();
    let row = hub
        .db()
        .read(|conn| {
            Ok(conn
                .query_row(
                    "SELECT project_id, plan_version_id, status, proposal_json, proposed_by
                     FROM graph_change_orders WHERE id = ?1",
                    params![order_id],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                            row.get::<_, String>(4)?,
                        ))
                    },
                )
                .optional()?)
        })?
        .ok_or_else(|| HubError::CanvasChangeOrderNotFound {
            id: order_id.to_string(),
        })?;
    let (project_raw, plan_raw, status, proposal_raw, _proposed_by) = row;
    if status != "pending" {
        return Err(HubError::invalid_input(format!(
            "change order is already {status}"
        )));
    }
    let project_id: ProjectId = project_raw
        .parse()
        .map_err(|_| HubError::internal("bad project id"))?;
    if !approved {
        hub.db().write(|tx| {
            tx.execute(
                "UPDATE graph_change_orders SET status = 'rejected', applied_by = ?2, applied_at = ?3
                 WHERE id = ?1",
                params![order_id, actor.id_str(), now],
            )?;
            audit::append(
                tx,
                AuditEntry {
                    actor_type: crate::audit::ActorType::Human,
                    actor_id: actor.id_str().map(str::to_string),
                    ..AuditEntry::new(now, crate::audit::ActorType::Human, "graph.change_order_rejected", "change_order")
                        .entity_id(order_id)
                        .project(project_id)
                        .payload(json!({ "reason": reason }))
                },
            )?;
            Ok(())
        })?;
        hub.events().publish(
            HubEvent::new(
                now,
                "graph.change_order_applied",
                EntityRef::new("change_order", order_id),
                json!({ "approved": false }),
            )
            .project(project_id.to_string()),
        );
        return Ok(json!({ "id": order_id, "status": "rejected" }));
    }
    let proposal: Value = serde_json::from_str(&proposal_raw)
        .map_err(|err| HubError::invalid_input(format!("bad change order proposal: {err}")))?;
    hub.db().write(|tx| {
        apply_proposal_in_tx(
            tx,
            project_id,
            &proposal,
            actor.id_str().unwrap_or("human"),
            now,
        )?;
        // Snapshot the amended blueprint under the same plan version.
        create_snapshot_in_tx(
            tx,
            project_id,
            &plan_raw,
            actor.id_str().unwrap_or("human"),
            now,
        )?;
        tx.execute(
            "UPDATE graph_change_orders SET status = 'approved', applied_by = ?2, applied_at = ?3
             WHERE id = ?1",
            params![order_id, actor.id_str(), now],
        )?;
        tx.execute(
            "UPDATE graph_drift_violations
             SET status = 'amended_by_change_order', resolved_by = ?2, resolved_at = ?3
             WHERE project_id = ?1 AND status = 'open'",
            params![project_id.to_string(), actor.id_str(), now],
        )?;
        audit::append(
            tx,
            AuditEntry {
                actor_type: crate::audit::ActorType::Human,
                actor_id: actor.id_str().map(str::to_string),
                ..AuditEntry::new(
                    now,
                    crate::audit::ActorType::Human,
                    "graph.change_order_applied",
                    "change_order",
                )
                .entity_id(order_id)
                .project(project_id)
                .payload(json!({ "reason": reason, "proposal": proposal }))
            },
        )?;
        Ok(())
    })?;
    hub.events().publish(
        HubEvent::new(
            now,
            "graph.change_order_applied",
            EntityRef::new("change_order", order_id),
            json!({ "approved": true }),
        )
        .project(project_id.to_string()),
    );
    hub.events().publish(
        HubEvent::new(
            now,
            "graph.drift_resolved",
            EntityRef::new("project", project_id.to_string()),
            json!({ "resolved_by": "change_order", "change_order_id": order_id }),
        )
        .project(project_id.to_string()),
    );
    Ok(json!({ "id": order_id, "status": "approved" }))
}

fn apply_proposal_in_tx(
    tx: &Connection,
    project_id: ProjectId,
    proposal: &Value,
    actor_id: &str,
    now: i64,
) -> HubResult<()> {
    if let Some(items) = proposal.get("remove_edges").and_then(Value::as_array) {
        for item in items {
            let raw = item
                .as_str()
                .or_else(|| item.get("id").and_then(Value::as_str));
            if let Some(raw) = raw
                && let Ok(id) = raw.parse::<GraphEdgeId>()
            {
                let _ = repo::delete_edge(tx, id);
            }
        }
    }
    if let Some(items) = proposal.get("remove_nodes").and_then(Value::as_array) {
        for item in items {
            let raw = item
                .as_str()
                .or_else(|| item.get("id").and_then(Value::as_str));
            if let Some(raw) = raw
                && let Ok(id) = raw.parse::<GraphNodeId>()
            {
                let _ = repo::delete_node(tx, id);
            }
        }
    }
    if let Some(items) = proposal.get("add_nodes").and_then(Value::as_array) {
        for item in items {
            let id = item.get("id").and_then(Value::as_str);
            if let Some(raw) = id
                && let Ok(existing) = raw.parse::<GraphNodeId>()
                && repo::get_node(tx, existing)?.is_some()
            {
                let patch = node_patch_from_json(item);
                repo::update_node_patch(tx, existing, &patch, now)?;
                continue;
            }
            let input = new_node_from_json(project_id, GraphKind::Blueprint, item, actor_id)?;
            repo::insert_canvas_node(tx, input, now)?;
        }
    }
    if let Some(items) = proposal.get("update_nodes").and_then(Value::as_array) {
        for item in items {
            let Some(raw) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let id: GraphNodeId = raw
                .parse()
                .map_err(|_| HubError::invalid_input("bad node id"))?;
            let patch = node_patch_from_json(item);
            repo::update_node_patch(tx, id, &patch, now)?;
        }
    }
    if let Some(items) = proposal.get("add_edges").and_then(Value::as_array) {
        for item in items {
            let source: GraphNodeId = item
                .get("source_id")
                .and_then(Value::as_str)
                .ok_or_else(|| HubError::invalid_input("edge needs source_id"))?
                .parse()
                .map_err(|_| HubError::invalid_input("bad edge source id"))?;
            let target: GraphNodeId = item
                .get("target_id")
                .and_then(Value::as_str)
                .ok_or_else(|| HubError::invalid_input("edge needs target_id"))?
                .parse()
                .map_err(|_| HubError::invalid_input("bad edge target id"))?;
            let edge = NewCanvasEdge {
                project_id,
                graph_kind: GraphKind::Blueprint,
                source_id: source,
                target_id: target,
                edge_type: item
                    .get("edge_type")
                    .and_then(Value::as_str)
                    .unwrap_or("depends_on")
                    .to_string(),
                metadata_json: None,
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
                evidence_paths_json: None,
                updated_by: Some(actor_id.to_string()),
            };
            let _ = repo::insert_canvas_edge(tx, edge, now);
        }
    }
    if let Some(items) = proposal.get("update_edges").and_then(Value::as_array) {
        for item in items {
            let Some(raw) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let id: GraphEdgeId = raw
                .parse()
                .map_err(|_| HubError::invalid_input("bad edge id"))?;
            let patch = EdgePatch {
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
                edge_type: item
                    .get("edge_type")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                updated_by: Some(actor_id.to_string()),
                ..Default::default()
            };
            repo::update_edge_patch(tx, id, &patch, now)?;
        }
    }
    Ok(())
}

fn node_patch_from_json(item: &Value) -> NodePatch {
    let parse_node = |key: &str| -> Option<Option<GraphNodeId>> {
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
        zoom_level: item.get("zoom_level").and_then(Value::as_i64),
        lane: item.get("lane").map(|v| v.as_str().map(str::to_string)),
        icon_library: item
            .get("icon_library")
            .map(|v| v.as_str().map(str::to_string)),
        icon_name: item
            .get("icon_name")
            .map(|v| v.as_str().map(str::to_string)),
        icon_palette: item.get("icon_palette").and_then(Value::as_bool),
        blueprint_node_id: parse_node("blueprint_node_id"),
        path_globs_json: item.get("path_globs_json").and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| serde_json::to_string(v).ok())
        }),
        contract_kind: item
            .get("contract_kind")
            .map(|v| v.as_str().map(str::to_string)),
        status: item.get("status").map(|v| v.as_str().map(str::to_string)),
        updated_by: item
            .get("updated_by")
            .and_then(Value::as_str)
            .map(str::to_string),
        ..Default::default()
    }
}

pub(crate) fn new_node_from_json(
    project_id: ProjectId,
    kind: GraphKind,
    item: &Value,
    actor_id: &str,
) -> HubResult<NewCanvasNode> {
    let parse_opt_node = |key: &str| -> HubResult<Option<GraphNodeId>> {
        match item.get(key).and_then(Value::as_str) {
            None => Ok(None),
            Some(raw) => raw
                .parse()
                .map(Some)
                .map_err(|_| HubError::invalid_input(format!("bad {key}"))),
        }
    };
    let parse_opt_task = |key: &str| -> HubResult<Option<TaskId>> {
        match item.get(key).and_then(Value::as_str) {
            None => Ok(None),
            Some(raw) => raw
                .parse()
                .map(Some)
                .map_err(|_| HubError::invalid_input(format!("bad {key}"))),
        }
    };
    let label = item
        .get("label")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| HubError::invalid_input("node label is required"))?;
    let zoom_level = item
        .get("zoom_level")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| match item.get("node_type").and_then(Value::as_str) {
            Some("system") | Some("box") => 0,
            Some("module") | Some("folder") => 1,
            Some("file") => 2,
            Some("contract") => 3,
            _ => 0,
        });
    let path_globs_json = item.get("path_globs_json").and_then(|v| {
        v.as_str()
            .map(str::to_string)
            .or_else(|| serde_json::to_string(v).ok())
    });
    Ok(NewCanvasNode {
        project_id,
        graph_kind: kind,
        node_type: item
            .get("node_type")
            .and_then(Value::as_str)
            .unwrap_or("system")
            .to_string(),
        label: label.to_string(),
        parent_id: parse_opt_node("parent_id")?,
        path: item.get("path").and_then(Value::as_str).map(str::to_string),
        plan_task_id: parse_opt_task("plan_task_id")?,
        status: item
            .get("status")
            .and_then(Value::as_str)
            .map(str::to_string),
        metadata_json: item
            .get("metadata_json")
            .and_then(Value::as_str)
            .map(str::to_string),
        zoom_level,
        lane: item.get("lane").and_then(Value::as_str).map(str::to_string),
        icon_library: item
            .get("icon_library")
            .and_then(Value::as_str)
            .map(str::to_string),
        icon_name: item
            .get("icon_name")
            .and_then(Value::as_str)
            .map(str::to_string),
        icon_palette: item
            .get("icon_palette")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        pinned: item.get("pinned").and_then(Value::as_bool).unwrap_or(false),
        mapped_state: item
            .get("mapped_state")
            .and_then(Value::as_str)
            .map(str::to_string),
        blueprint_node_id: parse_opt_node("blueprint_node_id")?,
        path_globs_json,
        contract_kind: item
            .get("contract_kind")
            .and_then(Value::as_str)
            .map(str::to_string),
        agent_id: item
            .get("agent_id")
            .and_then(Value::as_str)
            .map(str::to_string),
        phase_id: item
            .get("phase_id")
            .and_then(Value::as_str)
            .map(str::to_string),
        updated_by: Some(actor_id.to_string()),
    })
}

fn snapshot_payload(
    tx: &Connection,
    project_id: ProjectId,
    plan_version_id: &str,
) -> HubResult<(String, String)> {
    let nodes = repo::list_nodes(tx, project_id, GraphKind::Blueprint)?
        .into_iter()
        .map(node_json)
        .collect::<Vec<_>>();
    let edges = repo::list_edges(tx, project_id, GraphKind::Blueprint)?
        .into_iter()
        .map(edge_json)
        .collect::<Vec<_>>();
    let nodes_json =
        serde_json::to_string(&nodes).map_err(|e| HubError::internal(e.to_string()))?;
    let edges_json =
        serde_json::to_string(&edges).map_err(|e| HubError::internal(e.to_string()))?;
    let _ = plan_version_id;
    Ok((nodes_json, edges_json))
}

fn create_snapshot_in_tx(
    tx: &Connection,
    project_id: ProjectId,
    plan_version_id: &str,
    locked_by: &str,
    now: i64,
) -> HubResult<String> {
    let (nodes_json, edges_json) = snapshot_payload(tx, project_id, plan_version_id)?;
    let checksum = hex::encode(sha2::Sha256::digest(
        format!("{nodes_json}\n{edges_json}").as_bytes(),
    ));
    let id = uuid::Uuid::now_v7().to_string();
    tx.execute(
        "INSERT INTO graph_snapshots
            (id, project_id, plan_version_id, nodes_json, edges_json, checksum_sha256, locked_by, locked_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            id,
            project_id.to_string(),
            plan_version_id,
            nodes_json,
            edges_json,
            checksum,
            locked_by,
            now
        ],
    )?;
    Ok(id)
}

/// Write an immutable Architecture Plan snapshot when a plan is locked.
pub fn create_plan_snapshot(
    hub: &Hub,
    project_id: ProjectId,
    plan_version_id: &str,
    locked_by: &str,
) -> HubResult<String> {
    let now = hub.clock().now_ms();
    let id = hub.db().write(|tx| {
        let id = create_snapshot_in_tx(tx, project_id, plan_version_id, locked_by, now)?;
        audit::append(
            tx,
            AuditEntry {
                actor_type: crate::audit::ActorType::Human,
                ..AuditEntry::new(
                    now,
                    crate::audit::ActorType::Human,
                    "graph.plan_locked",
                    "graph_snapshot",
                )
                .entity_id(&id)
                .project(project_id)
                .payload(json!({ "plan_version_id": plan_version_id }))
            },
        )?;
        Ok(id)
    })?;
    hub.events().publish(
        HubEvent::new(
            now,
            "graph.plan_locked",
            EntityRef::new("graph_snapshot", &id),
            json!({ "plan_version_id": plan_version_id }),
        )
        .project(project_id.to_string()),
    );
    Ok(id)
}

pub fn node_json(node: GraphNode) -> Value {
    json!({
        "id": node.id.to_string(),
        "project_id": node.project_id.to_string(),
        "graph_kind": node.graph_kind.as_str(),
        "node_type": node.node_type,
        "label": node.label,
        "parent_id": node.parent_id.map(|v| v.to_string()),
        "path": node.path,
        "plan_task_id": node.plan_task_id.map(|v| v.to_string()),
        "x": node.x,
        "y": node.y,
        "w": node.w,
        "h": node.h,
        "status": node.status,
        "metadata_json": node.metadata_json,
        "created_at": node.created_at,
        "updated_at": node.updated_at,
        "zoom_level": node.zoom_level,
        "lane": node.lane,
        "icon_library": node.icon_library,
        "icon_name": node.icon_name,
        "icon_palette": node.icon_palette,
        "pinned": node.pinned,
        "mapped_state": node.mapped_state,
        "blueprint_node_id": node.blueprint_node_id.map(|v| v.to_string()),
        "path_globs_json": node.path_globs_json,
        "contract_kind": node.contract_kind,
        "agent_id": node.agent_id,
        "phase_id": node.phase_id,
        "updated_by": node.updated_by,
    })
}

pub fn edge_json(edge: GraphEdge) -> Value {
    json!({
        "id": edge.id.to_string(),
        "project_id": edge.project_id.to_string(),
        "graph_kind": edge.graph_kind.as_str(),
        "source_id": edge.source_id.to_string(),
        "target_id": edge.target_id.to_string(),
        "edge_type": edge.edge_type,
        "metadata_json": edge.metadata_json,
        "created_at": edge.created_at,
        "label": edge.label,
        "direction": edge.direction,
        "source_port": edge.source_port,
        "target_port": edge.target_port,
        "waypoints_json": edge.waypoints_json,
        "drift_status": edge.drift_status,
        "blueprint_edge_id": edge.blueprint_edge_id.map(|v| v.to_string()),
        "evidence_paths_json": edge.evidence_paths_json,
        "updated_by": edge.updated_by,
    })
}

/// Record a formal Change Order proposal (Leader or human).
pub fn propose_change_order(
    hub: &Hub,
    project_id: ProjectId,
    rationale: &str,
    proposal: Value,
    actor: &Actor,
) -> HubResult<Value> {
    let rationale = rationale.trim();
    if rationale.is_empty() {
        return Err(HubError::invalid_input(
            "change order rationale is required",
        ));
    }
    if !actor.is_human() && actor.tier != Some(crate::tier::Tier::Leader) {
        return Err(HubError::Forbidden {
            action: "canvas_propose_change_order".into(),
            actor: actor.kind.as_str().to_string(),
        });
    }
    let project = crate::project::get(hub, project_id)?;
    let plan_version_id = project
        .current_plan_version_id
        .ok_or_else(|| HubError::invalid_input("project has no locked plan version"))?;
    let now = hub.clock().now_ms();
    let id = uuid::Uuid::now_v7().to_string();
    let proposal_json =
        serde_json::to_string(&proposal).map_err(|e| HubError::internal(e.to_string()))?;
    hub.db().write(|tx| {
        tx.execute(
            "INSERT INTO graph_change_orders
                (id, project_id, plan_version_id, proposed_by, rationale, proposal_json, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7)",
            params![
                id,
                project_id.to_string(),
                plan_version_id.to_string(),
                actor.id_str().unwrap_or("human"),
                rationale,
                proposal_json,
                now
            ],
        )?;
        audit::append(
            tx,
            AuditEntry {
                actor_type: actor.kind.audit_type(),
                actor_id: actor.id_str().map(str::to_string),
                ..AuditEntry::new(now, actor.kind.audit_type(), "graph.change_order_proposed", "change_order")
                    .entity_id(&id)
                    .project(project_id)
                    .payload(json!({ "rationale": rationale }))
            },
        )?;
        Ok(())
    })?;
    hub.events().publish(
        HubEvent::new(
            now,
            "graph.change_order_proposed",
            EntityRef::new("change_order", &id),
            json!({ "rationale": rationale, "proposed_by": actor.id_str() }),
        )
        .project(project_id.to_string()),
    );
    Ok(json!({ "id": id, "status": "pending" }))
}

/// Create a snapshot even outside a plan lock (UI command helper).
pub fn snapshot_for_current_plan(
    hub: &Hub,
    project_id: ProjectId,
    locked_by: &str,
) -> HubResult<String> {
    let project = crate::project::get(hub, project_id)?;
    let plan = project
        .current_plan_version_id
        .ok_or_else(|| HubError::invalid_input("project has no current plan version"))?;
    create_plan_snapshot(hub, project_id, &plan.to_string(), locked_by)
}

/// A small helper to read the latest snapshot checksum (snapshot tests).
pub fn latest_snapshot_checksum(
    conn: &Connection,
    project_id: ProjectId,
) -> HubResult<Option<String>> {
    conn.query_row(
        "SELECT checksum_sha256 FROM graph_snapshots WHERE project_id = ?1 ORDER BY locked_at DESC, id DESC LIMIT 1",
        params![project_id.to_string()],
        |row| row.get(0),
    )
    .optional()
    .map_err(HubError::from)
}

/// Re-export zoom validation helper for service/DTO layers.
pub fn validate_zoom(zoom_level: i64) -> HubResult<ZoomLevel> {
    ZoomLevel::from_i64(zoom_level)
}

/// Helper used by service to validate blueprint parent hierarchy.
pub fn parent_hierarchy_ok(parent_zoom: i64, child_zoom: i64) -> bool {
    child_zoom == parent_zoom + 1 || child_zoom == parent_zoom
}
