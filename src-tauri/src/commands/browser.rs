//! Tauri IPC commands & TypeScript DTOs for the In-App Browser & Agentic
//! Browser-Use System (B9 / §5.2).
//!
//! All commands enforce `"main"` webview isolation and route straight through
//! `hierarchy_hub::browser` so human UI controls and MCP agents share one path.

use std::sync::Arc;

use hierarchy_hub::Hub;
use hierarchy_hub::actor::Actor;
use hierarchy_hub::browser::actions::BrowserAction;
use hierarchy_hub::browser::cdp::{DetectedBrowserRuntime, detect_local_browsers};
use hierarchy_hub::browser::diagnostics::{
    ConsoleEntry, DiagnosticsFilter, DiagnosticsSnapshot, NetworkEntry,
};
use hierarchy_hub::browser::host_facts::{
    BrowserHostFactRow, BrowserHostFactsSummary, VerifiedScreenshotReceipt, list_host_facts,
};
use hierarchy_hub::browser::manager::{
    BrowserSessionView, NavigateOutcome, OpenSessionInput, ScreenshotOptions, ViewportPreset,
    resolve_default_workspace,
};
use hierarchy_hub::browser::policy::{
    ActionKind, BrowserActuationRule, PendingPermissionRequest, PermissionDecision,
    PermissionDecisionKind, RuleEffect, RuleScope, UpsertRuleInput, delete_rule, list_rules,
    upsert_rule,
};
use hierarchy_hub::browser::research::{
    self, ImageSearchHit, ImageSearchResponse, ReadPageResponse, WebSearchHit, WebSearchResponse,
};
use hierarchy_hub::browser::screencast::{HumanInputEvent, KeyframeMeta, ScreencastFrame};
use hierarchy_hub::browser::snapshot::{
    AxElementRef, BrowserSnapshot, ElementRect, SnapshotOptions,
};
use hierarchy_hub::error::{HubError, HubResult};
use hierarchy_hub::ids::{BrowserRuleId, BrowserSessionId, ProjectId, TaskId, WorkspaceId};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, State, Webview};
use ts_rs::TS;

use crate::ai_browser::AiResearchState;
use crate::commands::hub_blocking;

fn require_main(webview: &Webview) -> HubResult<()> {
    if webview.label() != "main" {
        return Err(HubError::Forbidden {
            action: "invoke browser hub command".into(),
            actor: webview.label().to_string(),
        });
    }
    Ok(())
}

// ── Exported TypeScript DTOs ─────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BrowserRuntimeDto {
    pub id: String,
    pub name: String,
    pub path: String,
    pub version: Option<String>,
    pub cdp_supported: bool,
}

