//! Boot sequence for the desktop shell.
//!
//! Order matters: logging -> app data dir -> keychain -> encrypted DB and
//! migrations -> audit chain tail -> Hub. A failure must surface a clear error,
//! never a blank window.

use std::sync::Arc;

use hierarchy_hub::Hub;
use hierarchy_hub::audit::{self, DEFAULT_TAIL_LEN};
use hierarchy_hub::clock::SystemClock;
use hierarchy_hub::db::Db;
use hierarchy_hub::error::HubError;
use hierarchy_hub::logging;
use hierarchy_hub::security::keychain::{self, KeychainStore, SERVICE_NAME};
use tauri::Manager;

/// Build the Hub for this app instance.
pub fn start(app: &tauri::App) -> Result<Arc<Hub>, Box<dyn std::error::Error>> {
    let data_dir = app.path().app_data_dir()?;
    std::fs::create_dir_all(&data_dir)?;

    // 1. Logging first, so everything after is traceable.
    let guard = logging::init(&data_dir.join("logs"), cfg!(debug_assertions))?;
    // WorkerGuard is not Sync, so it cannot live in Tauri state. It must live
    // for the whole process; leaking it once is intentional.
    Box::leak(Box::new(guard));
    tracing::info!(data_dir = %data_dir.display(), "starting Hierarchy");

    // 2. OS keychain (fails closed: no plaintext fallback).
    let secrets = KeychainStore::new(SERVICE_NAME)?;

    // 3. Encrypted database. The key is only generated when no DB exists.
    let db_path = data_dir.join("hierarchy.db");
    let database_exists = db_path.exists();
    let master_key = keychain::load_or_create_master_key(&secrets, database_exists)?;
    let db = Db::open(&db_path, &master_key)?;
    db.migrate(SystemClock::unix_ms())?;

    // 4. Audit chain tail: detect tampering that happened while we were off.
    let report = db.read(|conn| audit::verify_chain_tail(conn, DEFAULT_TAIL_LEN))?;
    if !report.ok {
        return Err(Box::new(HubError::DbCorrupt {
            message: format!(
                "audit chain verification failed at sequence {:?}; refusing to start",
                report.first_bad_seq
            ),
        }));
    }

    // 5. The Hub itself. It is shared as an `Arc` so the loopback MCP server
    //    and the Tauri shell use the same instance (same DB mutex, same clock).
    let hub = Arc::new(Hub::new(
        db,
        Arc::new(SystemClock),
        Box::new(secrets),
        data_dir,
    ));

    // 6. Crash recovery: reclaim expired leases, reconcile worktrees, report
    //    inconsistent tasks. Nothing is silently fixed.
    let report = hierarchy_hub::lease::recover(&hub)?;
    if !report.orphan_worktrees.is_empty() || !report.inconsistent_tasks.is_empty() {
        tracing::warn!(?report, "recovery found issues that need human attention");
    }
    Ok(hub)
}
