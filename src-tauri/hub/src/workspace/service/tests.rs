use std::sync::Arc;

use super::*;
use crate::audit::{ActorType, AuditFilter, Page};
use crate::clock::FakeClock;
use crate::db::Db;
use crate::events::HubEvent;
use crate::security::{MemoryStore, Secret};

fn test_hub() -> (Hub, Arc<FakeClock>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open_in_memory(&Secret::new([1u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let clock = Arc::new(FakeClock::new(1_000));
    let hub = Hub::new(
        db,
        clock.clone(),
        Box::new(MemoryStore::new()),
        dir.path().to_path_buf(),
    );
    (hub, clock, dir)
}

fn audit_actions(hub: &Hub) -> Vec<String> {
    hub.db()
        .read(|conn| {
            let mut stmt = conn.prepare("SELECT action FROM audit_log ORDER BY seq")?;
            let rows = stmt
                .query_map([], |row| row.get(0))?
                .collect::<Result<Vec<String>, _>>()?;
            Ok(rows)
        })
        .unwrap()
}

fn input(name: &str) -> CreateWorkspace {
    CreateWorkspace {
        name: name.into(),
        ..Default::default()
    }
}

#[test]
fn creates_lists_and_gets_workspaces() {
    let (hub, _clock, _dir) = test_hub();
    let workspace = create(&hub, input("  Alpha  ")).unwrap();
    assert_eq!(workspace.name, "Alpha");
    assert_eq!(workspace.status, WorkspaceStatus::Active);
    assert!(workspace.last_opened_at.is_none());

    assert_eq!(list(&hub, false).unwrap().len(), 1);
    assert_eq!(get(&hub, workspace.id).unwrap(), workspace);
}

#[test]
fn names_are_validated_and_unique_case_insensitively() {
    let (hub, _clock, _dir) = test_hub();
    create(&hub, input("Alpha")).unwrap();

    let dup = create(&hub, input("alpha")).unwrap_err();
    assert_eq!(dup.code(), crate::error::codes::WORKSPACE_NAME_TAKEN);

    let empty = create(&hub, input("   ")).unwrap_err();
    assert_eq!(empty.code(), crate::error::codes::INVALID_INPUT);

    let too_long = create(&hub, input(&"x".repeat(MAX_NAME_LEN + 1))).unwrap_err();
    assert_eq!(too_long.code(), crate::error::codes::INVALID_INPUT);

    // 80 characters exactly is fine.
    create(&hub, input(&"y".repeat(MAX_NAME_LEN))).unwrap();
}

#[test]
fn renames_and_rejects_conflicts() {
    let (hub, _clock, _dir) = test_hub();
    let a = create(&hub, input("A")).unwrap();
    let _b = create(&hub, input("B")).unwrap();

    let renamed = rename(&hub, a.id, " A2 ").unwrap();
    assert_eq!(renamed.name, "A2");

    let err = rename(&hub, a.id, "b").unwrap_err();
    assert_eq!(err.code(), crate::error::codes::WORKSPACE_NAME_TAKEN);

    let missing = rename(&hub, WorkspaceId::new(), "C").unwrap_err();
    assert_eq!(missing.code(), crate::error::codes::WORKSPACE_NOT_FOUND);

    // Renaming to the same name (same workspace) is allowed.
    rename(&hub, a.id, "A2").unwrap();
}

#[test]
fn archives_hides_and_unarchives() {
    let (hub, _clock, _dir) = test_hub();
    let workspace = create(&hub, input("A")).unwrap();

    let archived = archive(&hub, workspace.id).unwrap();
    assert_eq!(archived.status, WorkspaceStatus::Archived);
    assert!(list(&hub, false).unwrap().is_empty());
    assert_eq!(list(&hub, true).unwrap().len(), 1);

    let opened = open(&hub, workspace.id).unwrap_err();
    assert_eq!(opened.code(), crate::error::codes::INVALID_INPUT);

    let active = unarchive(&hub, workspace.id).unwrap();
    assert_eq!(active.status, WorkspaceStatus::Active);
    assert_eq!(list(&hub, false).unwrap().len(), 1);
}

#[test]
fn open_sets_last_opened_and_current_workspace_setting() {
    let (hub, _clock, _dir) = test_hub();
    let workspace = create(&hub, input("A")).unwrap();

    let opened = open(&hub, workspace.id).unwrap();
    assert_eq!(opened.last_opened_at, Some(1_000));

    let current = settings::get(
        &hub,
        settings::Scope::Computer,
        None,
        settings::CURRENT_WORKSPACE_KEY,
    )
    .unwrap();
    assert_eq!(current, Some(serde_json::json!(workspace.id.to_string())));
}

#[test]
fn recent_orders_by_last_opened() {
    let (hub, clock, _dir) = test_hub();
    let a = create(&hub, input("A")).unwrap();
    let b = create(&hub, input("B")).unwrap();

    open(&hub, a.id).unwrap();
    clock.advance(10);
    open(&hub, b.id).unwrap();
    clock.advance(10);
    open(&hub, a.id).unwrap();

    let latest = recent(&hub, None).unwrap();
    assert_eq!(latest[0].id, a.id);
    assert_eq!(latest[1].id, b.id);

    let limited = recent(&hub, Some(1)).unwrap();
    assert_eq!(limited.len(), 1);
}

#[test]
fn root_path_is_validated_and_canonicalized() {
    let (hub, _clock, dir) = test_hub();
    let outside = tempfile::tempdir().unwrap();

    let with_root = create(
        &hub,
        CreateWorkspace {
            name: "with-root".into(),
            root_path: Some(outside.path().to_string_lossy().into_owned()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(with_root.root_path.is_some());

    let missing = create(
        &hub,
        CreateWorkspace {
            name: "missing".into(),
            root_path: Some(dir.path().join("nope").to_string_lossy().into_owned()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(missing.code(), crate::error::codes::INVALID_INPUT);

    let file = dir.path().join("file.txt");
    std::fs::write(&file, "x").unwrap();
    let not_dir = create(
        &hub,
        CreateWorkspace {
            name: "file".into(),
            root_path: Some(file.to_string_lossy().into_owned()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(not_dir.code(), crate::error::codes::INVALID_INPUT);
}

#[test]
fn root_path_inside_data_dir_is_rejected() {
    let (hub, _clock, dir) = test_hub();
    let inside = dir.path().join("nested").join("workspace");
    std::fs::create_dir_all(&inside).unwrap();

    let err = create(
        &hub,
        CreateWorkspace {
            name: "inside".into(),
            root_path: Some(inside.to_string_lossy().into_owned()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::INVALID_INPUT);
    assert!(err.to_string().contains("data directory"));
}

#[test]
fn every_mutation_writes_an_audit_row() {
    let (hub, _clock, _dir) = test_hub();
    let workspace = create(&hub, input("A")).unwrap();
    rename(&hub, workspace.id, "B").unwrap();
    open(&hub, workspace.id).unwrap();
    archive(&hub, workspace.id).unwrap();
    unarchive(&hub, workspace.id).unwrap();

    assert_eq!(
        audit_actions(&hub),
        vec![
            "workspace.created",
            "workspace.renamed",
            "setting.changed",
            "workspace.opened",
            "workspace.archived",
            "workspace.unarchived",
        ]
    );

    let records = hub
        .db()
        .read(|conn| {
            crate::audit::list(
                conn,
                &AuditFilter::default(),
                Page {
                    limit: 50,
                    offset: 0,
                },
            )
        })
        .unwrap();
    assert!(records.iter().all(|r| r.actor_type == ActorType::Human));
}

#[test]
fn events_are_published_after_mutations() {
    let (hub, _clock, _dir) = test_hub();
    let mut rx = hub.events().subscribe();

    let workspace = create(&hub, input("A")).unwrap();
    let event: HubEvent = rx.try_recv().unwrap();
    assert_eq!(event.kind, "workspace.created");
    assert_eq!(event.seq, 1);
    assert_eq!(event.workspace_id, Some(workspace.id.to_string()));
    assert_eq!(
        event.entity,
        crate::events::EntityRef::new("workspace", workspace.id.to_string())
    );
}

#[test]
fn get_returns_not_found_for_unknown_ids() {
    let (hub, _clock, _dir) = test_hub();
    let err = get(&hub, WorkspaceId::new()).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::WORKSPACE_NOT_FOUND);
}
