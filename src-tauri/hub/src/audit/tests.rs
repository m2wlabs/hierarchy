use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::db::Db;
use crate::ids::WorkspaceId;
use crate::security::Secret;

fn setup() -> Db {
    let db = Db::open_in_memory(&Secret::new([1u8; 32])).unwrap();
    db.migrate(0).unwrap();
    db
}

fn entry(ts: i64, action: &str) -> AuditEntry {
    AuditEntry::new(ts, ActorType::System, action, "app")
}

fn all_records(db: &Db) -> Vec<AuditRecord> {
    db.read(|conn| {
        list(
            conn,
            &AuditFilter::default(),
            Page {
                limit: 500,
                offset: 0,
            },
        )
    })
    .unwrap()
    .into_iter()
    .rev()
    .collect()
}

#[test]
fn first_record_starts_at_genesis() {
    let db = setup();
    let record = db
        .write(|tx| append(tx, entry(10, "app.first_run")))
        .unwrap();
    assert_eq!(record.prev_hash, GENESIS_PREV_HASH);
    assert_eq!(record.seq, 1);
}

#[test]
fn chain_links_records_and_verifies() {
    let db = setup();
    let records: Vec<AuditRecord> = (0..5)
        .map(|i| {
            db.write(|tx| append(tx, entry(i, "task.transition")))
                .unwrap()
        })
        .collect();
    for pair in records.windows(2) {
        assert_eq!(pair[1].prev_hash, pair[0].hash);
    }

    let report = db
        .read(|conn| verify_chain(conn, AuditRange::default()))
        .unwrap();
    assert_eq!(
        report,
        VerifyReport {
            ok: true,
            checked: 5,
            first_bad_seq: None
        }
    );
}

#[test]
fn list_filters_and_paginates() {
    let db = setup();
    let workspace = WorkspaceId::new();
    db.write(|tx| {
        append(tx, entry(10, "workspace.created"))?;
        append(tx, entry(11, "workspace.renamed").workspace(workspace))?;
        append(tx, entry(12, "workspace.created").workspace(workspace))?;
        Ok(())
    })
    .unwrap();

    db.read(|conn| {
        let all = list(
            conn,
            &AuditFilter::default(),
            Page {
                limit: 10,
                offset: 0,
            },
        )?;
        assert_eq!(all.len(), 3);
        // newest first
        assert_eq!(all[0].seq, 3);

        let created = list(
            conn,
            &AuditFilter {
                action: Some("workspace.created".into()),
                ..Default::default()
            },
            Page {
                limit: 10,
                offset: 0,
            },
        )?;
        assert_eq!(created.len(), 2);

        let by_workspace = list(
            conn,
            &AuditFilter {
                workspace_id: Some(workspace),
                ..Default::default()
            },
            Page {
                limit: 10,
                offset: 0,
            },
        )?;
        assert_eq!(by_workspace.len(), 2);

        let page = list(
            conn,
            &AuditFilter::default(),
            Page {
                limit: 1,
                offset: 1,
            },
        )?;
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].seq, 2);

        assert_eq!(count(conn, &AuditFilter::default())?, 3);
        Ok(())
    })
    .unwrap();
}

#[test]
fn concurrent_appends_do_not_fork_the_chain() {
    let db = Arc::new(setup());
    std::thread::scope(|scope| {
        for thread_no in 0..4 {
            let db = Arc::clone(&db);
            scope.spawn(move || {
                for i in 0..25 {
                    db.write(|tx| append(tx, entry(i, &format!("thread.{thread_no}.{i}"))))
                        .unwrap();
                }
            });
        }
    });

    let report = db
        .read(|conn| verify_chain(conn, AuditRange::default()))
        .unwrap();
    assert_eq!(report.checked, 100);
    assert!(report.ok);
}

#[test]
fn tampering_is_detected_at_the_exact_seq() {
    let db = setup();
    for i in 0..5 {
        db.write(|tx| append(tx, entry(i, "task.transition")))
            .unwrap();
    }

    // Test-only raw access: drop the guard triggers, then flip stored bytes.
    db.write(|tx| {
        tx.execute_batch(
            "DROP TRIGGER audit_log_no_update;
             UPDATE audit_log SET payload_json = '{\"tampered\":true}' WHERE seq = 3;",
        )?;
        Ok(())
    })
    .unwrap();

    let report = db
        .read(|conn| verify_chain(conn, AuditRange::default()))
        .unwrap();
    assert_eq!(
        report,
        VerifyReport {
            ok: false,
            checked: 3,
            first_bad_seq: Some(3)
        }
    );
}

