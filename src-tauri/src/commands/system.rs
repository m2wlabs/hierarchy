//! System commands.

use hierarchy_hub::Hub;
use hierarchy_hub::error::HubError;
use serde::{Deserialize, Serialize};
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
}

/// Run `PRAGMA integrity_check` and `PRAGMA foreign_key_check`.
#[tauri::command]
pub async fn db_integrity_check(state: State<'_, Hub>) -> Result<IntegrityReportDto, HubError> {
    let report = state.db().integrity_check()?;
    Ok(IntegrityReportDto {
        ok: report.ok,
        integrity: report.integrity,
        foreign_keys: report.foreign_keys,
    })
}
