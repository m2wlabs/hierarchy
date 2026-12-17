mod boot;
pub mod commands;

use hierarchy_hub::events::EVENT_CHANNEL;
use tauri::Emitter;
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Single instance must be registered first: two Hub processes must
        // never open the same database.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let hub = match boot::start(app) {
                Ok(hub) => hub,
                Err(err) => {
                    tracing::error!(error = %err, "fatal boot error");
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.hide();
                    }
                    app.dialog()
                        .message(format!("Hierarchy could not start:\n\n{err}"))
                        .title("Hierarchy")
                        .kind(MessageDialogKind::Error)
                        .show(|_| {});
                    return Err(err);
                }
            };

            // Forward Hub events to the UI on a single channel after commit.
            let mut events = hub.events().subscribe();
            app.manage(hub);
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                use tokio::sync::broadcast::error::RecvError;
                loop {
                    match events.recv().await {
                        Ok(event) => {
                            if let Err(err) = handle.emit(EVENT_CHANNEL, &event) {
                                tracing::warn!(error = %err, "failed to emit hub event");
                            }
                        }
                        Err(RecvError::Lagged(skipped)) => {
                            tracing::warn!(skipped, "hub event consumer lagged; UI should resync");
                        }
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            // Background lease sweeper: expired claims are reclaimed.
            let sweeper = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let seconds = {
                        let hub = sweeper.state::<hierarchy_hub::Hub>();
                        hierarchy_hub::lease::sweep_interval(&hub)
                    };
                    tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
                    let now = hierarchy_hub::clock::SystemClock::unix_ms();
                    let outcome = {
                        let hub = sweeper.state::<hierarchy_hub::Hub>();
                        hierarchy_hub::lease::sweep(&hub, now)
                    };
                    if let Err(err) = outcome {
                        tracing::warn!(error = %err, "lease sweep failed");
                    }
                }
            });

            // Only show the window once the Hub is up.
            if let Some(window) = app.get_webview_window("main") {
                window.show()?;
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
            commands::audit::audit_list,
            commands::audit::audit_verify,
            commands::system::db_integrity_check,
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
