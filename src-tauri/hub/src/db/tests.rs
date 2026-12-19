use super::*;
use crate::error::codes;
use crate::security::Secret;

fn test_key(byte: u8) -> Secret<[u8; 32]> {
    Secret::new([byte; 32])
}

fn open_migrated(dir: &tempfile::TempDir) -> Db {
    let db = Db::open(dir.path().join("hierarchy.db"), &test_key(7)).unwrap();
    db.migrate(1_000).unwrap();
    db
}

#[test]
fn fresh_database_migrates_and_rerun_is_a_noop() {
    let dir = tempfile::tempdir().unwrap();
    let db = open_migrated(&dir);

    let applied: i64 = db
        .read(|conn| {
            Ok(conn
                .query_row("SELECT count(*) FROM schema_migrations", [], |r| r.get(0))
                .unwrap())
        })
        .unwrap();
    assert_eq!(applied, MIGRATIONS.len() as i64);

    db.migrate(2_000).unwrap(); // no-op
    let applied_again: i64 = db
        .read(|conn| {
            Ok(conn
                .query_row("SELECT count(*) FROM schema_migrations", [], |r| r.get(0))
                .unwrap())
        })
        .unwrap();
    assert_eq!(applied_again, applied);
    assert!(db.integrity_check().unwrap().ok);
}

#[test]
fn tampered_migration_checksum_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let db = open_migrated(&dir);
    db.write(|tx| {
        tx.execute(
            "UPDATE schema_migrations SET checksum = 'tampered' WHERE version = 1",
            [],
        )
        .unwrap();
        Ok(())
    })
    .unwrap();

    let err = db.migrate(3_000).unwrap_err();
    assert_eq!(err.code(), codes::DB_MIGRATION_CHECKSUM);
}

#[test]
fn unknown_applied_migration_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let db = open_migrated(&dir);
    db.write(|tx| {
        tx.execute(
            "INSERT INTO schema_migrations (version, name, checksum, applied_at) VALUES (99, 'future', 'x', 0)",
            [],
        )
        .unwrap();
        Ok(())
    })
    .unwrap();

    let err = db.migrate(3_000).unwrap_err();
    assert_eq!(err.code(), codes::DB_MIGRATION_CHECKSUM);
}

#[test]
fn wrong_key_fails_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hierarchy.db");
    {
        let db = Db::open(&path, &test_key(1)).unwrap();
        db.migrate(0).unwrap();
    }

    let err = Db::open(&path, &test_key(2)).unwrap_err();
    assert_eq!(err.code(), codes::DB_WRONG_KEY);
}

#[test]
fn plaintext_sqlite_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plain.db");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE t (x INTEGER);").unwrap();
    }

    let err = Db::open(&path, &test_key(1)).unwrap_err();
    assert_eq!(err.code(), codes::DB_WRONG_KEY);
}

#[test]
fn database_file_is_not_plain_sqlite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hierarchy.db");
    {
        let db = Db::open(&path, &test_key(3)).unwrap();
        db.migrate(0).unwrap();
        db.write(|tx| {
            tx.execute("INSERT INTO app_meta (key, value) VALUES ('k', 'v')", [])
                .unwrap();
            Ok(())
        })
        .unwrap();
    }

    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.len() > 16);
    assert_ne!(&bytes[..16], b"SQLite format 3\0");
    // The plaintext marker must not appear anywhere in the file.
    assert!(!bytes.windows(16).any(|w| w == b"SQLite format 3\0"));
}