impl From<DetectedBrowserRuntime> for BrowserRuntimeDto {
    fn from(r: DetectedBrowserRuntime) -> Self {
        Self {
            id: r.id,
            name: r.name,
            path: r.path,
            version: r.version,
            cdp_supported: r.cdp_supported,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BrowserSessionDto {
    pub id: String,
    pub workspace_id: String,
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    pub attempt_id: Option<String>,
    pub agent_id: Option<String>,
    pub engine: String,
    pub status: String,
    pub current_url: Option<String>,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub created_at: i64,
    pub last_active_at: i64,
    pub closed_at: Option<i64>,
    pub sandbox_upload_dir_hint: String,
    pub console_error_count: u32,
    pub failed_request_count: u32,
    pub takeover_active: bool,
    pub keyframe_count: usize,
}

impl From<BrowserSessionView> for BrowserSessionDto {
    fn from(s: BrowserSessionView) -> Self {
        Self {
            id: s.id,
            workspace_id: s.workspace_id,
            project_id: s.project_id,
            task_id: s.task_id,
            attempt_id: s.attempt_id,
            agent_id: s.agent_id,
            engine: s.engine,
            status: s.status,
            current_url: s.current_url,
            viewport_width: s.viewport_width,
            viewport_height: s.viewport_height,
            created_at: s.created_at,
            last_active_at: s.last_active_at,
            closed_at: s.closed_at,
            sandbox_upload_dir_hint: s.sandbox_upload_dir_hint,
            console_error_count: s.console_error_count,
            failed_request_count: s.failed_request_count,
            takeover_active: s.takeover_active,
            keyframe_count: s.keyframe_count,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BrowserNavigateDto {
    pub session_id: String,
    pub url: String,
    pub title: String,
    pub status_code: Option<i64>,
    pub origin: Option<String>,
    pub captcha_detected: bool,
    pub uploads_wiped: usize,
}

impl From<NavigateOutcome> for BrowserNavigateDto {
    fn from(o: NavigateOutcome) -> Self {
        Self {
            session_id: o.session_id,
            url: o.url,
            title: o.title,
            status_code: o.status_code,
            origin: o.origin,
            captcha_detected: o.captcha_detected,
            uploads_wiped: o.uploads_wiped,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ElementRectDto {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl From<ElementRect> for ElementRectDto {
    fn from(r: ElementRect) -> Self {
        Self {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct AxElementRefDto {
    pub ref_id: String,
    pub index: usize,
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    pub disabled: bool,
    pub selected: Option<bool>,
    pub checked: Option<String>,
    pub sensitive: bool,
    pub bounds: Option<ElementRectDto>,
}

impl From<AxElementRef> for AxElementRefDto {
    fn from(e: AxElementRef) -> Self {
        Self {
            ref_id: e.ref_id,
            index: e.index,
            role: e.role,
            name: e.name,
            value: e.value,
            disabled: e.disabled,
            selected: e.selected,
            checked: e.checked,
            sensitive: e.sensitive,
            bounds: e.bounds.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BrowserSnapshotDto {
    pub url: String,
    pub title: String,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub scroll_x: f64,
    pub scroll_y: f64,
    pub scroll_height: f64,
    pub text: String,
    pub elements: Vec<AxElementRefDto>,
    pub redacted_iframe_origins: Vec<String>,
    pub som_png_base64: Option<String>,
    pub captcha_detected: bool,
}

impl From<BrowserSnapshot> for BrowserSnapshotDto {
    fn from(s: BrowserSnapshot) -> Self {
        Self {
            url: s.url,
            title: s.title,
            viewport_width: s.viewport_width,
            viewport_height: s.viewport_height,
            scroll_x: s.scroll_x,
            scroll_y: s.scroll_y,
            scroll_height: s.scroll_height,
            text: s.text,
            elements: s.elements.into_iter().map(Into::into).collect(),
            redacted_iframe_origins: s.redacted_iframe_origins,
            som_png_base64: s.som_png_base64,
            captcha_detected: s.captcha_detected,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BrowserScreenshotDto {
    pub artifact_id: Option<String>,
    pub evidence_id: Option<String>,
    pub sha256: String,
    pub size_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub url: String,
    pub provenance: String,
    pub created_at: i64,
}

impl From<VerifiedScreenshotReceipt> for BrowserScreenshotDto {
    fn from(r: VerifiedScreenshotReceipt) -> Self {
        Self {
            artifact_id: r.artifact_id,
            evidence_id: r.evidence_id,
            sha256: r.sha256,
            size_bytes: r.size_bytes,
            width: r.width,
            height: r.height,
            url: r.url,
            provenance: r.provenance,
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BrowserConsoleEntryDto {
    pub level: String,
    pub text: String,
    pub source: String,
    pub ts: i64,
    pub uncaught: bool,
}

impl From<ConsoleEntry> for BrowserConsoleEntryDto {
    fn from(c: ConsoleEntry) -> Self {
        Self {
            level: c.level,
            text: c.text,
            source: c.source,
            ts: c.ts,
            uncaught: c.uncaught,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BrowserNetworkEntryDto {
    pub request_id: String,
    pub method: String,
    pub url: String,
    pub status: Option<u16>,
    pub failed: bool,
    pub error_text: Option<String>,
    pub resource_type: Option<String>,
    pub ts: i64,
}

impl From<NetworkEntry> for BrowserNetworkEntryDto {
    fn from(n: NetworkEntry) -> Self {
        Self {
            request_id: n.request_id,
            method: n.method,
            url: n.url,
            status: n.status,
            failed: n.failed,
            error_text: n.error_text,
            resource_type: n.resource_type,
            ts: n.ts,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BrowserDiagnosticsDto {
    pub console: Vec<BrowserConsoleEntryDto>,
    pub network: Vec<BrowserNetworkEntryDto>,
    pub console_error_count: u32,
    pub uncaught_exception_count: u32,
    pub failed_request_count: u32,
}

impl From<DiagnosticsSnapshot> for BrowserDiagnosticsDto {
    fn from(d: DiagnosticsSnapshot) -> Self {
        Self {
            console: d.console.into_iter().map(Into::into).collect(),
            network: d.network.into_iter().map(Into::into).collect(),
            console_error_count: d.console_error_count,
            uncaught_exception_count: d.uncaught_exception_count,
            failed_request_count: d.failed_request_count,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ScreencastFrameDto {
    pub session_id: String,
    pub data_base64: String,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub seq: u64,
    pub ts: i64,
    pub cursor_x: Option<f64>,
    pub cursor_y: Option<f64>,
}

impl From<ScreencastFrame> for ScreencastFrameDto {
    fn from(f: ScreencastFrame) -> Self {
        Self {
            session_id: f.session_id,
            data_base64: f.data_base64,
            mime: f.mime,
            width: f.width,
            height: f.height,
            seq: f.seq,
            ts: f.ts,
            cursor_x: f.cursor_x,
            cursor_y: f.cursor_y,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BrowserKeyframeDto {
    pub index: usize,
    pub ts: i64,
    pub url: String,
    pub label: String,
    pub data_base64: String,
}

impl From<KeyframeMeta> for BrowserKeyframeDto {
    fn from(k: KeyframeMeta) -> Self {
        Self {
            index: k.index,
            ts: k.ts,
            url: k.url,
            label: k.label,
            data_base64: k.data_base64,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BrowserRuleDto {
    pub id: String,
    pub scope: String,
    pub scope_ref: String,
    pub action_kind: String,
    pub origin_glob: String,
    pub effect: String,
    pub created_by: String,
    pub created_at: i64,
}

impl From<BrowserActuationRule> for BrowserRuleDto {
    fn from(r: BrowserActuationRule) -> Self {
        Self {
            id: r.id.to_string(),
            scope: r.scope.as_str().to_string(),
            scope_ref: r.scope_ref,
            action_kind: r.action_kind.as_str().to_string(),
            origin_glob: r.origin_glob,
            effect: r.effect.as_str().to_string(),
            created_by: r.created_by,
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BrowserPermissionRequestDto {
    pub request_id: String,
    pub session_id: String,
    pub workspace_id: String,
    pub project_id: Option<String>,
    pub agent_id: Option<String>,
    pub task_id: Option<String>,
    pub action: String,
    pub origin: String,
    pub url: String,
    pub reason: Option<String>,
    pub created_at: i64,
}

impl From<PendingPermissionRequest> for BrowserPermissionRequestDto {
    fn from(p: PendingPermissionRequest) -> Self {
        Self {
            request_id: p.request_id,
            session_id: p.session_id,
            workspace_id: p.workspace_id,
            project_id: p.project_id,
            agent_id: p.agent_id,
            task_id: p.task_id,
            action: p.action,
            origin: p.origin,
            url: p.url,
            reason: p.reason,
            created_at: p.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BrowserHostFactDto {
    pub id: String,
    pub session_id: String,
    pub task_id: Option<String>,
    pub attempt_id: Option<String>,
    pub step_index: i64,
    pub event_kind: String,
    pub origin: Option<String>,
    pub url_redacted: Option<String>,
    pub status_code: Option<i64>,
    pub block_reason: Option<String>,
    pub vault_artifact_id: Option<String>,
    pub vault_sha256: Option<String>,
    pub console_error_delta: i64,
    pub failed_request_delta: i64,
    pub details_json: String,
    pub created_at: i64,
}

impl From<BrowserHostFactRow> for BrowserHostFactDto {
    fn from(f: BrowserHostFactRow) -> Self {
        Self {
            id: f.id.to_string(),
            session_id: f.session_id.to_string(),
            task_id: f.task_id.map(|t| t.to_string()),
            attempt_id: f.attempt_id,
            step_index: f.step_index,
            event_kind: f.event_kind,
            origin: f.origin,
            url_redacted: f.url_redacted,
            status_code: f.status_code,
            block_reason: f.block_reason,
            vault_artifact_id: f.vault_artifact_id,
            vault_sha256: f.vault_sha256,
            console_error_delta: f.console_error_delta,
            failed_request_delta: f.failed_request_delta,
            details_json: f.details_json,
            created_at: f.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BrowserHostFactsSummaryDto {
    pub total_facts: usize,
    pub visited_origins: Vec<String>,
    pub blocked_origins: Vec<String>,
    pub declined_origins: Vec<String>,
    pub console_error_count: i64,
    pub failed_request_count: i64,
    pub verified_screenshot_shas: Vec<String>,
    pub facts: Vec<BrowserHostFactDto>,
}

impl From<BrowserHostFactsSummary> for BrowserHostFactsSummaryDto {
    fn from(s: BrowserHostFactsSummary) -> Self {
        Self {
            total_facts: s.total_facts,
            visited_origins: s.visited_origins,
            blocked_origins: s.blocked_origins,
            declined_origins: s.declined_origins,
            console_error_count: s.console_error_count,
            failed_request_count: s.failed_request_count,
            verified_screenshot_shas: s.verified_screenshot_shas,
            facts: s.facts.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct WebSearchHitDto {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

impl From<WebSearchHit> for WebSearchHitDto {
    fn from(h: WebSearchHit) -> Self {
        Self {
            title: h.title,
            url: h.url,
            snippet: h.snippet,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct WebSearchResponseDto {
    pub engine: String,
    pub results: Vec<WebSearchHitDto>,
    pub fallback_notes: Vec<String>,
}

impl From<WebSearchResponse> for WebSearchResponseDto {
    fn from(r: WebSearchResponse) -> Self {
        Self {
            engine: r.engine,
            results: r.results.into_iter().map(Into::into).collect(),
            fallback_notes: r.fallback_notes,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ReadPageResponseDto {
    pub title: String,
    pub url: String,
    pub excerpt: String,
    pub content: String,
    pub truncated: bool,
}

impl From<ReadPageResponse> for ReadPageResponseDto {
    fn from(r: ReadPageResponse) -> Self {
        Self {
            title: r.title,
            url: r.url,
            excerpt: r.excerpt,
            content: r.content,
            truncated: r.truncated,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ImageSearchHitDto {
    pub url: String,
    pub alt: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub source: String,
    pub attribution: Option<String>,
}

impl From<ImageSearchHit> for ImageSearchHitDto {
    fn from(h: ImageSearchHit) -> Self {
        Self {
            url: h.url,
            alt: h.alt,
            width: h.width,
            height: h.height,
            source: h.source,
            attribution: h.attribution,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ImageSearchResponseDto {
    pub source: String,
    pub results: Vec<ImageSearchHitDto>,
    pub fallback_notes: Vec<String>,
}

impl From<ImageSearchResponse> for ImageSearchResponseDto {
    fn from(r: ImageSearchResponse) -> Self {
        Self {
            source: r.source,
            results: r.results.into_iter().map(Into::into).collect(),
            fallback_notes: r.fallback_notes,
        }
    }
}

// ── Tauri Commands ───────────────────────────────────────────────────────────

#[tauri::command]
pub async fn browser_runtime_detect(webview: Webview) -> HubResult<Vec<BrowserRuntimeDto>> {
    require_main(&webview)?;
    let list = tokio::task::spawn_blocking(detect_local_browsers)
        .await
        .map_err(|err| HubError::internal(err.to_string()))?;
    Ok(list.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub async fn browser_session_list(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    workspace_id: Option<String>,
) -> HubResult<Vec<BrowserSessionDto>> {
    require_main(&webview)?;
    let ws = workspace_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.parse::<WorkspaceId>())
        .transpose()
        .map_err(|_| HubError::invalid_input("invalid workspace_id"))?;
    let list = hub.browser().sessions.list_sessions(&hub, ws).await?;
    Ok(list.into_iter().map(Into::into).collect())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn browser_session_open(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    workspace_id: Option<String>,
    project_id: Option<String>,
    task_id: Option<String>,
    viewport: Option<String>,
    attach_debug_port: Option<u16>,
) -> HubResult<BrowserSessionDto> {
    require_main(&webview)?;
    let pid = project_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.parse::<ProjectId>())
        .transpose()
        .map_err(|_| HubError::invalid_input("invalid project_id"))?;
    let tid = task_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.parse::<TaskId>())
        .transpose()
        .map_err(|_| HubError::invalid_input("invalid task_id"))?;
    let ws = match workspace_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.parse::<WorkspaceId>())
        .transpose()
        .map_err(|_| HubError::invalid_input("invalid workspace_id"))?
    {
        Some(w) => w,
        None => resolve_default_workspace(&hub, pid)?,
    };
    let view = hub
        .browser()
        .sessions
        .open_session(
            &hub,
            OpenSessionInput {
                workspace_id: ws,
                project_id: pid,
                task_id: tid,
                attempt_id: None,
                agent_id: None,
                viewport: Some(ViewportPreset::from_opt_str(viewport.as_deref())),
                attach_debug_port,
                binary_path: None,
            },
            &Actor::human(),
        )
        .await?;
    Ok(view.into())
}

#[tauri::command]
pub async fn browser_session_navigate(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    session_id: String,
    url: String,
) -> HubResult<BrowserNavigateDto> {
    require_main(&webview)?;
    let sid: BrowserSessionId = session_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid session_id"))?;
    let out = hub
        .browser()
        .sessions
        .navigate(&hub, sid, &url, true)
        .await?;
    Ok(out.into())
}

#[tauri::command]
pub async fn browser_session_snapshot(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    session_id: String,
    max_nodes: Option<usize>,
    scope_ref: Option<String>,
    include_som_screenshot: Option<bool>,
) -> HubResult<BrowserSnapshotDto> {
    require_main(&webview)?;
    let sid: BrowserSessionId = session_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid session_id"))?;
    let snap = hub
        .browser()
        .sessions
        .snapshot(
            &hub,
            sid,
            SnapshotOptions {
                max_nodes,
                scope_ref,
                include_som_screenshot: include_som_screenshot.unwrap_or(false),
            },
            true,
        )
        .await?;
    Ok(snap.into())
}

#[tauri::command]
pub async fn browser_session_act(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    session_id: String,
    action: serde_json::Value,
) -> HubResult<serde_json::Value> {
    require_main(&webview)?;
    let sid: BrowserSessionId = session_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid session_id"))?;
    let parsed: BrowserAction = serde_json::from_value(action)
        .map_err(|err| HubError::invalid_input(format!("invalid browser action: {err}")))?;
    let out = hub.browser().sessions.act(&hub, sid, parsed, true).await?;
    Ok(serde_json::to_value(out).unwrap_or_else(|_| serde_json::json!({})))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn browser_session_screenshot(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    session_id: String,
    full_page: Option<bool>,
    label: Option<String>,
    include_som: Option<bool>,
    attach_to_task_id: Option<String>,
    fencing_token: Option<i64>,
) -> HubResult<BrowserScreenshotDto> {
    require_main(&webview)?;
    let sid: BrowserSessionId = session_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid session_id"))?;
    let tid = attach_to_task_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.parse::<TaskId>())
        .transpose()
        .map_err(|_| HubError::invalid_input("invalid attach_to_task_id"))?;
    let receipt = hub
        .browser()
        .sessions
        .screenshot(
            &hub,
            sid,
            ScreenshotOptions {
                full_page: full_page.unwrap_or(false),
                label,
                include_som: include_som.unwrap_or(false),
                attach_to_task_id: tid,
                fencing_token,
            },
            &Actor::human(),
        )
        .await?;
    Ok(receipt.into())
}

#[tauri::command]
pub async fn browser_session_diagnostics(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    session_id: String,
    console_levels: Option<Vec<String>>,
    failed_network_only: Option<bool>,
    clear: Option<bool>,
) -> HubResult<BrowserDiagnosticsDto> {
    require_main(&webview)?;
    let sid: BrowserSessionId = session_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid session_id"))?;
    let diag = hub
        .browser()
        .sessions
        .diagnostics(
            sid,
            DiagnosticsFilter {
                console_levels,
                failed_network_only: failed_network_only.unwrap_or(false),
                clear: clear.unwrap_or(false),
            },
        )
        .await?;
    Ok(diag.into())
}

#[tauri::command]
pub async fn browser_session_stream(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    session_id: String,
    on_frame: Channel<ScreencastFrameDto>,
) -> HubResult<()> {
    require_main(&webview)?;
    let sid: BrowserSessionId = session_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid session_id"))?;
    let mut rx = hub.browser().sessions.subscribe_screencast(sid).await?;
    let hub_clone = hub.inner().clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(frame) => {
                    if on_frame.send(frame.into()).is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
        drop(rx);
        hub_clone
            .browser()
            .sessions
            .stop_screencast_if_unused(sid)
            .await;
    });
    Ok(())
}

#[tauri::command]
pub async fn browser_session_takeover(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    session_id: String,
    active: bool,
) -> HubResult<BrowserSessionDto> {
    require_main(&webview)?;
    let sid: BrowserSessionId = session_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid session_id"))?;
    let view = hub
        .browser()
        .sessions
        .set_takeover(&hub, sid, active)
        .await?;
    Ok(view.into())
}

#[tauri::command]
pub async fn browser_session_human_input(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    session_id: String,
    event: serde_json::Value,
) -> HubResult<()> {
    require_main(&webview)?;
    let sid: BrowserSessionId = session_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid session_id"))?;
    let parsed: HumanInputEvent = serde_json::from_value(event)
        .map_err(|err| HubError::invalid_input(format!("invalid human input event: {err}")))?;
    hub.browser().sessions.send_human_input(sid, parsed).await
}

#[tauri::command]
pub async fn browser_session_popout(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    session_id: String,
) -> HubResult<String> {
    require_main(&webview)?;
    let sid: BrowserSessionId = session_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid session_id"))?;
    hub.browser().sessions.popout_session(sid).await
}

#[tauri::command]
pub async fn browser_session_close(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    session_id: String,
) -> HubResult<()> {
    require_main(&webview)?;
    let sid: BrowserSessionId = session_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid session_id"))?;
    hub.browser()
        .sessions
        .close_session(&hub, sid, &Actor::human())
        .await
}

#[tauri::command]
pub async fn browser_session_stage_upload(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    session_id: String,
    filename: String,
    data_base64: String,
) -> HubResult<String> {
    require_main(&webview)?;
    let sid: BrowserSessionId = session_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid session_id"))?;
    hub.browser()
        .sessions
        .stage_upload(sid, &filename, &data_base64)
        .await
}

#[tauri::command]
pub async fn browser_keyframes_list(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    session_id: String,
) -> HubResult<Vec<BrowserKeyframeDto>> {
    require_main(&webview)?;
    let sid: BrowserSessionId = session_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid session_id"))?;
    let list = hub.browser().sessions.list_keyframes(sid).await?;
    Ok(list.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub async fn browser_permission_pending(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
) -> HubResult<Vec<BrowserPermissionRequestDto>> {
    require_main(&webview)?;
    Ok(hub
        .browser()
        .permissions
        .list_pending()
        .into_iter()
        .map(Into::into)
        .collect())
}

#[tauri::command]
pub async fn browser_permission_respond(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    request_id: String,
    decision: String,
    note: Option<String>,
) -> HubResult<BrowserPermissionRequestDto> {
    require_main(&webview)?;
    let kind: PermissionDecisionKind = decision
        .parse()
        .map_err(|err: String| HubError::invalid_input(err))?;
    let resolved = hub.browser().permissions.respond(
        &request_id,
        PermissionDecision {
            decision: kind,
            note,
        },
    )?;
    Ok(resolved.into())
}

#[tauri::command]
pub async fn browser_rules_list(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    scope: Option<String>,
    scope_ref: Option<String>,
) -> HubResult<Vec<BrowserRuleDto>> {
    require_main(&webview)?;
    let parsed_scope = scope
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.parse::<RuleScope>())
        .transpose()
        .map_err(|err: String| HubError::invalid_input(err))?;
    let list = hub_blocking(&hub, move |hub| {
        list_rules(hub, parsed_scope, scope_ref.as_deref())
    })
    .await?;
    Ok(list.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub async fn browser_rules_upsert(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    scope: String,
    scope_ref: String,
    action_kind: String,
    origin_glob: String,
    effect: String,
) -> HubResult<BrowserRuleDto> {
    require_main(&webview)?;
    let parsed_scope: RuleScope = scope
        .parse()
        .map_err(|err: String| HubError::invalid_input(err))?;
    let parsed_action: ActionKind = action_kind
        .parse()
        .map_err(|err: String| HubError::invalid_input(err))?;
    let parsed_effect: RuleEffect = effect
        .parse()
        .map_err(|err: String| HubError::invalid_input(err))?;
    let rule = hub_blocking(&hub, move |hub| {
        upsert_rule(
            hub,
            UpsertRuleInput {
                scope: parsed_scope,
                scope_ref,
                action_kind: parsed_action,
                origin_glob,
                effect: parsed_effect,
            },
            &Actor::human(),
        )
    })
    .await?;
    Ok(rule.into())
}

#[tauri::command]
pub async fn browser_rules_delete(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    id: String,
) -> HubResult<()> {
    require_main(&webview)?;
    let rid: BrowserRuleId = id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid browser rule id"))?;
    hub_blocking(&hub, move |hub| delete_rule(hub, rid, &Actor::human())).await
}

#[tauri::command]
pub async fn browser_host_facts_list(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    task_id: Option<String>,
    session_id: Option<String>,
) -> HubResult<BrowserHostFactsSummaryDto> {
    require_main(&webview)?;
    let tid = task_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.parse::<TaskId>())
        .transpose()
        .map_err(|_| HubError::invalid_input("invalid task_id"))?;
    let sid = session_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.parse::<BrowserSessionId>())
        .transpose()
        .map_err(|_| HubError::invalid_input("invalid session_id"))?;
    let summary = hub_blocking(&hub, move |hub| list_host_facts(hub, tid, sid)).await?;
    Ok(summary.into())
}

#[tauri::command]
pub async fn project_dev_ports_get(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    project_id: String,
) -> HubResult<Vec<u16>> {
    require_main(&webview)?;
    let pid: ProjectId = project_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid project_id"))?;
    hub_blocking(&hub, move |hub| {
        hierarchy_hub::project::get_dev_ports(hub, pid)
    })
    .await
}

#[tauri::command]
pub async fn project_dev_ports_set(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    project_id: String,
    ports: Vec<u16>,
) -> HubResult<Vec<u16>> {
    require_main(&webview)?;
    let pid: ProjectId = project_id
        .parse()
        .map_err(|_| HubError::invalid_input("invalid project_id"))?;
    hub_blocking(&hub, move |hub| {
        hierarchy_hub::project::set_dev_ports(hub, pid, ports, &Actor::human())
    })
    .await
}

#[tauri::command]
pub async fn browser_ai_web_search(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    query: String,
    engine: Option<String>,
    limit: Option<usize>,
) -> HubResult<WebSearchResponseDto> {
    require_main(&webview)?;
    let res = research::web_search(&hub, &query, engine.as_deref(), limit).await?;
    Ok(res.into())
}

#[tauri::command]
pub async fn browser_ai_read_page(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    url: String,
    max_chars: Option<usize>,
) -> HubResult<ReadPageResponseDto> {
    require_main(&webview)?;
    let res = research::read_page(&hub, &url, max_chars).await?;
    Ok(res.into())
}

#[tauri::command]
pub async fn browser_ai_image_search(
    webview: Webview,
    hub: State<'_, Arc<Hub>>,
    query: String,
    source: Option<String>,
    orientation: Option<String>,
    limit: Option<usize>,
) -> HubResult<ImageSearchResponseDto> {
    require_main(&webview)?;
    let res = research::image_search(
        &hub,
        &query,
        source.as_deref(),
        orientation.as_deref(),
        limit,
    )
    .await?;
    Ok(res.into())
}

#[tauri::command]
pub async fn browser_ai_cancel(
    app: AppHandle,
    webview: Webview,
    state: State<'_, Arc<AiResearchState>>,
) -> HubResult<()> {
    require_main(&webview)?;
    state.cancel_all(&app);
    Ok(())
}
