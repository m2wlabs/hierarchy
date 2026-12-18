//! Hub automatic live-file syncer: every merged file becomes a Z2 file node,
//! glob-matched files auto-map to their blueprint container, and task
//! transitions refresh node status and agent badges.

use std::path::Path;

use rusqlite::params;
use serde_json::json;

use crate::Hub;
use crate::audit::{self, AuditEntry};
use crate::error::HubResult;
use crate::events::{EntityRef, HubEvent};
use crate::ids::{GraphNodeId, ProjectId, TaskId};
use crate::state::TaskState;
use crate::task::Task;

use super::drift;
use super::repo::{self, GraphKind, NewCanvasNode, NodePatch};

/// Parse git `--name-status` output into (status, path) pairs.
pub fn parse_changed_files(lines: &[String]) -> Vec<(char, String)> {
    let mut out = Vec::new();
    for raw in lines {
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let parts: Vec<&str> = trimmed.split('\t').collect();
            if parts.len() >= 2 {
                let status = parts[0].chars().next().unwrap_or('M');
                let path = parts[parts.len() - 1].trim().replace('\\', "/");
                out.push((status, path));
            } else {
                out.push(('M', trimmed.replace('\\', "/")));
            }
        }
    }
    out
}

fn base_label(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

fn live_file_by_path(
    conn: &rusqlite::Connection,
    project_id: ProjectId,
    path: &str,
) -> HubResult<Option<repo::GraphNode>> {
    let nodes = repo::list_nodes(conn, project_id, GraphKind::Live)?;
    Ok(nodes
        .into_iter()
        .find(|node| node.zoom_level == 2 && node.path.as_deref() == Some(path)))
}

fn ensure_live_module(
    conn: &rusqlite::Connection,
    project_id: ProjectId,
    label: &str,
    blueprint_node_id: Option<GraphNodeId>,
    now: i64,
) -> HubResult<GraphNodeId> {
    let existing = repo::list_nodes(conn, project_id, GraphKind::Live)?
        .into_iter()
        .find(|node| {
            node.zoom_level == 1
                && node.blueprint_node_id == blueprint_node_id
                && (blueprint_node_id.is_some() || node.label == label)
        });
    if let Some(node) = existing {
        return Ok(node.id);
    }
    let created = repo::insert_canvas_node(
        conn,
        NewCanvasNode {
            project_id,
            graph_kind: GraphKind::Live,
            node_type: "module".into(),
            label: label.to_string(),
            parent_id: None,
            path: None,
            plan_task_id: None,
            status: Some("approved".into()),
            metadata_json: Some("{}".into()),
            zoom_level: 1,
            lane: Some(if blueprint_node_id.is_none() {
                "data".into()
            } else {
                "service".into()
            }),
            icon_library: None,
            icon_name: None,
            icon_palette: false,
            pinned: false,
            mapped_state: Some("mapped".into()),
            blueprint_node_id,
            path_globs_json: Some("[]".into()),
            contract_kind: None,
            agent_id: None,
            phase_id: None,
            updated_by: Some("system".into()),
        },
        now,
    )?;
    Ok(created.id)
}

/// Called synchronously after a merge succeeds. `changed_files` is the git
/// `--name-status` diff list from the merge outcome.
pub fn sync_merged_task(hub: &Hub, task_id: TaskId, changed_files: &[String]) -> HubResult<usize> {
    let Some(task) = hub
        .db()
        .read(|conn| crate::task::repo::get(conn, task_id))?
    else {
        return Ok(0);
    };
    let Some(project_id) = hub
        .db()
        .read(|conn| crate::task::repo::project_of_task(conn, task_id))?
        .map(|(id, _)| id)
    else {
        return Ok(0);
    };
    let now = hub.clock().now_ms();
    let entries = parse_changed_files(changed_files);
    if entries.is_empty() {
        return Ok(0);
    }
    let mut changed = Vec::new();
    hub.db().write(|tx| {
        for (status, path) in &entries {
            if *status == 'D' {
                if let Some(node) = live_file_by_path(tx, project_id, path)? {
                    let children: i64 = tx.query_row(
                        "SELECT count(*) FROM graph_nodes WHERE parent_id = ?1",
                        params![node.id.to_string()],
                        |row| row.get(0),
                    )?;
                    if children > 0 {
                        // Move contracts up to the parent before removing the file.
                        tx.execute(
                            "UPDATE graph_nodes SET parent_id = ?2 WHERE parent_id = ?1",
                            params![node.id.to_string(), node.parent_id.map(|p| p.to_string())],
                        )?;
                    }
                    for edge in repo::list_edges(tx, project_id, GraphKind::Live)? {
                        if edge.source_id == node.id || edge.target_id == node.id {
                            let _ = repo::delete_edge(tx, edge.id);
                        }
                    }
                    let _ = repo::delete_node(tx, node.id);
                    changed.push(json!({ "op": "deleted", "path": path }));
                }
                continue;
            }
            let blueprint = drift::match_blueprint_box(tx, project_id, path)?;
            let (parent_id, mapped_state) = match blueprint {
                Some(blueprint_id) => {
                    let blueprint_node = repo::get_node(tx, blueprint_id)?;
                    let label = blueprint_node
                        .as_ref()
                        .map(|n| n.label.clone())
                        .unwrap_or_else(|| "Module".into());
                    let module_id =
                        ensure_live_module(tx, project_id, &label, Some(blueprint_id), now)?;
                    (Some(module_id), "mapped")
                }
                None => {
                    let module_id =
                        ensure_live_module(tx, project_id, "Unmapped Files", None, now)?;
                    (Some(module_id), "unmapped")
                }
            };
            if let Some(existing) = live_file_by_path(tx, project_id, path)? {
                let patch = NodePatch {
                    label: Some(base_label(path)),
                    plan_task_id: Some(Some(task_id)),
                    phase_id: Some(Some(task.phase_id.to_string())),
                    status: Some(Some(match task.state {
                        TaskState::Approved => "approved".into(),
                        TaskState::Blocked => "blocked".into(),
                        TaskState::InReview => "in_review".into(),
                        _ => "merged".into(),
                    })),
                    parent_id: Some(parent_id),
                    blueprint_node_id: Some(blueprint),
                    mapped_state: Some(mapped_state.to_string()),
                    updated_by: Some("system".into()),
                    ..Default::default()
                };
                repo::update_node_patch(tx, existing.id, &patch, now)?;
                changed
                    .push(json!({ "op": "updated", "path": path, "id": existing.id.to_string() }));
            } else {
                let created = repo::insert_canvas_node(
                    tx,
                    NewCanvasNode {
                        project_id,
                        graph_kind: GraphKind::Live,
                        node_type: "file".into(),
                        label: base_label(path),
                        parent_id,
                        path: Some(path.clone()),
                        plan_task_id: Some(task_id),
                        status: Some("approved".into()),
                        metadata_json: Some("{}".into()),
                        zoom_level: 2,
                        lane: None,
                        icon_library: None,
                        icon_name: None,
                        icon_palette: false,
                        pinned: false,
                        mapped_state: Some(mapped_state.to_string()),
                        blueprint_node_id: blueprint,
                        path_globs_json: Some("[]".into()),
                        contract_kind: None,
                        agent_id: task.assigned_agent_id.map(|a| a.to_string()),
                        phase_id: Some(task.phase_id.to_string()),
                        updated_by: Some("system".into()),
                    },
                    now,
                )?;
                changed
                    .push(json!({ "op": "created", "path": path, "id": created.id.to_string() }));
            }
        }
        if !changed.is_empty() {
            audit::append(
                tx,
                AuditEntry {
                    actor_type: crate::audit::ActorType::System,
                    ..AuditEntry::new(
                        now,
                        crate::audit::ActorType::System,
                        "graph.live_files_synced",
                        "task",
                    )
                    .entity_id(task_id.to_string())
                    .project(project_id)
                    .payload(json!({ "changes": changed }))
                },
            )?;
        }
        Ok(())
    })?;
    if !changed.is_empty() {
        hub.events().publish(
            HubEvent::new(
                now,
                "graph.delta",
                EntityRef::new("project", project_id.to_string()),
                json!({ "graph_kind": "live", "revision": "merged_files", "delta": { "changes": changed } }),
            )
            .project(project_id.to_string()),
        );
        let _ = drift::run_drift_check(hub, project_id, None);
    }
    Ok(changed.len())
}

/// Sync status + agent badge on live nodes linked to a task. Called after a
/// task transition commits.
pub fn sync_task_state(hub: &Hub, task: &Task) -> HubResult<()> {
    let Some(project_id) = hub
        .db()
        .read(|conn| crate::task::repo::project_of_task(conn, task.id))?
        .map(|(id, _)| id)
    else {
        return Ok(());
    };
    let now = hub.clock().now_ms();
    let changed = hub.db().write(|tx| {
        let count = tx.execute(
            "UPDATE graph_nodes SET status = ?2, agent_id = ?3, updated_at = ?4
             WHERE project_id = ?1 AND graph_kind = 'live' AND plan_task_id = ?5",
            params![
                project_id.to_string(),
                task.state.as_str(),
                task.assigned_agent_id.map(|id| id.to_string()),
                now,
                task.id.to_string()
            ],
        )?;
        if count > 0 {
            audit::append(
                tx,
                AuditEntry {
                    actor_type: crate::audit::ActorType::System,
                    ..AuditEntry::new(
                        now,
                        crate::audit::ActorType::System,
                        "graph.node_status_synced",
                        "task",
                    )
                    .entity_id(task.id.to_string())
                    .project(project_id)
                    .payload(json!({ "state": task.state.as_str(), "nodes": count }))
                },
            )?;
        }
        Ok(count)
    })?;
    if changed > 0 {
        hub.events().publish(
            HubEvent::new(
                now,
                "graph.delta",
                EntityRef::new("project", project_id.to_string()),
                json!({ "graph_kind": "live", "revision": "task_state", "delta": { "task_id": task.id.to_string(), "state": task.state.as_str() } }),
            )
            .project(project_id.to_string()),
        );
    }
    Ok(())
}

/// Verify a repository path exists inside the project repository.
pub fn verify_repo_path(root: &Path, relative: &str) -> bool {
    let cleaned = relative.trim().replace('\\', "/");
    if cleaned.is_empty() || cleaned.starts_with('/') || cleaned.split('/').any(|p| p == "..") {
        return false;
    }
    root.join(cleaned).exists()
}
