//! Forward-only embedded migrations with checksum protection.
//!
//! Applied migrations are recorded in `schema_migrations`. If a previously
//! applied migration file changed, the Hub refuses to start: the data was
//! shaped by the old SQL and silently running a new version could corrupt it.

use rusqlite::{Connection, TransactionBehavior};
use sha2::{Digest, Sha256};

use crate::error::{HubError, HubResult};

pub struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

impl Migration {
    /// SHA-256 of the migration SQL, hex encoded.
    pub fn checksum(&self) -> String {
        hex::encode(Sha256::digest(self.sql.as_bytes()))
    }
}

/// The ordered migration list. Append only; never edit a shipped migration.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "0001_initial",
        sql: include_str!("../../migrations/0001_initial.sql"),
    },
    Migration {
        version: 2,
        name: "0002_audit_guards",
        sql: include_str!("../../migrations/0002_audit_guards.sql"),
    },
    Migration {
        version: 3,
        name: "0003_phase2_core",
        sql: include_str!("../../migrations/0003_phase2_core.sql"),
    },
    Migration {
        version: 4,
        name: "0004_stage_signoffs",
        sql: include_str!("../../migrations/0004_stage_signoffs.sql"),
    },
    Migration {
        version: 5,
        name: "0005_project_integration",
        sql: include_str!("../../migrations/0005_project_integration.sql"),
    },
    Migration {
        version: 6,
        name: "0006_cost",
        sql: include_str!("../../migrations/0006_cost.sql"),
    },
    Migration {
        version: 7,
        name: "0007_merge_failure",
        sql: include_str!("../../migrations/0007_merge_failure.sql"),
    },
    Migration {
        version: 8,
        name: "0008_budget_enforcement",
        sql: include_str!("../../migrations/0008_budget_enforcement.sql"),
    },
    Migration {
        version: 9,
        name: "0009_available_tasks_index",
        sql: include_str!("../../migrations/0009_available_tasks_index.sql"),
    },
    Migration {
        version: 10,
        name: "0010_phase3",
        sql: include_str!("../../migrations/0010_phase3.sql"),
    },
    Migration {
        version: 11,
        name: "0011_ai_providers",
        sql: include_str!("../../migrations/0011_ai_providers.sql"),
    },
    Migration {
        version: 12,
        name: "0012_conversations_and_memory",
        sql: include_str!("../../migrations/0012_conversations_and_memory.sql"),
    },
    Migration {
        version: 13,
        name: "0013_system_canvas",
        sql: include_str!("../../migrations/0013_system_canvas.sql"),
    },
    Migration {
        version: 14,
        name: "0014_in_app_browser",
        sql: include_str!("../../migrations/0014_in_app_browser.sql"),
    },
];

/// Bring the database up to date. Safe to call on every start.
pub fn run(conn: &mut Connection, now_ms: i64) -> HubResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version   INTEGER PRIMARY KEY,
            name      TEXT NOT NULL,
            checksum  TEXT NOT NULL,
            applied_at INTEGER NOT NULL
        );",
    )
    .map_err(crate::db::map_db_error)?;

    let applied: Vec<(i64, String, String)> = {
        let mut stmt = conn
            .prepare("SELECT version, name, checksum FROM schema_migrations ORDER BY version")
            .map_err(crate::db::map_db_error)?;
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .map_err(crate::db::map_db_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(crate::db::map_db_error)?
    };

    for (version, name, checksum) in &applied {
        match MIGRATIONS.iter().find(|m| m.version == *version) {
            Some(migration) if migration.checksum() == *checksum => {}
            Some(migration) => {
                return Err(HubError::MigrationChecksum {
                    version: *version,
                    name: migration.name.to_string(),
                });
            }
            None => {
                return Err(HubError::MigrationChecksum {
                    version: *version,
                    name: name.clone(),
                });
            }
        }
    }

    for migration in MIGRATIONS {
        if applied
            .iter()
            .any(|(version, _, _)| *version == migration.version)
        {
            continue;
        }
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(crate::db::map_db_error)?;
        tx.execute_batch(migration.sql)
            .map_err(crate::db::map_db_error)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, name, checksum, applied_at) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![
                migration.version,
                migration.name,
                migration.checksum(),
                now_ms
            ],
        )
        .map_err(crate::db::map_db_error)?;
        tx.commit().map_err(crate::db::map_db_error)?;
        tracing::info!(
            version = migration.version,
            name = migration.name,
            "applied migration"
        );
    }

    Ok(())
}
