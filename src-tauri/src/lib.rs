pub mod ai_browser;
mod boot;
pub mod browser;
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
        .plugin(tauri_plugin_opener::init())
        .plugin(ai_browser::init_report_plugin())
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
            let ai_research = std::sync::Arc::new(ai_browser::AiResearchState::default());
            app.manage(ai_research.clone());
            hub.browser().set_research_bridge(std::sync::Arc::new(
                ai_browser::TauriResearchBridge::new(app.handle().clone(), ai_research),
            ));
            app.manage(hub.clone());
            let mcp = std::sync::Arc::new(hierarchy_hub::mcp::McpManager::new());
            app.manage(mcp.clone());
            // Auto-start the loopback MCP server; failures are logged and
            // shown in the MCP status (the app still runs without MCP).
            let mcp_hub = hub.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(err) = mcp.start(mcp_hub).await {
                    tracing::warn!(error = %err, "MCP server did not start");
                }
            });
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
                        let hub = sweeper
                            .state::<std::sync::Arc<hierarchy_hub::Hub>>()
                            .inner()
                            .clone();
                        hierarchy_hub::blocking(hub, |hub| {
                            Ok(hierarchy_hub::lease::sweep_interval(hub))
                        })
                        .await
                        .unwrap_or(15)
                    };
                    tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
                    let now = hierarchy_hub::clock::SystemClock::unix_ms();
                    let outcome = {
                        let hub = sweeper
                            .state::<std::sync::Arc<hierarchy_hub::Hub>>()
                            .inner()
                            .clone();
                        hierarchy_hub::blocking(hub, move |hub| {
                            hierarchy_hub::lease::sweep(hub, now)
                        })
                        .await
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
            commands::system::recovery_run,
            commands::project::project_current_branch,
            commands::project::project_create,
            commands::project::project_list,
            commands::project::project_get,
            commands::project::project_delete,
            commands::project::project_resume,
            commands::project::project_files_list,
            commands::project::project_file_read,
            commands::plan::plan_import,
            commands::plan::plan_get,
            commands::plan::plan_lock,
            commands::plan::plan_tree,
            commands::plan::stage_sign_off,
            commands::task::task_list,
            commands::task::task_get,
            commands::task::task_history,
            commands::task::task_force_release,
            commands::task::task_resume,
            commands::task::lease_active,
            commands::task::evidence_list,
            commands::task::review_queue,
            commands::task::escalation_list,
            commands::task::escalation_resolve,
            commands::task::merge_retry,
            commands::task::git_task_diff,
            commands::task::git_worktree_status,
            commands::task::git_repo_status,
            commands::task::git_repo_file_diff,
            commands::task::git_repo_branches,
            commands::task::git_repo_checkout,
            commands::task::git_repo_commit,
            commands::cost::budget_list,
            commands::cost::budget_set,
            commands::cost::price_table_list,
            commands::cost::price_table_set,
            commands::cost::report_usage,
            commands::cost::cost_meters,
            commands::agents::agent_token_issue,
            commands::agents::agent_token_revoke,
            commands::agents::agent_list,
            commands::mcp::mcp_status,
            commands::mcp::mcp_start,
            commands::mcp::mcp_stop,
            commands::phase3::hooks_list,
            commands::phase3::hook_create,
            commands::phase3::hook_update,
            commands::phase3::hook_toggle,
            commands::phase3::hook_rule_schema,
            commands::phase3::hook_waive,
            commands::phase3::hook_runs,
            commands::phase3::validation_runs,
            commands::phase3::review_policy_get,
            commands::phase3::review_policy_set,
            commands::phase3::review_policy_effective,
            commands::phase3::review_reassign,
            commands::phase3::review_pin,
            commands::phase3::review_human_decide,
            commands::phase3::review_requests_list,
            commands::phase3::artifacts_list,
            commands::phase3::evidence_artifact_read,
            commands::phase3::vault_verify,
            commands::phase3::evidence_export,
            commands::phase3::project_pause,
            commands::phase3::task_guidance,
            commands::phase3::project_reveal,
            commands::providers::provider_list,
            commands::providers::provider_set_api_key,
            commands::providers::provider_oauth_start,
            commands::providers::provider_oauth_complete,
            commands::providers::provider_oauth_cancel,
            commands::providers::provider_cli_detect,
            commands::providers::provider_cli_import,
            commands::providers::provider_disconnect,
            commands::providers::provider_custom_upsert,
            commands::providers::provider_custom_delete,
            commands::providers::provider_test_connection,
            commands::providers::provider_refresh_models,
            commands::providers::tier_route_list,
            commands::providers::tier_route_set,
            commands::chat::conversation_list,
            commands::chat::conversation_create,
            commands::chat::conversation_rename,
            commands::chat::conversation_archive,
            commands::chat::conversation_fork,
            commands::chat::conversation_delete,
            commands::chat::conversation_messages,
            commands::chat::chat_send,
            commands::chat::chat_side_question_promote,
            commands::chat::memory_list,
            commands::chat::memory_search,
            commands::chat::memory_create,
            commands::chat::memory_upvote,
            commands::chat::memory_promote,
            commands::chat::memory_delete,
            commands::chat::terminal_run,
            commands::chat::terminal_kill,
            commands::canvas::canvas_graph_load,
            commands::canvas::canvas_node_upsert,
            commands::canvas::canvas_node_delete,
            commands::canvas::canvas_node_move_batch,
            commands::canvas::canvas_node_unpin,
            commands::canvas::canvas_edge_upsert,
            commands::canvas::canvas_edge_delete,
            commands::canvas::canvas_edge_set_waypoints,
            commands::canvas::canvas_auto_layout,
            commands::canvas::canvas_path_trace,
            commands::canvas::canvas_plan_lock_snapshot,
            commands::canvas::canvas_change_order_propose,
            commands::canvas::canvas_change_order_apply,
            commands::canvas::canvas_icon_search,
            commands::canvas::canvas_icon_fetch,
            commands::canvas::canvas_icon_upload,
            browser::inapp_browser_open,
            browser::inapp_browser_set_bounds,
            browser::inapp_browser_set_visible,
            browser::inapp_browser_reload,
            browser::inapp_browser_close,
            commands::browser::browser_runtime_detect,
            commands::browser::browser_session_list,
            commands::browser::browser_session_open,
            commands::browser::browser_session_navigate,
            commands::browser::browser_session_snapshot,
            commands::browser::browser_session_act,
            commands::browser::browser_session_screenshot,
            commands::browser::browser_session_diagnostics,
            commands::browser::browser_session_stream,
            commands::browser::browser_session_takeover,
            commands::browser::browser_session_human_input,
            commands::browser::browser_session_popout,
            commands::browser::browser_session_close,
            commands::browser::browser_session_stage_upload,
            commands::browser::browser_keyframes_list,
            commands::browser::browser_permission_pending,
            commands::browser::browser_permission_respond,
            commands::browser::browser_rules_list,
            commands::browser::browser_rules_upsert,
            commands::browser::browser_rules_delete,
            commands::browser::browser_host_facts_list,
            commands::browser::project_dev_ports_get,
            commands::browser::project_dev_ports_set,
            commands::browser::browser_ai_web_search,
            commands::browser::browser_ai_read_page,
            commands::browser::browser_ai_image_search,
            commands::browser::browser_ai_cancel,
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
