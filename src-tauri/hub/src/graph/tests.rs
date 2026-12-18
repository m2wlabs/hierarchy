use std::sync::Arc;

use rusqlite::params;
use serde_json::json;

use crate::Hub;
use crate::actor::Actor;
use crate::clock::FakeClock;
use crate::db::Db;
use crate::error::{HubError, codes};
use crate::ids::{GraphNodeId, ProjectId, TaskId};
use crate::security::{MemoryStore, Secret};
use crate::tier::Tier;

use super::drift;
use super::repo::{self, GraphKind, NewCanvasNode, NewGraphNode};
use super::service;
use super::sync;

fn git(dir: &std::path::Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn setup_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    git(dir.path(), &["config", "user.email", "t@example.com"]);
    git(dir.path(), &["config", "user.name", "Test"]);
    std::fs::create_dir_all(dir.path().join("src/api")).unwrap();
    std::fs::create_dir_all(dir.path().join("src/jobs")).unwrap();
    std::fs::write(dir.path().join("src/api/users.rs"), "pub fn list() {}\n").unwrap();
    std::fs::write(dir.path().join("src/jobs/worker.rs"), "pub fn run() {}\n").unwrap();
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "init"]);
    dir
}

fn setup_hub() -> (tempfile::TempDir, Arc<Hub>, ProjectId) {
    let data = tempfile::tempdir().unwrap();
    let repo = setup_repo();
    let db = Db::open_in_memory(&Secret::new([31u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let hub = Arc::new(Hub::new(
        db,
        Arc::new(FakeClock::new(10_000)),
        Box::new(MemoryStore::new()),
        data.path().to_path_buf(),
    ));
    let ws = crate::workspace::create(
        &hub,
        crate::workspace::CreateWorkspace {
            name: "ws".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let project = crate::project::create(
        &hub,
        crate::project::NewProject {
            workspace_id: ws.id,
            name: "Proj".into(),
            repo_path: repo.path().to_string_lossy().into_owned(),
            base_branch: None,
        },
    )
    .unwrap();
    // Keep repo alive for the duration of the test.
    std::mem::forget(repo);
    (data, hub, project.id)
}

fn blueprint_node(
    hub: &Hub,
    project_id: ProjectId,
    label: &str,
    zoom: i64,
    globs: &str,
) -> GraphNodeId {
    let node = hub
        .db()
        .write(|tx| {
            repo::insert_canvas_node(
                tx,
                NewCanvasNode {
                    project_id,
                    graph_kind: GraphKind::Blueprint,
                    node_type: if zoom == 0 { "system" } else { "module" }.into(),
                    label: label.into(),
                    parent_id: None,
                    path: None,
                    plan_task_id: None,
                    status: Some("approved".into()),
                    metadata_json: None,
                    zoom_level: zoom,
                    lane: Some(if zoom == 0 { "api" } else { "service" }.into()),
                    icon_library: None,
                    icon_name: None,
                    icon_palette: false,
                    pinned: false,
                    mapped_state: None,
                    blueprint_node_id: None,
                    path_globs_json: Some(globs.into()),
                    contract_kind: None,
                    agent_id: None,
                    phase_id: None,
                    updated_by: Some("human".into()),
                },
                10,
            )
        })
        .unwrap();
    node.id
}

#[test]
fn migration_extends_graph_and_blocks_snapshot_mutation() {
    let (_data, hub, project_id) = setup_hub();
    let plan_id = "00000000-0000-7000-8000-000000000001";
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO plan_versions (id, project_id, version, spec_hash, status, created_at)
                 VALUES (?1, ?2, 1, 'hash', 'locked', 10)",
                params![plan_id, project_id.to_string()],
            )?;
            tx.execute(
                "INSERT INTO graph_snapshots
                    (id, project_id, plan_version_id, nodes_json, edges_json, checksum_sha256, locked_by, locked_at)
                 VALUES ('snap-1', ?1, ?2, '[]', '[]', 'abc', 'human', 10)",
                params![project_id.to_string(), plan_id],
            )?;
            Ok(())
        })
        .unwrap();
    let update = hub.db().write(|tx| {
        tx.execute(
            "UPDATE graph_snapshots SET checksum_sha256 = 'x' WHERE id = 'snap-1'",
            [],
        )?;
        Ok(())
    });
    assert!(update.is_err(), "snapshot update must abort");
    let delete = hub.db().write(|tx| {
        tx.execute("DELETE FROM graph_snapshots WHERE id = 'snap-1'", [])?;
        Ok(())
    });
    assert!(delete.is_err(), "snapshot delete must abort");

    // CRUD roundtrip for all four zoom levels and extended edge fields.
    let z0 = blueprint_node(&hub, project_id, "API", 0, r#"["src/api/**"]"#);
    let z1 = hub
        .db()
        .write(|tx| {
            repo::insert_canvas_node(
                tx,
                NewCanvasNode {
                    project_id,
                    graph_kind: GraphKind::Blueprint,
                    node_type: "module".into(),
                    label: "Users".into(),
                    parent_id: Some(z0),
                    path: None,
                    plan_task_id: None,
                    status: None,
                    metadata_json: None,
                    zoom_level: 1,
                    lane: Some("api".into()),
                    icon_library: Some("core".into()),
                    icon_name: Some("rest-api".into()),
                    icon_palette: false,
                    pinned: false,
                    mapped_state: None,
                    blueprint_node_id: None,
                    path_globs_json: None,
                    contract_kind: None,
                    agent_id: None,
                    phase_id: None,
                    updated_by: Some("human".into()),
                },
                11,
            )
        })
        .unwrap()
        .id;
    let z2 = hub
        .db()
        .write(|tx| {
            repo::insert_canvas_node(
                tx,
                NewCanvasNode {
                    project_id,
                    graph_kind: GraphKind::Live,
                    node_type: "file".into(),
                    label: "users.rs".into(),
                    parent_id: None,
                    path: Some("src/api/users.rs".into()),
                    plan_task_id: None,
                    status: Some("approved".into()),
                    metadata_json: None,
                    zoom_level: 2,
                    lane: None,
                    icon_library: None,
                    icon_name: None,
                    icon_palette: false,
                    pinned: false,
                    mapped_state: Some("mapped".into()),
                    blueprint_node_id: Some(z0),
                    path_globs_json: None,
                    contract_kind: None,
                    agent_id: None,
                    phase_id: None,
                    updated_by: Some("system".into()),
                },
                12,
            )
        })
        .unwrap()
        .id;
    let z3 = hub
        .db()
        .write(|tx| {
            repo::insert_canvas_node(
                tx,
                NewCanvasNode {
                    project_id,
                    graph_kind: GraphKind::Live,
                    node_type: "contract".into(),
                    label: "GET /users".into(),
                    parent_id: Some(z2),
                    path: None,
                    plan_task_id: None,
                    status: Some("approved".into()),
                    metadata_json: None,
                    zoom_level: 3,
                    lane: Some("api".into()),
                    icon_library: None,
                    icon_name: None,
                    icon_palette: false,
                    pinned: false,
                    mapped_state: Some("mapped".into()),
                    blueprint_node_id: None,
                    path_globs_json: None,
                    contract_kind: Some("api_route".into()),
                    agent_id: None,
                    phase_id: None,
                    updated_by: Some("leader".into()),
                },
                13,
            )
        })
        .unwrap()
        .id;
    let fetched = hub
        .db()
        .read(|conn| {
            Ok((
                repo::get_node(conn, z1)?.unwrap(),
                repo::get_node(conn, z3)?.unwrap(),
            ))
        })
        .unwrap();
    assert_eq!(fetched.0.zoom_level, 1);
    assert_eq!(fetched.1.contract_kind.as_deref(), Some("api_route"));
}

#[test]
fn manifest_sync_maps_globbed_files_and_marks_unmapped() {
    let (_data, hub, project_id) = setup_hub();
    blueprint_node(&hub, project_id, "API", 0, r#"["src/api/**"]"#);
    let task_id = TaskId::new();
    // Create a real task row so sync_merged_task can look it up.
    let (stage_id, phase_id) = {
        let plan_id = "00000000-0000-7000-8000-000000000010";
        let stage_id = crate::ids::StageId::new().to_string();
        let phase_id = crate::ids::PhaseId::new().to_string();
        hub.db()
            .write(|tx| {
                tx.execute(
                    "INSERT INTO plan_versions (id, project_id, version, spec_hash, status, created_at)
                     VALUES (?1, ?2, 1, 'h', 'draft', 10)",
                    params![plan_id, project_id.to_string()],
                )?;
                tx.execute(
                    "UPDATE projects SET current_plan_version_id = ?2 WHERE id = ?1",
                    params![project_id.to_string(), plan_id],
                )?;
                tx.execute(
                    "INSERT INTO stages (id, plan_version_id, ordinal, name, status) VALUES (?1, ?2, 1, 'S', 'active')",
                    params![stage_id, plan_id],
                )?;
                tx.execute(
                    "INSERT INTO phases (id, stage_id, ordinal, name, status) VALUES (?1, ?2, 1, 'P', 'active')",
                    params![phase_id, stage_id],
                )?;
                tx.execute(
                    "INSERT INTO tasks (id, phase_id, ordinal, title, state, merge_status, min_tier, created_at, updated_at)
                     VALUES (?1, ?2, 1, 'T', 'approved', 'merged', 'worker', 10, 10)",
                    params![task_id.to_string(), phase_id],
                )?;
                Ok(())
            })
            .unwrap();
        (stage_id, phase_id)
    };
    let _ = stage_id;
    let count = sync::sync_merged_task(
        &hub,
        task_id,
        &[
            "M\tsrc/api/users.rs".to_string(),
            "A\tsrc/jobs/worker.rs".to_string(),
        ],
    )
    .unwrap();
    assert_eq!(count, 2);
    let nodes = hub
        .db()
        .read(|conn| repo::list_nodes(conn, project_id, GraphKind::Live))
        .unwrap();
    let api_file = nodes
        .iter()
        .find(|n| n.path.as_deref() == Some("src/api/users.rs"))
        .unwrap();
    assert_eq!(api_file.mapped_state, "mapped");
    assert!(api_file.blueprint_node_id.is_some());
    assert!(api_file.parent_id.is_some());
    let job_file = nodes
        .iter()
        .find(|n| n.path.as_deref() == Some("src/jobs/worker.rs"))
        .unwrap();
    assert_eq!(job_file.mapped_state, "unmapped");

    // Phase freshness gate: unmapped blocks phase completion.
    let err = hub
        .db()
        .read(|conn| crate::state::advance::ensure_phase_complete_allowed(conn, &phase_id))
        .unwrap_err();
    assert_eq!(err.code(), codes::CANVAS_UNMAPPED_FILES);
    // Leader maps the file with anti-fake path verification.
    let leader = Actor::agent("00000000-0000-7000-8000-0000000000aa", Tier::Leader);
    let worker = Actor::agent("00000000-0000-7000-8000-0000000000bb", Tier::Worker);
    assert!(matches!(
        service::upsert_node_json(
            &hub,
            project_id,
            GraphKind::Live,
            &json!({ "label": "Bad", "zoom_level": 2, "path": "does/not/exist.rs" }),
            &leader,
        ),
        Err(HubError::CanvasFileNotFound { .. })
    ));
    assert!(matches!(
        service::sync_live_map(
            &hub,
            project_id,
            &json!({ "nodes": [{ "label": "X", "zoom_level": 2, "path": "fake/file.rs" }] }),
            &leader,
        ),
        Err(HubError::CanvasFileNotFound { .. })
    ));
    // Worker cannot map live; leader can.
    let mapped = service::sync_live_map(
        &hub,
        project_id,
        &json!({
            "map_files": [{ "id": job_file.id.to_string(), "parent_id": api_file.parent_id.unwrap().to_string() }]
        }),
        &leader,
    )
    .unwrap();
    assert_eq!(mapped["unmapped"], 0);
    assert!(matches!(
        service::sync_live_map(
            &hub,
            project_id,
            &json!({ "map_files": [{ "id": job_file.id.to_string() }] }),
            &worker,
        ),
        Err(HubError::Forbidden { .. })
    ));
    hub.db()
        .read(|conn| crate::state::advance::ensure_phase_complete_allowed(conn, &phase_id))
        .unwrap();
    // Phase completes now that all tasks are approved+merged and no file is unmapped.
    let report = hub
        .db()
        .write(|tx| {
            crate::state::advance::advance_in_tx(
                tx,
                "00000000-0000-7000-8000-000000000010".parse().unwrap(),
                20,
            )
        })
        .unwrap();
    assert!(report.phases_completed.contains(&phase_id));
}

#[test]
fn forbidden_live_edge_blocks_merge_and_change_order_resolves_it() {
    let (_data, hub, project_id) = setup_hub();
    let plan_id = "00000000-0000-7000-8000-000000000020";
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO plan_versions (id, project_id, version, spec_hash, status, created_at)
                 VALUES (?1, ?2, 1, 'h', 'locked', 10)",
                params![plan_id, project_id.to_string()],
            )?;
            tx.execute(
                "UPDATE projects SET current_plan_version_id = ?2 WHERE id = ?1",
                params![project_id.to_string(), plan_id],
            )?;
            Ok(())
        })
        .unwrap();
    let api = blueprint_node(&hub, project_id, "API", 0, r#"["src/api/**"]"#);
    let jobs = blueprint_node(&hub, project_id, "Jobs", 0, r#"["src/jobs/**"]"#);
    let live_a = hub
        .db()
        .write(|tx| {
            repo::insert_canvas_node(
                tx,
                NewCanvasNode {
                    project_id,
                    graph_kind: GraphKind::Live,
                    node_type: "file".into(),
                    label: "users.rs".into(),
                    parent_id: None,
                    path: Some("src/api/users.rs".into()),
                    plan_task_id: None,
                    status: Some("approved".into()),
                    metadata_json: None,
                    zoom_level: 2,
                    lane: None,
                    icon_library: None,
                    icon_name: None,
                    icon_palette: false,
                    pinned: false,
                    mapped_state: Some("mapped".into()),
                    blueprint_node_id: Some(api),
                    path_globs_json: None,
                    contract_kind: None,
                    agent_id: None,
                    phase_id: None,
                    updated_by: Some("leader".into()),
                },
                10,
            )
        })
        .unwrap();
    let live_b = hub
        .db()
        .write(|tx| {
            repo::insert_canvas_node(
                tx,
                NewCanvasNode {
                    project_id,
                    graph_kind: GraphKind::Live,
                    node_type: "file".into(),
                    label: "worker.rs".into(),
                    parent_id: None,
                    path: Some("src/jobs/worker.rs".into()),
                    plan_task_id: None,
                    status: Some("approved".into()),
                    metadata_json: None,
                    zoom_level: 2,
                    lane: None,
                    icon_library: None,
                    icon_name: None,
                    icon_palette: false,
                    pinned: false,
                    mapped_state: Some("mapped".into()),
                    blueprint_node_id: Some(jobs),
                    path_globs_json: None,
                    contract_kind: None,
                    agent_id: None,
                    phase_id: None,
                    updated_by: Some("leader".into()),
                },
                11,
            )
        })
        .unwrap();
    let leader = Actor::agent("00000000-0000-7000-8000-0000000000aa", Tier::Leader);
    // No blueprint edge between API and Jobs: forbidden live edge is recorded.
    let edge = service::upsert_edge_json(
        &hub,
        project_id,
        GraphKind::Live,
        &json!({
            "source_id": live_a.id.to_string(),
            "target_id": live_b.id.to_string(),
            "edge_type": "calls"
        }),
        &leader,
    );
    assert!(matches!(edge, Err(HubError::ArchitectureDrift { .. })));
    let task_id = TaskId::new();
    let outcome = drift::run_drift_check(&hub, project_id, Some(task_id)).unwrap();
    assert_eq!(outcome.violations.len(), 1);
    assert_eq!(outcome.violations[0].kind, "forbidden_edge");
    let blocked = drift::ensure_merge_allowed(&hub, project_id, task_id, &[]);
    assert_eq!(blocked.unwrap_err().code(), codes::ARCHITECTURE_DRIFT);
    let edges = hub
        .db()
        .read(|conn| repo::list_edges(conn, project_id, GraphKind::Live))
        .unwrap();
    assert_eq!(edges[0].drift_status, "forbidden");

    // Leader proposes a change order; leader cannot approve it; human can.
    let proposal = json!({
        "add_edges": [{ "source_id": api.to_string(), "target_id": jobs.to_string(), "edge_type": "calls", "label": "enqueue" }]
    });
    let order =
        drift::propose_change_order(&hub, project_id, "API enqueues jobs", proposal, &leader)
            .unwrap();
    let order_id = order["id"].as_str().unwrap().to_string();
    let leader_apply = drift::apply_change_order(&hub, &order_id, true, Some("self"), &leader);
    assert!(matches!(leader_apply, Err(HubError::Forbidden { .. })));
    drift::apply_change_order(&hub, &order_id, true, Some("approved"), &Actor::human()).unwrap();
    let open = hub
        .db()
        .read(|conn| drift::open_violations(conn, project_id, None))
        .unwrap();
    assert!(open.is_empty());
    let rows = hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM graph_drift_violations WHERE status = 'amended_by_change_order'",
                [],
                |row| row.get::<_, i64>(0),
            )?)
        })
        .unwrap();
    assert_eq!(rows, 1);
    let snapshots = hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM graph_snapshots WHERE project_id = ?1",
                params![project_id.to_string()],
                |row| row.get::<_, i64>(0),
            )?)
        })
        .unwrap();
    assert_eq!(snapshots, 1);
    // After the legal edge exists, the live edge is allowed and fixed.
    let outcome = drift::run_drift_check(&hub, project_id, None).unwrap();
    assert!(outcome.violations.is_empty());
}

