use std::sync::Arc;

use super::*;
use crate::Hub;
use crate::clock::FakeClock;
use crate::db::Db;
use crate::security::{MemoryStore, Secret};

fn test_hub() -> Hub {
    let db = Db::open_in_memory(&Secret::new([2u8; 32])).unwrap();
    db.migrate(0).unwrap();
    Hub::new(
        db,
        Arc::new(FakeClock::new(500)),
        Box::new(MemoryStore::new()),
        std::env::temp_dir(),
    )
}

fn workspace(hub: &Hub) -> crate::ids::WorkspaceId {
    crate::workspace::create(
        hub,
        crate::workspace::CreateWorkspace {
            name: "ws".into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id
}

#[test]
fn computer_scope_round_trips_and_updates() {
    let hub = test_hub();
    let key = "hub.port";

    assert_eq!(get(&hub, Scope::Computer, None, key).unwrap(), None);

    set(&hub, Scope::Computer, None, key, serde_json::json!(8765)).unwrap();
    assert_eq!(
        get(&hub, Scope::Computer, None, key).unwrap(),
        Some(serde_json::json!(8765))
    );

    // Upsert with a NULL scope_id must update, not duplicate.
    set(&hub, Scope::Computer, None, key, serde_json::json!(9000)).unwrap();
    assert_eq!(
        get(&hub, Scope::Computer, None, key).unwrap(),
        Some(serde_json::json!(9000))
    );
    let count: i64 = hub
        .db()
        .read(|conn| {
            Ok(conn
                .query_row("SELECT count(*) FROM settings", [], |r| r.get(0))
                .unwrap())
        })
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn scopes_are_validated() {
    let hub = test_hub();

    let err = set(&hub, Scope::Computer, Some("x"), "k", serde_json::json!(1)).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::INVALID_INPUT);

    let err = set(&hub, Scope::Workspace, None, "k", serde_json::json!(1)).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::INVALID_INPUT);

    let err = set(
        &hub,
        Scope::Workspace,
        Some(&crate::ids::WorkspaceId::new().to_string()),
        "k",
        serde_json::json!(1),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::WORKSPACE_NOT_FOUND);

    let err = set(
        &hub,
        Scope::Project,
        Some("nope"),
        "k",
        serde_json::json!(1),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::INVALID_INPUT);
}

#[test]
fn workspace_scope_works_for_an_existing_workspace() {
    let hub = test_hub();
    let id = workspace(&hub);
    set(
        &hub,
        Scope::Workspace,
        Some(&id.to_string()),
        "git.branch_prefix",
        serde_json::json!("hierarchy/"),
    )
    .unwrap();
    assert_eq!(
        get(
            &hub,
            Scope::Workspace,
            Some(&id.to_string()),
            "git.branch_prefix"
        )
        .unwrap(),
        Some(serde_json::json!("hierarchy/"))
    );
}

#[test]
fn keys_are_validated() {
    let hub = test_hub();
    for key in ["", "has space", "bad/slash", &"x".repeat(201)] {
        let err = set(&hub, Scope::Computer, None, key, serde_json::json!(1)).unwrap_err();
        assert_eq!(
            err.code(),
            crate::error::codes::INVALID_INPUT,
            "key {key:?}"
        );
        assert!(get(&hub, Scope::Computer, None, key).is_err());
    }
}

#[test]
fn changes_are_audited_without_the_value() {
    let hub = test_hub();
    set(
        &hub,
        Scope::Computer,
        None,
        "providers.api_key",
        serde_json::json!("sk-should-not-be-stored-in-audit"),
    )
    .unwrap();

    hub.db()
        .read(|conn| {
            let (action, payload): (String, String) = conn.query_row(
                "SELECT action, payload_json FROM audit_log ORDER BY seq DESC LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            assert_eq!(action, "setting.changed");
            assert!(payload.contains("providers.api_key"));
            assert!(!payload.contains("sk-should-not-be-stored-in-audit"));
            Ok(())
        })
        .unwrap();
}

#[test]
fn scope_parses_only_known_values() {
    assert_eq!("computer".parse::<Scope>().unwrap(), Scope::Computer);
    assert_eq!("workspace".parse::<Scope>().unwrap(), Scope::Workspace);
    assert_eq!("project".parse::<Scope>().unwrap(), Scope::Project);
    assert!("global".parse::<Scope>().is_err());
}