#[test]
fn write_rolls_back_on_error() {
    let dir = tempfile::tempdir().unwrap();
    let db = open_migrated(&dir);

    let result: HubResult<()> = db.write(|tx| {
        tx.execute(
            "INSERT INTO app_meta (key, value) VALUES ('rolled', 'back')",
            [],
        )
        .unwrap();
        Err(HubError::internal("boom"))
    });
    assert!(result.is_err());

    let count: i64 = db
        .read(|conn| {
            Ok(conn
                .query_row(
                    "SELECT count(*) FROM app_meta WHERE key = 'rolled'",
                    [],
                    |r| r.get(0),
                )
                .unwrap())
        })
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn write_commits_on_success() {
    let dir = tempfile::tempdir().unwrap();
    let db = open_migrated(&dir);
    db.write(|tx| {
        tx.execute(
            "INSERT INTO app_meta (key, value) VALUES ('kept', 'yes')",
            [],
        )
        .unwrap();
        Ok(())
    })
    .unwrap();

    let value: String = db
        .read(|conn| {
            Ok(conn
                .query_row("SELECT value FROM app_meta WHERE key = 'kept'", [], |r| {
                    r.get(0)
                })
                .unwrap())
        })
        .unwrap();
    assert_eq!(value, "yes");
}

#[test]
fn in_memory_database_works() {
    let db = Db::open_in_memory(&test_key(9)).unwrap();
    db.migrate(0).unwrap();
    assert!(db.integrity_check().unwrap().ok);
    assert_eq!(db.path(), Path::new(":memory:"));
}

#[test]
fn integrity_check_reports_foreign_key_violations() {
    let db = Db::open_in_memory(&test_key(5)).unwrap();
    db.migrate(0).unwrap();
    db.read(|conn| {
        conn.execute_batch(
            "PRAGMA foreign_keys = OFF;
             CREATE TABLE parent (id INTEGER PRIMARY KEY);
             CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id));
             INSERT INTO child (id, parent_id) VALUES (1, 42);
             PRAGMA foreign_keys = ON;",
        )
        .unwrap();
        Ok(())
    })
    .unwrap();

    let report = db.integrity_check().unwrap();
    assert!(!report.ok);
    assert_eq!(report.foreign_keys.len(), 1);
}

// --- Phase 2 schema guards (P2-1) -------------------------------------------

use crate::ids::{PhaseId, PlanVersionId, ProjectId, StageId, TaskId, WorkspaceId};

struct SeededPlan {
    plan: String,
    task: String,
}

/// Insert a project with one locked-able plan tree using raw SQL.
fn seed_plan(db: &Db) -> SeededPlan {
    let workspace_id = WorkspaceId::new();
    let project_id = ProjectId::new();
    let plan_id = PlanVersionId::new();
    let stage_id = StageId::new();
    let phase_id = PhaseId::new();
    let task_id = TaskId::new();

    db.write(|tx| {
        tx.execute(
            "INSERT INTO workspaces (id, name, status, created_at, updated_at) VALUES (?1, 'ws', 'active', 0, 0)",
            rusqlite::params![workspace_id.to_string()],
        )?;
        tx.execute(
            "INSERT INTO projects (id, workspace_id, name, slug, status, created_at, updated_at)
             VALUES (?1, ?2, 'proj', 'proj', 'active', 0, 0)",
            rusqlite::params![project_id.to_string(), workspace_id.to_string()],
        )?;
        tx.execute(
            "INSERT INTO plan_versions (id, project_id, version, spec_hash, created_at) VALUES (?1, ?2, 1, 'hash', 0)",
            rusqlite::params![plan_id.to_string(), project_id.to_string()],
        )?;
        tx.execute(
            "INSERT INTO stages (id, plan_version_id, ordinal, name) VALUES (?1, ?2, 1, 'stage')",
            rusqlite::params![stage_id.to_string(), plan_id.to_string()],
        )?;
        tx.execute(
            "INSERT INTO phases (id, stage_id, ordinal, name) VALUES (?1, ?2, 1, 'phase')",
            rusqlite::params![phase_id.to_string(), stage_id.to_string()],
        )?;
        tx.execute(
            "INSERT INTO tasks (id, phase_id, ordinal, title, min_tier, created_at, updated_at)
             VALUES (?1, ?2, 1, 'task', 'worker', 0, 0)",
            rusqlite::params![task_id.to_string(), phase_id.to_string()],
        )?;
        Ok(())
    })
    .unwrap();

    SeededPlan {
        plan: plan_id.to_string(),
        task: task_id.to_string(),
    }
}