#[test]
fn worker_cannot_edit_blueprint_and_icon_upload_is_sanitized() {
    let (_data, hub, project_id) = setup_hub();
    let worker = Actor::agent("00000000-0000-7000-8000-0000000000cc", Tier::Worker);
    let err = service::upsert_node_json(
        &hub,
        project_id,
        GraphKind::Blueprint,
        &json!({ "label": "API", "zoom_level": 0 }),
        &worker,
    )
    .unwrap_err();
    assert!(matches!(err, HubError::Forbidden { .. }));
    let icon = service::upload_icon_json(
        &hub,
        "custom-shield",
        r#"<svg viewBox="0 0 24 24"><script>alert(1)</script><path d="M2 2h20v20H2z" onload="x()"/></svg>"#,
        &Actor::human(),
    )
    .unwrap();
    assert!(!icon.svg_body.as_deref().unwrap().contains("script"));
}

#[test]
fn paint_boxes_keep_old_repo_api_compatible() {
    let (_data, hub, project_id) = setup_hub();
    let node = hub
        .db()
        .write(|tx| {
            repo::insert_node(
                tx,
                NewGraphNode {
                    project_id,
                    graph_kind: GraphKind::Blueprint,
                    node_type: "module".into(),
                    label: "legacy".into(),
                    parent_id: None,
                    path: None,
                    plan_task_id: None,
                    status: None,
                    metadata_json: None,
                },
                10,
            )
        })
        .unwrap();
    assert_eq!(node.zoom_level, 0);
    assert_eq!(node.mapped_state, "mapped");
}
