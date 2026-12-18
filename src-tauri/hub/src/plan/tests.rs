use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::Hub;
use crate::clock::FakeClock;
use crate::db::Db;
use crate::ids::{ProjectId, WorkspaceId};
use crate::security::{MemoryStore, Secret};

fn test_hub() -> Hub {
    let db = Db::open_in_memory(&Secret::new([3u8; 32])).unwrap();
    db.migrate(0).unwrap();
    Hub::new(
        db,
        Arc::new(FakeClock::new(1_000)),
        Box::new(MemoryStore::new()),
        std::env::temp_dir(),
    )
}

fn seed_project(hub: &Hub) -> ProjectId {
    let workspace_id = WorkspaceId::new();
    let project_id = ProjectId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO workspaces (id, name, status, created_at, updated_at) VALUES (?1, 'ws', 'active', 0, 0)",
                [workspace_id.to_string()],
            )?;
            tx.execute(
                "INSERT INTO projects (id, workspace_id, name, slug, status, created_at, updated_at)
                 VALUES (?1, ?2, 'proj', 'proj', 'active', 0, 0)",
                rusqlite::params![project_id.to_string(), workspace_id.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    project_id
}

fn fixture_draft() -> PlanDraft {
    serde_json::from_str(include_str!("../../fixtures/plan-v1.json")).unwrap()
}

fn count(hub: &Hub, table: &str) -> i64 {
    hub.db()
        .read(|conn| {
            Ok(
                conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })?,
            )
        })
        .unwrap()
}

#[test]
fn imports_the_fixture_plan() {
    let hub = test_hub();
    let project_id = seed_project(&hub);

    let imported = import(&hub, project_id, fixture_draft()).unwrap();
    assert_eq!(imported.version, 1);
    assert_eq!(imported.stages, 2);
    assert_eq!(imported.phases, 3);
    assert_eq!(imported.tasks, 5);
    assert!(!imported.warnings.is_empty()); // counts are below ingestion targets

    assert_eq!(count(&hub, "stages"), 2);
    assert_eq!(count(&hub, "phases"), 3);
    assert_eq!(count(&hub, "tasks"), 5);
    // repo-init<-ci<-api<-api-tests, api<-ui
    assert_eq!(count(&hub, "task_dependencies"), 4);

    let plan = get(&hub, imported.plan_version_id).unwrap();
    assert_eq!(plan.status, PlanStatus::Draft);
    assert_eq!(plan.project_id, project_id);
    assert_eq!(plan.spec_hash.len(), 64); // sha256 of the draft
}

#[test]
fn import_rejects_unknown_project() {
    let hub = test_hub();
    let err = import(&hub, ProjectId::new(), fixture_draft()).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::PROJECT_NOT_FOUND);
}

#[test]
fn locking_activates_first_stage_and_sets_project_current() {
    let hub = test_hub();
    let project_id = seed_project(&hub);
    let imported = import(&hub, project_id, fixture_draft()).unwrap();
    let mut events = hub.events().subscribe();

    let locked = lock(&hub, imported.plan_version_id, "owner").unwrap();
    assert_eq!(locked.status, PlanStatus::Locked);
    assert_eq!(locked.locked_by.as_deref(), Some("owner"));
    assert!(locked.locked_at.is_some());

    let current: Option<String> = hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT current_plan_version_id FROM projects WHERE id = ?1",
                [project_id.to_string()],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(current, Some(imported.plan_version_id.to_string()));

    let active_stages: i64 = hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM stages WHERE status = 'active'",
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(active_stages, 1);

    let last = events.try_recv().unwrap();
    assert_eq!(last.kind, "plan.locked");
}

#[test]
fn locking_supersedes_the_previous_locked_plan() {
    let hub = test_hub();
    let project_id = seed_project(&hub);
    let first = import(&hub, project_id, fixture_draft()).unwrap();
    lock(&hub, first.plan_version_id, "owner").unwrap();

    let second = import(&hub, project_id, fixture_draft()).unwrap();
    assert_eq!(second.version, 2);
    lock(&hub, second.plan_version_id, "owner").unwrap();

    assert_eq!(
        get(&hub, first.plan_version_id).unwrap().status,
        PlanStatus::Superseded
    );
    assert_eq!(
        get(&hub, second.plan_version_id).unwrap().status,
        PlanStatus::Locked
    );
}

#[test]
fn only_draft_plans_can_be_locked() {
    let hub = test_hub();
    let project_id = seed_project(&hub);
    let imported = import(&hub, project_id, fixture_draft()).unwrap();
    lock(&hub, imported.plan_version_id, "owner").unwrap();

    let err = lock(&hub, imported.plan_version_id, "owner").unwrap_err();
    assert_eq!(err.code(), crate::error::codes::INVALID_INPUT);

    let err = lock(&hub, imported.plan_version_id, "  ").unwrap_err();
    assert_eq!(err.code(), crate::error::codes::INVALID_INPUT);
}

#[test]
fn locked_plan_rejects_raw_definition_edits() {
    let hub = test_hub();
    let project_id = seed_project(&hub);
    let imported = import(&hub, project_id, fixture_draft()).unwrap();
    lock(&hub, imported.plan_version_id, "owner").unwrap();

    let err = hub
        .db()
        .write(|tx| {
            tx.execute("UPDATE tasks SET title = 'changed'", [])?;
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::DB_CONSTRAINT);
    assert!(err.to_string().contains("plan is locked"));
}

#[test]
fn plan_not_found_is_typed() {
    let hub = test_hub();
    let err = get(&hub, crate::ids::PlanVersionId::new()).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::PLAN_NOT_FOUND);
}

#[test]
fn spec_hash_field_overrides_the_computed_hash() {
    let hub = test_hub();
    let project_id = seed_project(&hub);
    let mut draft = fixture_draft();
    draft.spec_hash = Some("explicit-spec-hash".into());
    let imported = import(&hub, project_id, draft).unwrap();
    assert_eq!(
        get(&hub, imported.plan_version_id).unwrap().spec_hash,
        "explicit-spec-hash"
    );
}

#[test]
fn audit_records_import_and_lock() {
    let hub = test_hub();
    let project_id = seed_project(&hub);
    let imported = import(&hub, project_id, fixture_draft()).unwrap();
    lock(&hub, imported.plan_version_id, "owner").unwrap();

    let actions: Vec<String> = hub
        .db()
        .read(|conn| {
            let mut stmt = conn.prepare("SELECT action FROM audit_log ORDER BY seq")?;
            let rows = stmt
                .query_map([], |row| row.get(0))?
                .collect::<Result<Vec<String>, _>>()?;
            Ok(rows)
        })
        .unwrap();
    assert_eq!(
        actions,
        vec!["plan.imported", "plan.locked", "graph.plan_locked"]
    );
}

#[test]
fn payload_json_is_canonical() {
    let value = json!({"b": 2, "a": 1});
    assert_eq!(serde_json::to_string(&value).unwrap(), r#"{"a":1,"b":2}"#);
}
