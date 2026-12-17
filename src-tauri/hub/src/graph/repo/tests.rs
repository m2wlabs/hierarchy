use super::*;
use crate::db::Db;
use crate::error::codes;
use crate::ids::WorkspaceId;
use crate::security::Secret;

fn setup() -> (Db, ProjectId) {
    let db = Db::open_in_memory(&Secret::new([1u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let workspace_id = WorkspaceId::new();
    let project_id = ProjectId::new();
    db.write(|tx| {
        tx.execute(
            "INSERT INTO workspaces (id, name, status, created_at, updated_at) VALUES (?1, 'ws', 'active', 0, 0)",
            params![workspace_id.to_string()],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO projects (id, workspace_id, name, slug, status, created_at, updated_at)
             VALUES (?1, ?2, 'proj', 'proj', 'active', 0, 0)",
            params![project_id.to_string(), workspace_id.to_string()],
        )
        .unwrap();
        Ok(())
    })
    .unwrap();
    (db, project_id)
}

fn new_node(project_id: ProjectId, kind: GraphKind, label: &str) -> NewGraphNode {
    NewGraphNode {
        project_id,
        graph_kind: kind,
        node_type: "module".into(),
        label: label.into(),
        parent_id: None,
        path: None,
        plan_task_id: None,
        status: None,
        metadata_json: None,
    }
}

#[test]
fn inserts_gets_and_lists_by_graph_kind() {
    let (db, project_id) = setup();
    db.write(|tx| {
        let blueprint = insert_node(tx, new_node(project_id, GraphKind::Blueprint, "api"), 10)?;
        insert_node(tx, new_node(project_id, GraphKind::Live, "api.rs"), 11)?;

        let fetched = get_node(tx, blueprint.id)?.unwrap();
        assert_eq!(fetched.label, "api");
        assert_eq!(fetched.graph_kind, GraphKind::Blueprint);
        assert_eq!(fetched.metadata_json, "{}");
        assert_eq!(fetched.created_at, 10);

        assert_eq!(list_nodes(tx, project_id, GraphKind::Blueprint)?.len(), 1);
        assert_eq!(list_nodes(tx, project_id, GraphKind::Live)?.len(), 1);
        Ok(())
    })
    .unwrap();
}

#[test]
fn updates_layout_and_rejects_unknown_node() {
    let (db, project_id) = setup();
    db.write(|tx| {
        let node = insert_node(tx, new_node(project_id, GraphKind::Blueprint, "db"), 10)?;
        update_node_layout(
            tx,
            node.id,
            Layout {
                x: 1.5,
                y: 2.5,
                w: 300.0,
                h: 120.0,
            },
            20,
        )?;
        let updated = get_node(tx, node.id)?.unwrap();
        assert_eq!(
            (updated.x, updated.y, updated.w, updated.h),
            (Some(1.5), Some(2.5), Some(300.0), Some(120.0))
        );
        assert_eq!(updated.updated_at, 20);

        let missing = GraphNodeId::new();
        let err = update_node_layout(
            tx,
            missing,
            Layout {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
            },
            30,
        )
        .unwrap_err();
        assert_eq!(err.code(), codes::GRAPH_NODE_NOT_FOUND);
        Ok(())
    })
    .unwrap();
}

#[test]
fn children_block_parent_deletion() {
    let (db, project_id) = setup();
    db.write(|tx| {
        let parent = insert_node(tx, new_node(project_id, GraphKind::Blueprint, "parent"), 10)?;
        let mut child = new_node(project_id, GraphKind::Blueprint, "child");
        child.parent_id = Some(parent.id);
        insert_node(tx, child, 11)?;

        let err = delete_node(tx, parent.id).unwrap_err();
        assert_eq!(err.code(), codes::GRAPH_NODE_IN_USE);
        Ok(())
    })
    .unwrap();
}

#[test]
fn deletes_leaf_nodes_and_reports_missing() {
    let (db, project_id) = setup();
    db.write(|tx| {
        let node = insert_node(tx, new_node(project_id, GraphKind::Live, "leaf"), 10)?;
        delete_node(tx, node.id)?;
        assert!(get_node(tx, node.id)?.is_none());
        let err = delete_node(tx, node.id).unwrap_err();
        assert_eq!(err.code(), codes::GRAPH_NODE_NOT_FOUND);
        Ok(())
    })
    .unwrap();
}

#[test]
fn edges_round_trip_and_block_node_deletion() {
    let (db, project_id) = setup();
    db.write(|tx| {
        let a = insert_node(tx, new_node(project_id, GraphKind::Blueprint, "a"), 10)?;
        let b = insert_node(tx, new_node(project_id, GraphKind::Blueprint, "b"), 11)?;
        let edge = insert_edge(
            tx,
            NewGraphEdge {
                project_id,
                graph_kind: GraphKind::Blueprint,
                source_id: a.id,
                target_id: b.id,
                edge_type: "imports".into(),
                metadata_json: None,
            },
            12,
        )?;

        assert_eq!(list_edges(tx, project_id, GraphKind::Blueprint)?.len(), 1);
        assert_eq!(edge.edge_type, "imports");
        assert_eq!(edge.metadata_json, "{}");

        let err = delete_node(tx, a.id).unwrap_err();
        assert_eq!(err.code(), codes::GRAPH_NODE_IN_USE);

        delete_edge(tx, edge.id)?;
        delete_node(tx, a.id)?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn duplicate_edge_is_rejected() {
    let (db, project_id) = setup();
    db.write(|tx| {
        let a = insert_node(tx, new_node(project_id, GraphKind::Blueprint, "a"), 10)?;
        let b = insert_node(tx, new_node(project_id, GraphKind::Blueprint, "b"), 11)?;
        let edge = NewGraphEdge {
            project_id,
            graph_kind: GraphKind::Blueprint,
            source_id: a.id,
            target_id: b.id,
            edge_type: "imports".into(),
            metadata_json: None,
        };
        insert_edge(tx, edge.clone(), 12)?;
        assert!(insert_edge(tx, edge, 13).is_err());
        Ok(())
    })
    .unwrap();
}

#[test]
fn foreign_key_constraints_are_enforced() {
    let (db, _) = setup();
    let unknown_project = ProjectId::new();
    db.write(|tx| {
        assert!(insert_node(tx, new_node(unknown_project, GraphKind::Blueprint, "x"), 10).is_err());
        Ok(())
    })
    .unwrap();
}

#[test]
fn graph_kind_parses_only_known_values() {
    assert_eq!(
        "blueprint".parse::<GraphKind>().unwrap(),
        GraphKind::Blueprint
    );
    assert_eq!("live".parse::<GraphKind>().unwrap(), GraphKind::Live);
    assert!("other".parse::<GraphKind>().is_err());
}
