//! MCP tools for Hierarchy's In-App Browser & Agentic Browser-Use System (B9).
//!
//! All 12 browser MCP tools invoke the exact same `hierarchy_hub::browser`
//! service layer used by the Tauri UI, enforce agent bearer auth + fencing
//! tokens when attaching evidence, and emit audit records.

use std::sync::Arc;

use rmcp::model::{JsonObject, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::auth::AuthedAgent;
use crate::Hub;
use crate::actor::Actor;
use crate::browser::actions::BrowserAction;
use crate::browser::diagnostics::DiagnosticsFilter;
use crate::browser::manager::{
    OpenSessionInput, ScreenshotOptions, ViewportPreset, resolve_default_workspace,
};
use crate::browser::research;
use crate::browser::snapshot::SnapshotOptions;
use crate::error::{HubError, HubResult};
use crate::ids::{BrowserSessionId, ProjectId, TaskId, WorkspaceId};

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowserWebSearchArgs {
    query: String,
    engine: Option<String>,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowserReadPageArgs {
    url: String,
    max_chars: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowserImageSearchArgs {
    query: String,
    source: Option<String>,
    orientation: Option<String>,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowserOpenSessionArgs {
    workspace_id: Option<String>,
    project_id: Option<String>,
    task_id: Option<String>,
    viewport: Option<String>,
    dev_port: Option<u16>,
    attach_debug_port: Option<u16>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowserNavigateArgs {
    session_id: String,
    url: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowserSnapshotArgs {
    session_id: String,
    max_nodes: Option<usize>,
    scope_ref: Option<String>,
    include_som_screenshot: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowserActArgs {
    session_id: String,
    action: String,
    #[serde(rename = "ref")]
    element_ref: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
    button: Option<String>,
    click_count: Option<u32>,
    text: Option<String>,
    clear_first: Option<bool>,
    press_enter: Option<bool>,
    key: Option<String>,
    value: Option<String>,
    label: Option<String>,
    direction: Option<String>,
    amount_px: Option<f64>,
    selector: Option<String>,
    url_contains: Option<String>,
    network_idle_ms: Option<u64>,
    timeout_ms: Option<u64>,
    staged_filename: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowserBatchStepArg {
    action: String,
    #[serde(rename = "ref")]
    element_ref: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
    button: Option<String>,
    click_count: Option<u32>,
    text: Option<String>,
    clear_first: Option<bool>,
    press_enter: Option<bool>,
    key: Option<String>,
    value: Option<String>,
    label: Option<String>,
    direction: Option<String>,
    amount_px: Option<f64>,
    selector: Option<String>,
    url_contains: Option<String>,
    network_idle_ms: Option<u64>,
    timeout_ms: Option<u64>,
    staged_filename: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowserBatchArgs {
    session_id: String,
    steps: Vec<BrowserBatchStepArg>,
    stop_on_error: Option<bool>,
    stop_on_navigation: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowserScreenshotArgs {
    session_id: String,
    full_page: Option<bool>,
    label: Option<String>,
    include_som: Option<bool>,
    attach_to_task_id: Option<String>,
    fencing_token: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowserDiagnosticsArgs {
    session_id: String,
    console_levels: Option<Vec<String>>,
    failed_network_only: Option<bool>,
    clear: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowserUploadStageArgs {
    session_id: String,
    filename: String,
    data_base64: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct BrowserCloseSessionArgs {
    session_id: String,
}

fn schema_of<T: JsonSchema>() -> Arc<JsonObject> {
    let schema = schemars::schema_for!(T);
    let value = serde_json::to_value(schema).unwrap_or_else(|_| json!({ "type": "object" }));
    match value {
        Value::Object(map) => Arc::new(map),
        _ => Arc::new(JsonObject::new()),
    }
}

pub fn tool_definitions() -> Vec<Tool> {
    vec![
        Tool::new(
            "browser_web_search",
            "Zero-key multi-engine web search (DuckDuckGo -> Bing -> Brave) via Hierarchy's isolated research engine. Returns title, unwrapped public URL, and snippet.",
            schema_of::<BrowserWebSearchArgs>(),
        ),
        Tool::new(
            "browser_read_page",
            "Read a public HTTP(S) webpage via Rust Readability (dom_smoothie) with SSRF/private-IP protection and strict character budgeting (default 8,000 chars).",
            schema_of::<BrowserReadPageArgs>(),
        ),
        Tool::new(
            "browser_image_search",
            "Link-only stock image search (Unsplash, Pexels, Pixabay, Openverse, Wikimedia). Never writes files to disk.",
            schema_of::<BrowserImageSearchArgs>(),
        ),
        Tool::new(
            "browser_open_session",
            "Open an isolated managed CDP browser tab session (isolated BrowserContext + profile, optional task_id, viewport preset desktop|tablet|mobile, or attached Chrome debug port).",
            schema_of::<BrowserOpenSessionArgs>(),
        ),
        Tool::new(
            "browser_navigate",
            "Navigate a CDP browser session to a URL after passing Hierarchy's Deny > Ask > Allow policy gate, Auth/Payment/SSRF/Hub-port hard blocks, and CAPTCHA detection.",
            schema_of::<BrowserNavigateArgs>(),
        ),
        Tool::new(
            "browser_snapshot",
            "Return a token-frugal Accessibility (AX) Tree with deterministic @e1..@eN refs, redacted passwords/payment inputs and cross-origin iframes, plus optional Rust-rendered Set-of-Mark screenshot.",
            schema_of::<BrowserSnapshotArgs>(),
        ),
        Tool::new(
            "browser_act",
            "Execute one trusted native CDP action (click, fill, type, press_key, select_option, scroll, hover, wait_for, set_input_files) where event.isTrusted === true.",
            schema_of::<BrowserActArgs>(),
        ),
        Tool::new(
            "browser_batch",
            "Execute up to 25 browser actions in one Hub turn with per-step origin, CAPTCHA, and takeover guard checks.",
            schema_of::<BrowserBatchArgs>(),
        ),
        Tool::new(
            "browser_screenshot",
            "Capture a PNG screenshot with sensitive pixels masked solid black in Rust, encrypt directly into Phase 3's Evidence Vault (AES-256-GCM), record tamper-proof browser_host_facts, and optionally attach as verified task evidence.",
            schema_of::<BrowserScreenshotArgs>(),
        ),
        Tool::new(
            "browser_diagnostics",
            "Return redacted console logs, uncaught JS exceptions, and network status entries for a browser session (strips Cookie, Authorization, API keys, and sensitive query params).",
            schema_of::<BrowserDiagnosticsArgs>(),
        ),
        Tool::new(
            "browser_upload_stage",
            "Stage a single-segment file into the session's isolated AppData uploads/ sandbox for use with set_input_files. Automatically wiped on cross-origin navigation and session close.",
            schema_of::<BrowserUploadStageArgs>(),
        ),
        Tool::new(
            "browser_close_session",
            "Close a CDP browser session, wipe staged uploads and ephemeral profile, and finalize append-only browser_host_facts.",
            schema_of::<BrowserCloseSessionArgs>(),
        ),
    ]
}

fn parse_args<T: for<'de> Deserialize<'de>>(args: Value) -> HubResult<T> {
    let args = match args {
        Value::Null => json!({}),
        other => other,
    };
    serde_json::from_value(args).map_err(|err| HubError::InvalidInput {
        field: Some("arguments".into()),
        message: err.to_string(),
    })
}

fn parse_session_id(raw: &str) -> HubResult<BrowserSessionId> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("session_id".into()),
        message: "not a valid browser session id".into(),
    })
}

fn parse_opt_id<T: std::str::FromStr>(raw: Option<&str>, field: &str) -> HubResult<Option<T>> {
    match raw {
        Some(s) if !s.trim().is_empty() => {
            s.trim()
                .parse()
                .map(Some)
                .map_err(|_| HubError::InvalidInput {
                    field: Some(field.into()),
                    message: format!("not a valid {field}"),
                })
        }
        _ => Ok(None),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_action(
    action: &str,
    element_ref: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
    button: Option<String>,
    click_count: Option<u32>,
    text: Option<String>,
    clear_first: Option<bool>,
    press_enter: Option<bool>,
    key: Option<String>,
    value: Option<String>,
    label: Option<String>,
    direction: Option<String>,
    amount_px: Option<f64>,
    selector: Option<String>,
    url_contains: Option<String>,
    network_idle_ms: Option<u64>,
    timeout_ms: Option<u64>,
    staged_filename: Option<String>,
) -> HubResult<BrowserAction> {
    match action.trim().to_ascii_lowercase().as_str() {
        "click" => Ok(BrowserAction::Click {
            element_ref,
            x,
            y,
            button,
            click_count,
        }),
        "fill" | "type" => Ok(BrowserAction::Fill {
            element_ref: element_ref.ok_or_else(|| HubError::InvalidInput {
                field: Some("ref".into()),
                message: "fill/type action requires `ref`".into(),
            })?,
            text: text.unwrap_or_default(),
            clear_first,
            press_enter,
        }),
        "press_key" => Ok(BrowserAction::PressKey {
            key: key.ok_or_else(|| HubError::InvalidInput {
                field: Some("key".into()),
                message: "press_key requires `key`".into(),
            })?,
        }),
        "select_option" => Ok(BrowserAction::SelectOption {
            element_ref: element_ref.ok_or_else(|| HubError::InvalidInput {
                field: Some("ref".into()),
                message: "select_option requires `ref`".into(),
            })?,
            value,
            label,
        }),
        "scroll" => Ok(BrowserAction::Scroll {
            direction: direction.unwrap_or_else(|| "down".into()),
            amount_px,
            element_ref,
        }),
        "hover" => Ok(BrowserAction::Hover { element_ref, x, y }),
        "wait_for" => Ok(BrowserAction::WaitFor {
            text,
            selector,
            url_contains,
            network_idle_ms,
            timeout_ms,
        }),
        "set_input_files" => Ok(BrowserAction::SetInputFiles {
            element_ref: element_ref.ok_or_else(|| HubError::InvalidInput {
                field: Some("ref".into()),
                message: "set_input_files requires `ref`".into(),
            })?,
            staged_filename: staged_filename.ok_or_else(|| HubError::InvalidInput {
                field: Some("staged_filename".into()),
                message: "set_input_files requires `staged_filename`".into(),
            })?,
        }),
        other => Err(HubError::InvalidInput {
            field: Some("action".into()),
            message: format!("unknown browser action '{other}'"),
        }),
    }
}

pub async fn dispatch_async(
    hub: &Arc<Hub>,
    authed: &AuthedAgent,
    tool: &str,
    args: Value,
) -> HubResult<Value> {
    let actor = Actor::agent(authed.agent.id.to_string(), authed.agent.tier);
    match tool {
        "browser_web_search" => {
            let args: BrowserWebSearchArgs = parse_args(args)?;
            let resp =
                research::web_search(hub, &args.query, args.engine.as_deref(), args.limit).await?;
            Ok(serde_json::to_value(resp).unwrap_or_else(|_| json!({})))
        }
        "browser_read_page" => {
            let args: BrowserReadPageArgs = parse_args(args)?;
            let resp = research::read_page(hub, &args.url, args.max_chars).await?;
            Ok(serde_json::to_value(resp).unwrap_or_else(|_| json!({})))
        }
        "browser_image_search" => {
            let args: BrowserImageSearchArgs = parse_args(args)?;
            let resp = research::image_search(
                hub,
                &args.query,
                args.source.as_deref(),
                args.orientation.as_deref(),
                args.limit,
            )
            .await?;
            Ok(serde_json::to_value(resp).unwrap_or_else(|_| json!({})))
        }
        "browser_open_session" => {
            let args: BrowserOpenSessionArgs = parse_args(args)?;
            let project_id: Option<ProjectId> =
                parse_opt_id(args.project_id.as_deref(), "project_id")?;
            let task_id: Option<TaskId> = parse_opt_id(args.task_id.as_deref(), "task_id")?;
            let workspace_id: WorkspaceId =
                match parse_opt_id::<WorkspaceId>(args.workspace_id.as_deref(), "workspace_id")? {
                    Some(ws) => ws,
                    None => resolve_default_workspace(hub, project_id)?,
                };
            let _dev_port = args.dev_port;
            let view = hub
                .browser()
                .sessions
                .open_session(
                    hub,
                    OpenSessionInput {
                        workspace_id,
                        project_id,
                        task_id,
                        attempt_id: None,
                        agent_id: Some(authed.agent.id.to_string()),
                        viewport: Some(ViewportPreset::from_opt_str(args.viewport.as_deref())),
                        attach_debug_port: args.attach_debug_port,
                        binary_path: None,
                    },
                    &actor,
                )
                .await?;
            Ok(serde_json::to_value(view).unwrap_or_else(|_| json!({})))
        }
        "browser_navigate" => {
            let args: BrowserNavigateArgs = parse_args(args)?;
            let sid = parse_session_id(&args.session_id)?;
            let outcome = hub
                .browser()
                .sessions
                .navigate(hub, sid, &args.url, false)
                .await?;
            Ok(serde_json::to_value(outcome).unwrap_or_else(|_| json!({})))
        }
        "browser_snapshot" => {
            let args: BrowserSnapshotArgs = parse_args(args)?;
            let sid = parse_session_id(&args.session_id)?;
            let snap = hub
                .browser()
                .sessions
                .snapshot(
                    hub,
                    sid,
                    SnapshotOptions {
                        max_nodes: args.max_nodes,
                        scope_ref: args.scope_ref,
                        include_som_screenshot: args.include_som_screenshot.unwrap_or(false),
                    },
                    false,
                )
                .await?;
            Ok(serde_json::to_value(snap).unwrap_or_else(|_| json!({})))
        }
        "browser_act" => {
            let args: BrowserActArgs = parse_args(args)?;
            let sid = parse_session_id(&args.session_id)?;
            let action = build_action(
                &args.action,
                args.element_ref,
                args.x,
                args.y,
                args.button,
                args.click_count,
                args.text,
                args.clear_first,
                args.press_enter,
                args.key,
                args.value,
                args.label,
                args.direction,
                args.amount_px,
                args.selector,
                args.url_contains,
                args.network_idle_ms,
                args.timeout_ms,
                args.staged_filename,
            )?;
            let outcome = hub.browser().sessions.act(hub, sid, action, false).await?;
            Ok(serde_json::to_value(outcome).unwrap_or_else(|_| json!({})))
        }
        "browser_batch" => {
            let args: BrowserBatchArgs = parse_args(args)?;
            let sid = parse_session_id(&args.session_id)?;
            let mut steps = Vec::with_capacity(args.steps.len());
            for step in args.steps {
                steps.push(build_action(
                    &step.action,
                    step.element_ref,
                    step.x,
                    step.y,
                    step.button,
                    step.click_count,
                    step.text,
                    step.clear_first,
                    step.press_enter,
                    step.key,
                    step.value,
                    step.label,
                    step.direction,
                    step.amount_px,
                    step.selector,
                    step.url_contains,
                    step.network_idle_ms,
                    step.timeout_ms,
                    step.staged_filename,
                )?);
            }
            let outcome = hub
                .browser()
                .sessions
                .batch(
                    hub,
                    sid,
                    steps,
                    args.stop_on_error.unwrap_or(true),
                    args.stop_on_navigation.unwrap_or(true),
                )
                .await?;
            Ok(serde_json::to_value(outcome).unwrap_or_else(|_| json!({})))
        }
        "browser_screenshot" => {
            let args: BrowserScreenshotArgs = parse_args(args)?;
            let sid = parse_session_id(&args.session_id)?;
            let attach_to_task_id =
                parse_opt_id::<TaskId>(args.attach_to_task_id.as_deref(), "attach_to_task_id")?;
            let receipt = hub
                .browser()
                .sessions
                .screenshot(
                    hub,
                    sid,
                    ScreenshotOptions {
                        full_page: args.full_page.unwrap_or(false),
                        label: args.label,
                        include_som: args.include_som.unwrap_or(false),
                        attach_to_task_id,
                        fencing_token: args.fencing_token,
                    },
                    &actor,
                )
                .await?;
            Ok(serde_json::to_value(receipt).unwrap_or_else(|_| json!({})))
        }
        "browser_diagnostics" => {
            let args: BrowserDiagnosticsArgs = parse_args(args)?;
            let sid = parse_session_id(&args.session_id)?;
            let diag = hub
                .browser()
                .sessions
                .diagnostics(
                    sid,
                    DiagnosticsFilter {
                        console_levels: args.console_levels,
                        failed_network_only: args.failed_network_only.unwrap_or(false),
                        clear: args.clear.unwrap_or(false),
                    },
                )
                .await?;
            Ok(serde_json::to_value(diag).unwrap_or_else(|_| json!({})))
        }
        "browser_upload_stage" => {
            let args: BrowserUploadStageArgs = parse_args(args)?;
            let sid = parse_session_id(&args.session_id)?;
            let staged = hub
                .browser()
                .sessions
                .stage_upload(sid, &args.filename, &args.data_base64)
                .await?;
            Ok(json!({ "staged_filename": staged }))
        }
        "browser_close_session" => {
            let args: BrowserCloseSessionArgs = parse_args(args)?;
            let sid = parse_session_id(&args.session_id)?;
            hub.browser()
                .sessions
                .close_session(hub, sid, &actor)
                .await?;
            Ok(json!({ "closed": true, "session_id": sid.to_string() }))
        }
        other => Err(HubError::InvalidInput {
            field: Some("name".into()),
            message: format!("unknown browser tool '{other}'"),
        }),
    }
}
