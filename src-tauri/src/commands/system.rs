//! System commands.

use hierarchy_hub::Hub;
use hierarchy_hub::error::HubError;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::State;
use tauri_plugin_dialog::DialogExt;
use ts_rs::TS;

/// Open the native folder picker from Rust, so the frontend needs no
/// filesystem capability at all.
#[tauri::command]
pub async fn workspace_pick_folder(app: tauri::AppHandle) -> Result<Option<String>, HubError> {
    let picked =
        tauri::async_runtime::spawn_blocking(move || app.dialog().file().blocking_pick_folder())
            .await
            .map_err(|err| HubError::internal(format!("folder dialog failed: {err}")))?;

    match picked {
        None => Ok(None),
        Some(file_path) => file_path
            .into_path()
            .map(|path| Some(path.to_string_lossy().into_owned()))
            .map_err(|err| HubError::internal(format!("invalid folder selection: {err}"))),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct IntegrityReportDto {
    pub ok: bool,
    pub integrity: Vec<String>,
    pub foreign_keys: Vec<String>,
    /// Tasks whose stored state does not match their latest transition.
    /// Reported here and via the `recovery.inconsistent_tasks` event.
    pub inconsistent_tasks: Vec<String>,
}

/// Run `PRAGMA integrity_check`, `PRAGMA foreign_key_check` and the task
/// consistency check.
#[tauri::command]
pub async fn db_integrity_check(
    state: State<'_, Arc<Hub>>,
) -> Result<IntegrityReportDto, HubError> {
    super::hub_blocking(&state, |hub| {
        let report = hub.db().integrity_check()?;
        let inconsistent_tasks = hub
            .db()
            .read(hierarchy_hub::task::repo::inconsistent_tasks)?;
        Ok(IntegrityReportDto {
            ok: report.ok && inconsistent_tasks.is_empty(),
            integrity: report.integrity,
            foreign_keys: report.foreign_keys,
            inconsistent_tasks,
        })
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct RecoveryReportDto {
    pub expired_leases: Vec<String>,
    pub orphan_worktrees: Vec<String>,
    pub inconsistent_tasks: Vec<String>,
    pub merge_retries: Vec<String>,
}

/// Run the Hub startup recovery pass on demand (expired leases, orphan
/// worktrees, inconsistent tasks, pending merges). Never deletes data.
#[tauri::command]
pub async fn recovery_run(state: State<'_, Arc<Hub>>) -> Result<RecoveryReportDto, HubError> {
    super::hub_blocking(&state, |hub| {
        let report = hierarchy_hub::lease::recover(hub)?;
        Ok(RecoveryReportDto {
            expired_leases: report.expired_leases,
            orphan_worktrees: report.orphan_worktrees,
            inconsistent_tasks: report.inconsistent_tasks,
            merge_retries: report.merge_retries,
        })
    })
    .await
}
