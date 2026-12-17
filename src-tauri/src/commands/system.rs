//! System commands.

use hierarchy_hub::error::HubError;
use tauri_plugin_dialog::DialogExt;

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
