mod commands;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::workspace::workspace_create,
            commands::workspace::workspace_list,
            commands::workspace::workspace_get,
            commands::workspace::workspace_rename,
            commands::workspace::workspace_archive,
            commands::workspace::workspace_open,
            commands::workspace::workspace_recent,
            commands::system::workspace_pick_folder,
            commands::settings::settings_get,
            commands::settings::settings_set,
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