#[test]
fn range_verification_ignores_tampering_outside_the_range() {
    let db = setup();
    for i in 0..5 {
        db.write(|tx| append(tx, entry(i, "task.transition")))
            .unwrap();
    }
    db.write(|tx| {
        tx.execute_batch(
            "DROP TRIGGER audit_log_no_update;
             UPDATE audit_log SET action = 'tampered' WHERE seq = 2;",
        )?;
        Ok(())
    })
    .unwrap();

    let report = db
        .read(|conn| {
            verify_chain(
                conn,
                AuditRange {
                    from_seq: Some(3),
                    to_seq: None,
                },
            )
        })
        .unwrap();
    assert!(report.ok);
    assert_eq!(report.checked, 3);
}

#[test]
fn update_and_delete_are_blocked_by_triggers() {
    let db = setup();
    db.write(|tx| append(tx, entry(10, "app.first_run")))
        .unwrap();

    let update = db.write(|tx| {
        tx.execute("UPDATE audit_log SET action = 'changed' WHERE seq = 1", [])?;
        Ok(())
    });
    assert!(update.is_err());

    let delete = db.write(|tx| {
        tx.execute("DELETE FROM audit_log WHERE seq = 1", [])?;
        Ok(())
    });
    assert!(delete.is_err());

    assert_eq!(all_records(&db).len(), 1);
}

#[test]
fn payload_is_redacted_before_storage_and_hashing() {
    let db = setup();
    let record = db
        .write(|tx| {
            append(
                tx,
                entry(10, "agent.token").payload(json!({
                    "name": "worker-1",
                    "api_key": "plain-value",
                    "nested": { "Authorization": "Bearer abc", "keep": "visible" },
                    "list": ["sk-1234567890abcdef", "ordinary"],
                    "count": 3
                })),
            )
        })
        .unwrap();

    assert_eq!(record.payload["api_key"], "***");
    assert_eq!(record.payload["nested"]["Authorization"], "***");
    assert_eq!(record.payload["nested"]["keep"], "visible");
    assert_eq!(record.payload["list"][0], "***");
    assert_eq!(record.payload["list"][1], "ordinary");
    assert_eq!(record.payload["count"], 3);

    let stored = all_records(&db);
    assert_eq!(stored[0].payload, record.payload);
    assert!(!stored[0].payload.to_string().contains("sk-1234"));
    assert!(!stored[0].payload.to_string().contains("plain-value"));
}

#[test]
fn redact_handles_keys_casing_and_patterns() {
    assert_eq!(
        redact(json!({"API_TOKEN": "x"})),
        json!({"API_TOKEN": "***"})
    );
    assert_eq!(
        redact(json!({"myPassword": "x"})),
        json!({"myPassword": "***"})
    );
    assert_eq!(
        redact(json!({"note": "ghp_abcdefghijklmnopqrstuvwxyz"})),
        json!({"note": "***"})
    );
    assert_eq!(redact(json!({"note": "hello"})), json!({"note": "hello"}));
}

#[test]
fn actor_type_parses_only_known_values() {
    assert_eq!("human".parse::<ActorType>().unwrap(), ActorType::Human);
    assert_eq!("agent".parse::<ActorType>().unwrap(), ActorType::Agent);
    assert_eq!("system".parse::<ActorType>().unwrap(), ActorType::System);
    assert_eq!("policy".parse::<ActorType>().unwrap(), ActorType::Policy);
    assert!("root".parse::<ActorType>().is_err());
}

#[test]
fn tail_verification_only_covers_the_last_n_records() {
    let db = setup();
    for i in 0..5 {
        db.write(|tx| append(tx, entry(i, "task.transition")))
            .unwrap();
    }
    db.write(|tx| {
        tx.execute_batch(
            "DROP TRIGGER audit_log_no_update;
             UPDATE audit_log SET action = 'tampered' WHERE seq = 1;",
        )?;
        Ok(())
    })
    .unwrap();

    // seq 1 is outside the last 3 rows, so the tail still verifies.
    let report = db.read(|conn| verify_chain_tail(conn, 3)).unwrap();
    assert!(report.ok);
    assert_eq!(report.checked, 3);

    // A full check catches it.
    let report = db
        .read(|conn| verify_chain(conn, AuditRange::default()))
        .unwrap();
    assert!(!report.ok);
    assert_eq!(report.first_bad_seq, Some(1));
}
