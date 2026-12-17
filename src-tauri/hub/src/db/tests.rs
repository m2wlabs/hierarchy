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