fn lock_plan(db: &Db, plan: &str) {
    db.write(|tx| {
        tx.execute(
            "UPDATE plan_versions SET status = 'locked', locked_at = 1 WHERE id = ?1",
            [plan],
        )?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn locked_plan_blocks_definitional_changes() {
    let dir = tempfile::tempdir().unwrap();
    let db = open_migrated(&dir);
    let seeded = seed_plan(&db);
    lock_plan(&db, &seeded.plan);

    for sql in [
        format!(
            "UPDATE tasks SET title = 'changed' WHERE id = '{}'",
            seeded.task
        ),
        format!("DELETE FROM tasks WHERE id = '{}'", seeded.task),
        "INSERT INTO stages (id, plan_version_id, ordinal, name) VALUES ('x', 'y', 2, 's')"
            .to_string(),
        format!(
            "UPDATE plan_versions SET spec_hash = 'other' WHERE id = '{}'",
            seeded.plan
        ),
        format!("DELETE FROM plan_versions WHERE id = '{}'", seeded.plan),
    ] {
        let result = db.write(|tx| {
            tx.execute(&sql, [])?;
            Ok(())
        });
        assert!(result.is_err(), "expected lock to block: {sql}");
    }

    // State columns are still mutable.
    db.write(|tx| {
        tx.execute(
            "UPDATE tasks SET rejection_count = rejection_count + 1 WHERE id = ?1",
            [&seeded.task],
        )?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn task_state_requires_a_transition_row() {
    let dir = tempfile::tempdir().unwrap();
    let db = open_migrated(&dir);
    let seeded = seed_plan(&db);

    let bare = db.write(|tx| {
        tx.execute(
            "UPDATE tasks SET state = 'claimed' WHERE id = ?1",
            [&seeded.task],
        )?;
        Ok(())
    });
    assert!(bare.is_err());

    db.write(|tx| {
        tx.execute(
            "INSERT INTO task_transitions (task_id, from_state, to_state, event, actor_type, ts)
             VALUES (?1, 'pending', 'claimed', 'claim', 'agent', 0)",
            [&seeded.task],
        )?;
        tx.execute(
            "UPDATE tasks SET state = 'claimed' WHERE id = ?1",
            [&seeded.task],
        )?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn evidence_and_reviews_are_append_only() {
    let dir = tempfile::tempdir().unwrap();
    let db = open_migrated(&dir);
    let seeded = seed_plan(&db);

    db.write(|tx| {
        tx.execute(
            "INSERT INTO evidence (id, task_id, kind, payload_json, checksum_sha256, created_at)
             VALUES ('e1', ?1, 'assertion', '{}', 'sum', 0)",
            [&seeded.task],
        )?;
        tx.execute(
            "INSERT INTO reviews (id, task_id, decision, created_at) VALUES ('r1', ?1, 'approved', 0)",
            [&seeded.task],
        )?;
        Ok(())
    })
    .unwrap();

    for sql in [
        "UPDATE evidence SET payload_json = '{}' WHERE id = 'e1'",
        "DELETE FROM evidence WHERE id = 'e1'",
        "UPDATE reviews SET decision = 'rejected' WHERE id = 'r1'",
        "DELETE FROM reviews WHERE id = 'r1'",
    ] {
        assert!(
            db.write(|tx| {
                tx.execute(sql, [])?;
                Ok(())
            })
            .is_err(),
            "expected append-only guard for: {sql}"
        );
    }
}

// --- Phase 3 schema guards (P3) ---------------------------------------------

#[test]
fn phase3_tables_are_append_only_and_hooks_cannot_be_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let db = open_migrated(&dir);
    let seeded = seed_plan(&db);
    let task = seeded.task.clone();
    db.write(|tx| {
        tx.execute(
            "INSERT INTO validation_runs (id, task_id, findings_json, outcome, created_at)
             VALUES ('vr1', ?1, '[]', 'passed', 1)",
            [&task],
        )?;
        tx.execute(
            "INSERT INTO hooks (id, scope, boundary, rule_type, params_json, action, severity, source, created_at, updated_at)
             VALUES ('h1', 'global', 'before_complete', 'secret_scan', '{}', 'block', 'critical', 'human', 1, 1)",
            [],
        )?;
        tx.execute(
            "INSERT INTO hook_runs (id, hook_id, hook_version, task_id, boundary, outcome, findings_json, created_at)
             VALUES ('hr1', 'h1', 1, ?1, 'before_complete', 'pass', '[]', 1)",
            [&task],
        )?;
        tx.execute(
            "INSERT INTO policy_exceptions (id, hook_id, task_id, reason, created_by, created_at)
             VALUES ('pe1', 'h1', ?1, 'legacy migration', 'local-owner', 1)",
            [&task],
        )?;
        tx.execute(
            "INSERT INTO evidence_artifacts (id, task_id, kind, sha256, size_bytes, mime, created_at)
             VALUES ('ea1', ?1, 'log_output', 'sha', 3, 'text/plain', 1)",
            [&task],
        )?;
        Ok(())
    })
    .unwrap();

    for sql in [
        "UPDATE validation_runs SET outcome = 'failed' WHERE id = 'vr1'",
        "DELETE FROM validation_runs WHERE id = 'vr1'",
        "UPDATE hook_runs SET outcome = 'block' WHERE id = 'hr1'",
        "DELETE FROM hook_runs WHERE id = 'hr1'",
        "UPDATE policy_exceptions SET reason = 'changed' WHERE id = 'pe1'",
        "DELETE FROM policy_exceptions WHERE id = 'pe1'",
        "UPDATE evidence_artifacts SET mime = 'x' WHERE id = 'ea1'",
        "DELETE FROM evidence_artifacts WHERE id = 'ea1'",
        "DELETE FROM hooks WHERE id = 'h1'",
    ] {
        let result = db.write(|tx| {
            tx.execute(sql, [])?;
            Ok(())
        });
        assert!(result.is_err(), "expected schema guard to block: {sql}");
    }

    // Hooks can be updated (disable/version bump) and a waiver needs a reason.
    db.write(|tx| {
        tx.execute(
            "UPDATE hooks SET enabled = 0, version = version + 1 WHERE id = 'h1'",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    let blank = db.write(|tx| {
        tx.execute(
            "INSERT INTO policy_exceptions (id, hook_id, reason, created_by, created_at)
             VALUES ('pe2', 'h1', '   ', 'local-owner', 1)",
            [],
        )?;
        Ok(())
    });
    assert!(blank.is_err(), "empty waiver reason must be rejected");
}

#[test]
fn locked_plan_hooks_are_immutable() {
    let dir = tempfile::tempdir().unwrap();
    let db = open_migrated(&dir);
    let seeded = seed_plan(&db);
    // Draft plans can still change their hooks.
    db.write(|tx| {
        tx.execute(
            "UPDATE plan_versions SET hooks_json = '[{\"rule_type\":\"secret_scan\"}]' WHERE id = ?1",
            [&seeded.plan],
        )?;
        Ok(())
    })
    .unwrap();
    lock_plan(&db, &seeded.plan);
    let result = db.write(|tx| {
        tx.execute(
            "UPDATE plan_versions SET hooks_json = '[]' WHERE id = ?1",
            [&seeded.plan],
        )?;
        Ok(())
    });
    assert!(result.is_err(), "hooks_json must be immutable once locked");
}

#[test]
fn browser_host_facts_are_append_only_and_hook_rule_extended() {
    let dir = tempfile::tempdir().unwrap();
    let db = open_migrated(&dir);
    let seeded = seed_plan(&db);
    let ws_id: String = db
        .read(|conn| Ok(conn.query_row("SELECT id FROM workspaces LIMIT 1", [], |r| r.get(0))?))
        .unwrap();

    db.write(|tx| {
        tx.execute(
            "INSERT INTO browser_sessions (id, workspace_id, task_id, engine, status, created_at, last_active_at)
             VALUES ('bs1', ?1, ?2, 'cdp_chromium', 'running', 1, 1)",
            rusqlite::params![ws_id, seeded.task],
        )?;
        tx.execute(
            "INSERT INTO browser_host_facts (id, session_id, task_id, step_index, event_kind, origin, created_at)
             VALUES ('bf1', 'bs1', ?1, 0, 'navigation', 'http://localhost:3000', 1)",
            [&seeded.task],
        )?;
        // New browser hook rule type must be accepted by hooks CHECK constraint.
        tx.execute(
            "INSERT INTO hooks (id, scope, boundary, rule_type, params_json, action, severity, source, created_at, updated_at)
             VALUES ('hb1', 'global', 'before_complete', 'require_clean_browser_check', '{}', 'block', 'critical', 'human', 1, 1)",
            [],
        )?;
        Ok(())
    })
    .unwrap();

    for sql in [
        "UPDATE browser_host_facts SET origin = 'https://forged.test' WHERE id = 'bf1'",
        "DELETE FROM browser_host_facts WHERE id = 'bf1'",
        "DELETE FROM hooks WHERE id = 'hb1'",
    ] {
        let res = db.write(|tx| {
            tx.execute(sql, [])?;
            Ok(())
        });
        assert!(res.is_err(), "expected append-only guard for: {sql}");
    }
}
