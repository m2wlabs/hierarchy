//! Encrypted SQLite access.
//!
//! Concurrency model (documented in `.docs/decisions.md`): one connection
//! behind a `Mutex` serves both reads and writes. Writes always use
//! `BEGIN IMMEDIATE`. This is the simplest correct single-writer design; it
//! serializes readers too, which is fine for a desktop app and removes
//! SQLITE_BUSY races entirely.

pub mod migrate;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use rusqlite::{Connection, Transaction, TransactionBehavior};

use crate::error::{HubError, HubResult};
use crate::security::Secret;

pub use migrate::MIGRATIONS;

/// Busy timeout for any lock contention (e.g. an external process).
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Handle to the Hierarchy database.
pub struct Db {
    conn: Mutex<Connection>,
    path: PathBuf,
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Db").field("path", &self.path).finish()
    }
}

impl Db {
    /// Open (or create) the database at `path` with the given 256-bit key.
    ///
    /// Fails with [`HubError::DbWrongKey`] if the file exists but cannot be
    /// decrypted with this key, and never creates a plaintext database.
    pub fn open(path: impl AsRef<Path>, key: &Secret<[u8; 32]>) -> HubResult<Self> {
        let path = path.as_ref().to_path_buf();
        let conn = Connection::open(&path).map_err(map_db_error)?;
        apply_key(&conn, key)?;
        apply_pragmas(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            path,
        })
    }

    /// Open an ephemeral in-memory database (tests only).
    pub fn open_in_memory(key: &Secret<[u8; 32]>) -> HubResult<Self> {
        let conn = Connection::open_in_memory().map_err(map_db_error)?;
        apply_key(&conn, key)?;
        apply_pragmas(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            path: PathBuf::from(":memory:"),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Run a read-only closure against the connection.
    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> HubResult<T>) -> HubResult<T> {
        let conn = self.lock();
        f(&conn)
    }

    /// Run `f` inside a `BEGIN IMMEDIATE` transaction and commit on success.
    ///
    /// The transaction is rolled back if `f` returns an error or panics.
    pub fn write<T>(&self, f: impl FnOnce(&Transaction<'_>) -> HubResult<T>) -> HubResult<T> {
        let mut conn = self.lock();
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(map_db_error)?;
        let value = f(&tx)?;
        tx.commit().map_err(map_db_error)?;
        Ok(value)
    }

    /// Run all pending migrations. Safe to call on every start.
    pub fn migrate(&self, now_ms: i64) -> HubResult<()> {
        let mut conn = self.lock();
        migrate::run(&mut conn, now_ms)
    }

    /// Run `PRAGMA integrity_check` and `PRAGMA foreign_key_check`.
    pub fn integrity_check(&self) -> HubResult<IntegrityReport> {
        self.read(|conn| {
            let mut stmt = conn
                .prepare("PRAGMA integrity_check")
                .map_err(map_db_error)?;
            let integrity: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(map_db_error)?
                .collect::<Result<_, _>>()
                .map_err(map_db_error)?;

            let mut stmt = conn
                .prepare("PRAGMA foreign_key_check")
                .map_err(map_db_error)?;
            let foreign_keys: Vec<String> = stmt
                .query_map([], |row| {
                    let table: String = row.get(0)?;
                    let rowid: Option<i64> = row.get(1)?;
                    let parent: String = row.get(2)?;
                    Ok(format!("{table} row {rowid:?} references {parent}"))
                })
                .map_err(map_db_error)?
                .collect::<Result<_, _>>()
                .map_err(map_db_error)?;

            let ok = integrity == ["ok"] && foreign_keys.is_empty();
            Ok(IntegrityReport {
                ok,
                integrity,
                foreign_keys,
            })
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        // A panic while holding the lock would poison it; the connection is
        // still valid, so recover the guard instead of cascading the panic.
        self.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrityReport {
    pub ok: bool,
    pub integrity: Vec<String>,
    pub foreign_keys: Vec<String>,
}

/// Install the SQLCipher key and verify it can decrypt the file.
fn apply_key(conn: &Connection, key: &Secret<[u8; 32]>) -> HubResult<()> {
    // Raw 256-bit key as a blob literal: no KDF, the key is already random.
    // The statement is never logged or included in errors.
    let pragma = format!("PRAGMA key = \"x'{}'\";", hex::encode(key.expose_secret()));
    conn.execute_batch(&pragma).map_err(map_db_error)?;

    // Any query forces SQLCipher to decrypt the header and first page.
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
        row.get::<_, i64>(0)
    })
    .map_err(map_db_error)?;
    Ok(())
}

fn apply_pragmas(conn: &Connection) -> HubResult<()> {
    // journal_mode returns a row, so it needs a query rather than execute.
    let _mode: String = conn
        .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
        .map_err(map_db_error)?;
    conn.pragma_update(None, "foreign_keys", true)
        .map_err(map_db_error)?;
    conn.pragma_update(None, "synchronous", "NORMAL")
        .map_err(map_db_error)?;
    // 16 MiB page cache: a 10k-task plan's covering index stays decrypted and
    // cached across writes, so get_available_tasks does not re-read pages from
    // the encrypted file right after task transitions.
    conn.pragma_update(None, "cache_size", -16_384)
        .map_err(map_db_error)?;
    conn.busy_timeout(BUSY_TIMEOUT).map_err(map_db_error)?;
    Ok(())
}

pub(crate) fn map_db_error(err: rusqlite::Error) -> HubError {
    if let rusqlite::Error::SqliteFailure(inner, message) = &err {
        use rusqlite::ErrorCode;
        match inner.code {
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => return HubError::DbLocked,
            ErrorCode::NotADatabase => return HubError::DbWrongKey,
            ErrorCode::DatabaseCorrupt => {
                return HubError::DbCorrupt {
                    message: "the database file is corrupt".to_string(),
                };
            }
            ErrorCode::ConstraintViolation => {
                return HubError::DbConstraint {
                    message: message
                        .clone()
                        .unwrap_or_else(|| "constraint violation".to_string()),
                };
            }
            _ => {}
        }
    }
    HubError::Internal {
        message: format!("database error: {err}"),
    }
}

impl From<rusqlite::Error> for HubError {
    fn from(err: rusqlite::Error) -> Self {
        map_db_error(err)
    }
}

#[cfg(test)]
mod tests;
