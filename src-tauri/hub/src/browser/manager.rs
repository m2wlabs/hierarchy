//! Unified `BrowserSessionManager` (B4 / B6 / B7 / B8).
//!
//! Coordinates parallel isolated CDP browser sessions (default max 4 per workspace),
//! persists session records to SQLite (`browser_sessions`), enforces policy + human
//! takeover locks, pumps live CDP events into redacted `DiagnosticsBuffer` and
//! `ScreencastFrame` subscribers, and writes tamper-evident `browser_host_facts`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine as _;
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex as AsyncMutex, broadcast};

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::{BrowserSessionId, ProjectId, TaskId, WorkspaceId};

use super::actions::{
    ActionOutcome, BatchOutcome, BrowserAction, MAX_BATCH_STEPS, current_page_url,
    execute_single_action,
};
use super::cdp::{CdpConnection, pick_preferred_browser_binary};
use super::diagnostics::{DiagnosticsBuffer, DiagnosticsFilter, DiagnosticsSnapshot};
use super::host_facts::{
    RecordFactInput, VerifiedScreenshotReceipt, record_fact, store_verified_screenshot,
};
use super::policy::{
    ActionKind, DEFAULT_PERMISSION_TIMEOUT_SECS, PolicyEvalContext, PolicyVerdict,
    await_human_permission, canonical_origin, detect_captcha_signature, evaluate_url,
    redact_url_query,
};
use super::sandbox::{MAX_KEYFRAMES_PER_SESSION, SessionSandbox};
use super::screencast::{
    HumanInputEvent, KeyframeMeta, ScreencastFrame, ack_screencast_frame, capture_jpeg_keyframe,
    dispatch_human_input, start_screencast, stop_screencast,
};
use super::snapshot::{
    AxElementRef, BrowserSnapshot, SnapshotOptions, capture_snapshot, mask_and_annotate_png,
    origin_of, probe_sensitive_rects,
};

pub const DEFAULT_MAX_CONCURRENT_SESSIONS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewportPreset {
    Desktop,
    Tablet,
    Mobile,
}

impl ViewportPreset {
    pub fn dimensions(self) -> (u32, u32) {
        match self {
            ViewportPreset::Desktop => (1280, 800),
            ViewportPreset::Tablet => (768, 1024),
            ViewportPreset::Mobile => (390, 844),
        }
    }

    pub fn from_opt_str(raw: Option<&str>) -> Self {
        match raw
            .unwrap_or("desktop")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "tablet" => ViewportPreset::Tablet,
            "mobile" => ViewportPreset::Mobile,
            _ => ViewportPreset::Desktop,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenSessionInput {
    pub workspace_id: WorkspaceId,
    pub project_id: Option<ProjectId>,
    pub task_id: Option<TaskId>,
    pub attempt_id: Option<String>,
    pub agent_id: Option<String>,
    pub viewport: Option<ViewportPreset>,
    pub attach_debug_port: Option<u16>,
    /// Optional explicit binary path override (primarily for tests).
    pub binary_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserSessionView {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NavigateOutcome {
    pub session_id: String,
    pub url: String,
    pub title: String,
    pub status_code: Option<i64>,
    pub origin: Option<String>,
    pub captcha_detected: bool,
    pub uploads_wiped: usize,
}

#[derive(Debug, Clone, Default)]
pub struct ScreenshotOptions {
    pub full_page: bool,
    pub label: Option<String>,
    pub include_som: bool,
    pub attach_to_task_id: Option<TaskId>,
    pub fencing_token: Option<i64>,
}

struct LiveSession {
    id: BrowserSessionId,
    workspace_id: WorkspaceId,
    project_id: Option<ProjectId>,
    task_id: Option<TaskId>,
    attempt_id: Option<String>,
    agent_id: Option<String>,
    engine: String,
    viewport_width: u32,
    viewport_height: u32,
    created_at: i64,
    cdp: Arc<CdpConnection>,
    browser_context_id: String,
    target_id: String,
    cdp_session_id: String,
    sandbox: SessionSandbox,
    status: AsyncMutex<String>,
    current_url: AsyncMutex<Option<String>>,
    last_origin: AsyncMutex<Option<String>>,
    refs: AsyncMutex<HashMap<String, AxElementRef>>,
    diagnostics: Arc<AsyncMutex<DiagnosticsBuffer>>,
    keyframes: Arc<AsyncMutex<Vec<KeyframeMeta>>>,
    takeover_active: AtomicBool,
    screencast_active: AtomicBool,
    step_counter: AtomicI64,
    cursor: Arc<AsyncMutex<Option<(f64, f64)>>>,
    frame_tx: broadcast::Sender<ScreencastFrame>,
    pump_task: tokio::task::JoinHandle<()>,
    /// Turn mutex serializing agent commands on this tab.
    turn_lock: AsyncMutex<()>,
}

impl Drop for LiveSession {
    fn drop(&mut self) {
        self.pump_task.abort();
    }
}

#[derive(Default)]
pub struct BrowserSessionManager {
    sessions: AsyncMutex<HashMap<BrowserSessionId, Arc<LiveSession>>>,
}

impl BrowserSessionManager {
    /// Open a new isolated CDP session (respecting per-workspace concurrency limits).
    pub async fn open_session(
        &self,
        hub: &Hub,
        input: OpenSessionInput,
        actor: &Actor,
    ) -> HubResult<BrowserSessionView> {
        let max_sessions = max_concurrent_sessions(hub);
        {
            let guard = self.sessions.lock().await;
            let active_in_ws = guard
                .values()
                .filter(|s| s.workspace_id == input.workspace_id)
                .count();
            if active_in_ws >= max_sessions {
                return Err(HubError::BrowserSessionLimit { max: max_sessions });
            }
        }

        let session_id = BrowserSessionId::new();
        let (vw, vh) = input
            .viewport
            .unwrap_or(ViewportPreset::Desktop)
            .dimensions();
        let sandbox = SessionSandbox::for_session(hub.data_dir(), session_id)?;

        let (cdp, engine) = if let Some(port) = input.attach_debug_port {
            (
                CdpConnection::attach_local(port).await?,
                "cdp_attached".to_string(),
            )
        } else {
            let bin = match input.binary_path {
                Some(p) => p,
                None => pick_preferred_browser_binary()?,
            };
            (
                CdpConnection::launch_isolated(&bin, &sandbox.profile_dir, vw, vh, true).await?,
                "cdp_chromium".to_string(),
            )
        };

        let (browser_context_id, target_id, cdp_session_id) =
            cdp.create_isolated_target(vw, vh).await?;

        let now = hub.clock().now_ms();
        let diagnostics = Arc::new(AsyncMutex::new(DiagnosticsBuffer::default()));
        let keyframes = Arc::new(AsyncMutex::new(Vec::new()));
        let (frame_tx, _) = broadcast::channel::<ScreencastFrame>(16);
        let frame_seq = Arc::new(AtomicU64::new(0));
        let cursor = Arc::new(AsyncMutex::new(None));

        // Spawn background CDP event pump for diagnostics and live screencast backpressure.
        let pump_task = spawn_cdp_event_pump(
            cdp.clone(),
            cdp_session_id.clone(),
            session_id.to_string(),
            diagnostics.clone(),
            frame_tx.clone(),
            frame_seq.clone(),
            cursor.clone(),
            vw,
            vh,
        );

        let live = Arc::new(LiveSession {
            id: session_id,
            workspace_id: input.workspace_id,
            project_id: input.project_id,
            task_id: input.task_id,
            attempt_id: input.attempt_id.clone(),
            agent_id: input
                .agent_id
                .clone()
                .or_else(|| actor.id_str().map(str::to_string)),
            engine: engine.clone(),
            viewport_width: vw,
            viewport_height: vh,
            created_at: now,
            cdp,
            browser_context_id,
            target_id,
            cdp_session_id,
            sandbox: sandbox.clone(),
            status: AsyncMutex::new("idle".into()),
            current_url: AsyncMutex::new(Some("about:blank".into())),
            last_origin: AsyncMutex::new(None),
            refs: AsyncMutex::new(HashMap::new()),
            diagnostics,
            keyframes,
            takeover_active: AtomicBool::new(false),
            screencast_active: AtomicBool::new(false),
            step_counter: AtomicI64::new(0),
            cursor,
            frame_tx,
            pump_task,
            turn_lock: AsyncMutex::new(()),
        });

        // Persist row to SQLite.
        hub.db().write(|tx| {
            tx.execute(
                "INSERT INTO browser_sessions
                    (id, workspace_id, project_id, task_id, attempt_id, agent_id, engine, status,
                     current_url, viewport_width, viewport_height, created_at, last_active_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'idle', 'about:blank', ?8, ?9, ?10, ?10)",
                params![
                    session_id.to_string(),
                    input.workspace_id.to_string(),
                    input.project_id.map(|p| p.to_string()),
                    input.task_id.map(|t| t.to_string()),
                    input.attempt_id,
                    live.agent_id,
                    engine,
                    vw as i64,
                    vh as i64,
                    now,
                ],
            )?;
            audit::append(
                tx,
                AuditEntry::new(
                    now,
                    actor.kind.audit_type(),
                    "browser.session_opened",
                    "browser_session",
                )
                .entity_id(session_id.to_string())
                .workspace(input.workspace_id)
                .payload(json!({
                    "engine": engine,
                    "viewport": [vw, vh],
                    "taskId": input.task_id.map(|t| t.to_string()),
                })),
            )?;
            Ok(())
        })?;

        self.sessions.lock().await.insert(session_id, live.clone());

        let mut ev = HubEvent::new(
            now,
            "browser.session_opened",
            EntityRef::new("browser_session", session_id.to_string()),
            json!({
                "sessionId": session_id.to_string(),
                "engine": engine,
                "viewportWidth": vw,
                "viewportHeight": vh,
                "taskId": input.task_id.map(|t| t.to_string()),
                "agentId": live.agent_id,
            }),
        )
        .workspace(input.workspace_id.to_string());
        if let Some(pid) = input.project_id {
            ev = ev.project(pid.to_string());
        }
        hub.events().publish(ev);

        Ok(live_to_view(&live, now).await)
    }

    async fn get_live(&self, session_id: BrowserSessionId) -> HubResult<Arc<LiveSession>> {
        self.sessions
            .lock()
            .await
            .get(&session_id)
            .cloned()
            .ok_or_else(|| HubError::BrowserSessionNotFound {
                id: session_id.to_string(),
            })
    }

    /// Navigate a session to `raw_url`, enforcing `policy.rs`, interactive permission
    /// prompts, cross-origin `uploads/` wipe, and post-load CAPTCHA/Auth/Payment guards.
    pub async fn navigate(
        &self,
        hub: &Hub,
        session_id: BrowserSessionId,
        raw_url: &str,
        is_human: bool,
    ) -> HubResult<NavigateOutcome> {
        let live = self.get_live(session_id).await?;
        let _turn = live.turn_lock.lock().await;
        if !is_human && live.takeover_active.load(Ordering::SeqCst) {
            return Err(HubError::BrowserHumanTakeoverActive {
                session_id: session_id.to_string(),
            });
        }

        // 1. Pre-navigation policy gate (agents always checked; humans still blocked from Hub MCP/metadata).
        self.enforce_navigation_policy(hub, &live, raw_url, is_human)
            .await?;

        self.update_status(hub, &live, "running", Some(raw_url))
            .await;

        // 2. Navigate via CDP Page.navigate and wait briefly for load completion.
        let nav_res = live
            .cdp
            .send(
                Some(&live.cdp_session_id),
                "Page.navigate",
                json!({ "url": raw_url }),
            )
            .await?;
        if let Some(err_text) = nav_res.get("errorText").and_then(Value::as_str)
            && !err_text.is_empty()
        {
            self.update_status(hub, &live, "idle", None).await;
            return Err(HubError::BrowserActionFailed {
                message: format!("navigation failed: {err_text}"),
            });
        }
        wait_for_document_ready(&live.cdp, &live.cdp_session_id, Duration::from_secs(10)).await;

        let final_url = current_page_url(&live.cdp, &live.cdp_session_id)
            .await
            .unwrap_or_else(|_| raw_url.to_string());
        let final_origin = origin_of(&final_url);

        // 3. Wipe `uploads/` immediately on cross-origin navigation!
        let mut uploads_wiped = 0usize;
        {
            let mut prev = live.last_origin.lock().await;
            if prev.as_deref().is_some() && *prev != final_origin {
                uploads_wiped = live.sandbox.wipe_uploads().unwrap_or(0);
            }
            *prev = final_origin.clone();
        }
        *live.current_url.lock().await = Some(final_url.clone());

        // 4. Re-check post-redirect final URL against hard blocks & policy!
        if final_url != raw_url
            && let Err(err) = self
                .enforce_navigation_policy(hub, &live, &final_url, is_human)
                .await
        {
            // Bounce back to about:blank on hard-blocked redirect.
            let _ = live
                .cdp
                .send(
                    Some(&live.cdp_session_id),
                    "Page.navigate",
                    json!({ "url": "about:blank" }),
                )
                .await;
            return Err(err);
        }

        // 5. Inspect title & CAPTCHA signature.
        let (title, body_excerpt, markers) =
            read_title_and_challenge(&live.cdp, &live.cdp_session_id).await;
        let captcha = detect_captcha_signature(&title, &body_excerpt, &markers);

        let step = live.step_counter.fetch_add(1, Ordering::SeqCst);
        let (c_delta, n_delta) = live.diagnostics.lock().await.take_error_deltas();

        if captcha && !is_human {
            let _ = record_fact(
                hub,
                RecordFactInput {
                    session_id,
                    task_id: live.task_id,
                    attempt_id: live.attempt_id.clone(),
                    step_index: step,
                    event_kind: "blocked",
                    origin: final_origin.clone(),
                    url: Some(final_url.clone()),
                    status_code: None,
                    block_reason: Some("captcha".into()),
                    vault_artifact_id: None,
                    vault_sha256: None,
                    console_error_delta: c_delta,
                    failed_request_delta: n_delta,
                    details: json!({ "title": title, "markers": markers }),
                },
            );
            self.update_status(hub, &live, "waiting_human", Some(&final_url))
                .await;
            publish_human_required(
                hub,
                &live,
                "captcha",
                final_origin.as_deref().unwrap_or(""),
                &final_url,
            );
            return Err(HubError::BrowserCaptchaRequired {
                origin: final_origin.unwrap_or_default(),
                url: redact_url_query(&final_url),
            });
        }

        let _ = record_fact(
            hub,
            RecordFactInput {
                session_id,
                task_id: live.task_id,
                attempt_id: live.attempt_id.clone(),
                step_index: step,
                event_kind: "navigation",
                origin: final_origin.clone(),
                url: Some(final_url.clone()),
                status_code: Some(200),
                block_reason: None,
                vault_artifact_id: None,
                vault_sha256: None,
                console_error_delta: c_delta,
                failed_request_delta: n_delta,
                details: json!({ "title": title, "uploadsWiped": uploads_wiped }),
            },
        );

        capture_and_store_keyframe(hub, &live, &final_url, "navigate").await;
        self.update_status(hub, &live, "idle", Some(&final_url))
            .await;

        Ok(NavigateOutcome {
            session_id: session_id.to_string(),
            url: redact_url_query(&final_url),
            title,
            status_code: Some(200),
            origin: final_origin,
            captcha_detected: captcha,
            uploads_wiped,
        })
    }

    pub async fn snapshot(
        &self,
        hub: &Hub,
        session_id: BrowserSessionId,
        options: SnapshotOptions,
        is_human: bool,
    ) -> HubResult<BrowserSnapshot> {
        let live = self.get_live(session_id).await?;
        let _turn = live.turn_lock.lock().await;
        if !is_human && live.takeover_active.load(Ordering::SeqCst) {
            return Err(HubError::BrowserHumanTakeoverActive {
                session_id: session_id.to_string(),
            });
        }
        let existing_refs = live.refs.lock().await.clone();
        let allowed_iframes = HashSet::new();
        let snap = capture_snapshot(
            &live.cdp,
            &live.cdp_session_id,
            &options,
            &allowed_iframes,
            &existing_refs,
        )
        .await?;

        let mut next_refs = HashMap::with_capacity(snap.elements.len());
        for el in &snap.elements {
            next_refs.insert(el.ref_id.clone(), el.clone());
        }
        *live.refs.lock().await = next_refs;

        if snap.captcha_detected && !is_human {
            publish_human_required(
                hub,
                &live,
                "captcha",
                origin_of(&snap.url).as_deref().unwrap_or(""),
                &snap.url,
            );
        }
        Ok(snap)
    }

    pub async fn act(
        &self,
        hub: &Hub,
        session_id: BrowserSessionId,
        action: BrowserAction,
        is_human: bool,
    ) -> HubResult<ActionOutcome> {
        let live = self.get_live(session_id).await?;
        let _turn = live.turn_lock.lock().await;
        if !is_human && live.takeover_active.load(Ordering::SeqCst) {
            return Err(HubError::BrowserHumanTakeoverActive {
                session_id: session_id.to_string(),
            });
        }
        self.run_action_locked(hub, &live, &action, is_human).await
    }

    pub async fn batch(
        &self,
        hub: &Hub,
        session_id: BrowserSessionId,
        steps: Vec<BrowserAction>,
        stop_on_error: bool,
        stop_on_navigation: bool,
    ) -> HubResult<BatchOutcome> {
        if steps.is_empty() || steps.len() > MAX_BATCH_STEPS {
            return Err(HubError::InvalidInput {
                field: Some("steps".into()),
                message: format!("browser_batch requires 1..={MAX_BATCH_STEPS} steps"),
            });
        }
        let live = self.get_live(session_id).await?;
        let _turn = live.turn_lock.lock().await;
        let total = steps.len();
        let mut results = Vec::with_capacity(total);
        let start_url = live.current_url.lock().await.clone().unwrap_or_default();

        for step in &steps {
            if live.takeover_active.load(Ordering::SeqCst) {
                return Ok(BatchOutcome {
                    completed: results.len(),
                    total,
                    stopped_reason: Some("human_takeover_active".into()),
                    steps: results,
                });
            }
            match self.run_action_locked(hub, &live, step, false).await {
                Ok(outcome) => {
                    let navigated = !start_url.is_empty() && outcome.url != start_url;
                    results.push(outcome);
                    if stop_on_navigation && navigated {
                        return Ok(BatchOutcome {
                            completed: results.len(),
                            total,
                            stopped_reason: Some("navigation_detected".into()),
                            steps: results,
                        });
                    }
                }
                Err(err) => {
                    if stop_on_error
                        || matches!(
                            err,
                            HubError::BrowserAuthRequired { .. }
                                | HubError::BrowserPaymentRequired { .. }
                                | HubError::BrowserCaptchaRequired { .. }
                                | HubError::BrowserOriginDenied { .. }
                                | HubError::BrowserUrlBlocked { .. }
                                | HubError::BrowserHumanTakeoverActive { .. }
                        )
                    {
                        return Ok(BatchOutcome {
                            completed: results.len(),
                            total,
                            stopped_reason: Some(format!("{}: {}", err.code(), err)),
                            steps: results,
                        });
                    }
                }
            }
        }

        Ok(BatchOutcome {
            completed: results.len(),
            total,
            stopped_reason: None,
            steps: results,
        })
    }

    async fn run_action_locked(
        &self,
        hub: &Hub,
        live: &Arc<LiveSession>,
        action: &BrowserAction,
        is_human: bool,
    ) -> HubResult<ActionOutcome> {
        self.update_status(hub, live, "running", None).await;
        let refs = live.refs.lock().await.clone();
        let outcome = execute_single_action(
            &live.cdp,
            &live.cdp_session_id,
            action,
            &refs,
            &live.sandbox,
            (live.viewport_width, live.viewport_height),
        )
        .await;

        let outcome = match outcome {
            Ok(o) => o,
            Err(err) => {
                self.update_status(hub, live, "idle", None).await;
                return Err(err);
            }
        };

        if let Some((cx, cy)) = outcome.cursor {
            *live.cursor.lock().await = Some((cx, cy));
            hub.events().publish(
                HubEvent::new(
                    hub.clock().now_ms(),
                    "browser.cursor_moved",
                    EntityRef::new("browser_session", live.id.to_string()),
                    json!({
                        "sessionId": live.id.to_string(),
                        "x": cx,
                        "y": cy,
                        "action": outcome.action,
                    }),
                )
                .workspace(live.workspace_id.to_string()),
            );
        }

        // Check if the action triggered a cross-origin navigation or hard block!
        let next_origin = origin_of(&outcome.url);
        {
            let mut prev = live.last_origin.lock().await;
            if prev.as_deref().is_some() && *prev != next_origin {
                let _ = live.sandbox.wipe_uploads();
                if let Err(err) = self
                    .enforce_navigation_policy(hub, live, &outcome.url, is_human)
                    .await
                {
                    let _ = live
                        .cdp
                        .send(
                            Some(&live.cdp_session_id),
                            "Page.navigate",
                            json!({ "url": "about:blank" }),
                        )
                        .await;
                    return Err(err);
                }
            }
            *prev = next_origin.clone();
        }
        *live.current_url.lock().await = Some(outcome.url.clone());

        let step = live.step_counter.fetch_add(1, Ordering::SeqCst);
        let (c_delta, n_delta) = live.diagnostics.lock().await.take_error_deltas();
        let _ = record_fact(
            hub,
            RecordFactInput {
                session_id: live.id,
                task_id: live.task_id,
                attempt_id: live.attempt_id.clone(),
                step_index: step,
                event_kind: "action",
                origin: next_origin,
                url: Some(outcome.url.clone()),
                status_code: None,
                block_reason: None,
                vault_artifact_id: None,
                vault_sha256: None,
                console_error_delta: c_delta,
                failed_request_delta: n_delta,
                details: json!({
                    "action": outcome.action,
                    "detail": outcome.detail,
                }),
            },
        );

        capture_and_store_keyframe(hub, live, &outcome.url, &outcome.action).await;
        self.update_status(hub, live, "idle", Some(&outcome.url))
            .await;

        Ok(outcome)
    }

    /// Capture a PNG screenshot, scrub sensitive rects in Rust, encrypt directly into
    /// Phase 3's Evidence Vault, and optionally attach as verified task evidence.
    pub async fn screenshot(
        &self,
        hub: &Hub,
        session_id: BrowserSessionId,
        options: ScreenshotOptions,
        actor: &Actor,
    ) -> HubResult<VerifiedScreenshotReceipt> {
        let live = self.get_live(session_id).await?;
        let _turn = live.turn_lock.lock().await;

        let allowed_iframes = HashSet::new();
        let sensitive_rects =
            probe_sensitive_rects(&live.cdp, &live.cdp_session_id, &allowed_iframes)
                .await
                .unwrap_or_default();
        let elements: Vec<AxElementRef> = if options.include_som {
            live.refs.lock().await.values().cloned().collect()
        } else {
            Vec::new()
        };

        let shot = live
            .cdp
            .send(
                Some(&live.cdp_session_id),
                "Page.captureScreenshot",
                json!({
                    "format": "png",
                    "captureBeyondViewport": options.full_page,
                }),
            )
            .await?;
        let raw_b64 = shot.get("data").and_then(Value::as_str).ok_or_else(|| {
            HubError::BrowserActionFailed {
                message: "Page.captureScreenshot returned no image data".into(),
            }
        })?;
        let raw_png = base64::engine::general_purpose::STANDARD
            .decode(raw_b64)
            .map_err(|err| HubError::BrowserActionFailed {
                message: format!("invalid screenshot base64: {err}"),
            })?;

        // Scrub sensitive pixels (and optionally draw Set-of-Mark badges) in Rust BEFORE vault storage!
        let masked_png =
            mask_and_annotate_png(&raw_png, &sensitive_rects, &elements, options.include_som)?;
        let (width, height) = image::ImageReader::new(std::io::Cursor::new(&masked_png))
            .with_guessed_format()
            .ok()
            .and_then(|r| r.into_dimensions().ok())
            .unwrap_or((live.viewport_width, live.viewport_height));

        let url = current_page_url(&live.cdp, &live.cdp_session_id)
            .await
            .unwrap_or_else(|_| "about:blank".into());
        let origin = origin_of(&url);
        let step = live.step_counter.fetch_add(1, Ordering::SeqCst);
        let (c_delta, n_delta, total_c, total_n) = {
            let mut diag = live.diagnostics.lock().await;
            let (cd, nd) = diag.take_error_deltas();
            (
                cd,
                nd,
                diag.total_console_errors,
                diag.total_failed_requests,
            )
        };

        let attach = match (options.attach_to_task_id, options.fencing_token) {
            (Some(tid), Some(token)) => Some((tid, actor, token)),
            (Some(_), None) => {
                return Err(HubError::InvalidInput {
                    field: Some("fencing_token".into()),
                    message: "attaching a screenshot to a task requires a valid fencing_token"
                        .into(),
                });
            }
            _ => None,
        };

        store_verified_screenshot(
            hub,
            session_id,
            step,
            &url,
            origin,
            width,
            height,
            &masked_png,
            options.label.as_deref(),
            c_delta,
            n_delta,
            total_c,
            total_n,
            attach,
        )
    }

    pub async fn diagnostics(
        &self,
        session_id: BrowserSessionId,
        filter: DiagnosticsFilter,
    ) -> HubResult<DiagnosticsSnapshot> {
        let live = self.get_live(session_id).await?;
        let mut guard = live.diagnostics.lock().await;
        Ok(guard.snapshot(&filter))
    }

    pub async fn stage_upload(
        &self,
        session_id: BrowserSessionId,
        filename: &str,
        data_base64: &str,
    ) -> HubResult<String> {
        let live = self.get_live(session_id).await?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data_base64.trim())
            .map_err(|_| HubError::InvalidInput {
                field: Some("data_base64".into()),
                message: "invalid base64 payload".into(),
            })?;
        if bytes.len() > 25 * 1024 * 1024 {
            return Err(HubError::InvalidInput {
                field: Some("data_base64".into()),
                message: "staged upload exceeds 25 MB limit".into(),
            });
        }
        let path = live.sandbox.stage_upload_bytes(filename, &bytes)?;
        Ok(path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(filename)
            .to_string())
    }

    /// Activate or release Human Take Over on an agent session.
    pub async fn set_takeover(
        &self,
        hub: &Hub,
        session_id: BrowserSessionId,
        active: bool,
    ) -> HubResult<BrowserSessionView> {
        let live = self.get_live(session_id).await?;
        live.takeover_active.store(active, Ordering::SeqCst);
        let status = if active { "human_takeover" } else { "idle" };
        self.update_status(hub, &live, status, None).await;
        let now = hub.clock().now_ms();
        hub.events().publish(
            HubEvent::new(
                now,
                "browser.takeover_changed",
                EntityRef::new("browser_session", session_id.to_string()),
                json!({
                    "sessionId": session_id.to_string(),
                    "active": active,
                }),
            )
            .workspace(live.workspace_id.to_string()),
        );
        Ok(live_to_view(&live, now).await)
    }

    /// Forward human pointer/keyboard/wheel input to CDP while in Take Over (or interactive) mode.
    pub async fn send_human_input(
        &self,
        session_id: BrowserSessionId,
        event: HumanInputEvent,
    ) -> HubResult<()> {
        let live = self.get_live(session_id).await?;
        dispatch_human_input(&live.cdp, &live.cdp_session_id, &event).await
    }

    /// Subscribe to live JPEG screencast frames for a session (starts CDP screencast if idle).
    pub async fn subscribe_screencast(
        &self,
        session_id: BrowserSessionId,
    ) -> HubResult<broadcast::Receiver<ScreencastFrame>> {
        let live = self.get_live(session_id).await?;
        if !live.screencast_active.swap(true, Ordering::SeqCst) {
            let _ = start_screencast(
                &live.cdp,
                &live.cdp_session_id,
                live.viewport_width,
                live.viewport_height,
            )
            .await;
        }
        Ok(live.frame_tx.subscribe())
    }

    pub async fn stop_screencast_if_unused(&self, session_id: BrowserSessionId) {
        if let Ok(live) = self.get_live(session_id).await
            && live.frame_tx.receiver_count() == 0
            && live.screencast_active.swap(false, Ordering::SeqCst)
        {
            stop_screencast(&live.cdp, &live.cdp_session_id).await;
        }
    }

    /// Pop out the current session URL in a visible Chromium/Edge window for native passkey/autofill.
    pub async fn popout_session(&self, session_id: BrowserSessionId) -> HubResult<String> {
        let live = self.get_live(session_id).await?;
        let url = live
            .current_url
            .lock()
            .await
            .clone()
            .unwrap_or_else(|| "about:blank".into());
        let bin = pick_preferred_browser_binary()?;
        let _ = tokio::process::Command::new(bin)
            .arg(format!("--app={url}"))
            .arg("--no-first-run")
            .spawn()
            .map_err(|err| HubError::BrowserCdpUnavailable {
                message: format!("failed to launch native popout window: {err}"),
            })?;
        Ok(url)
    }

    pub async fn list_keyframes(
        &self,
        session_id: BrowserSessionId,
    ) -> HubResult<Vec<KeyframeMeta>> {
        if let Ok(live) = self.get_live(session_id).await {
            return Ok(live.keyframes.lock().await.clone());
        }
        Ok(Vec::new())
    }

    pub async fn list_sessions(
        &self,
        hub: &Hub,
        workspace_id: Option<WorkspaceId>,
    ) -> HubResult<Vec<BrowserSessionView>> {
        let live_map = self.sessions.lock().await;
        let mut live_views: HashMap<String, BrowserSessionView> = HashMap::new();
        let now = hub.clock().now_ms();
        for (id, live) in live_map.iter() {
            if workspace_id.is_none_or(|ws| ws == live.workspace_id) {
                live_views.insert(id.to_string(), live_to_view(live, now).await);
            }
        }
        drop(live_map);

        let rows = hub.db().read(|conn| {
            let mut sql = String::from(
                "SELECT id, workspace_id, project_id, task_id, attempt_id, agent_id, engine,
                        status, current_url, viewport_width, viewport_height,
                        created_at, last_active_at, closed_at
                 FROM browser_sessions",
            );
            let mut params_vec: Vec<String> = Vec::new();
            if let Some(ws) = workspace_id {
                params_vec.push(ws.to_string());
                sql.push_str(" WHERE workspace_id = ?1");
            }
            sql.push_str(" ORDER BY last_active_at DESC LIMIT 32");
            let mut stmt = conn.prepare(&sql)?;
            let out = stmt
                .query_map(
                    rusqlite::params_from_iter(params_vec.iter()),
                    db_session_from_row,
                )?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(out)
        })?;

        let mut merged = Vec::with_capacity(rows.len());
        for mut row in rows {
            if let Some(live) = live_views.remove(&row.id) {
                merged.push(live);
            } else {
                // Any non-closed DB row left over from a prior process is effectively closed.
                if row.status != "closed" {
                    row.status = "closed".into();
                }
                merged.push(row);
            }
        }
        for (_, leftover) in live_views {
            merged.push(leftover);
        }
        Ok(merged)
    }

    pub async fn close_session(
        &self,
        hub: &Hub,
        session_id: BrowserSessionId,
        actor: &Actor,
    ) -> HubResult<()> {
        let live = self.sessions.lock().await.remove(&session_id);
        hub.browser()
            .permissions
            .clear_session(&session_id.to_string());

        let now = hub.clock().now_ms();
        if let Some(live) = live {
            if live.screencast_active.swap(false, Ordering::SeqCst) {
                stop_screencast(&live.cdp, &live.cdp_session_id).await;
            }
            live.cdp
                .close_target(&live.target_id, &live.browser_context_id)
                .await;
            live.cdp.shutdown().await;
            live.sandbox.cleanup_on_close();

            let (c_delta, n_delta) = live.diagnostics.lock().await.take_error_deltas();
            let step = live.step_counter.fetch_add(1, Ordering::SeqCst);
            let _ = record_fact(
                hub,
                RecordFactInput {
                    session_id,
                    task_id: live.task_id,
                    attempt_id: live.attempt_id.clone(),
                    step_index: step,
                    event_kind: "session_closed",
                    origin: live.last_origin.lock().await.clone(),
                    url: live.current_url.lock().await.clone(),
                    status_code: None,
                    block_reason: None,
                    vault_artifact_id: None,
                    vault_sha256: None,
                    console_error_delta: c_delta,
                    failed_request_delta: n_delta,
                    details: json!({ "closedBy": actor.kind.as_str() }),
                },
            );

            hub.db().write(|tx| {
                tx.execute(
                    "UPDATE browser_sessions SET status = 'closed', closed_at = ?2, last_active_at = ?2
                     WHERE id = ?1",
                    params![session_id.to_string(), now],
                )?;
                audit::append(
                    tx,
                    AuditEntry::new(now, actor.kind.audit_type(), "browser.session_closed", "browser_session")
                        .entity_id(session_id.to_string())
                        .workspace(live.workspace_id),
                )?;
                Ok(())
            })?;

            hub.events().publish(
                HubEvent::new(
                    now,
                    "browser.session_closed",
                    EntityRef::new("browser_session", session_id.to_string()),
                    json!({ "sessionId": session_id.to_string() }),
                )
                .workspace(live.workspace_id.to_string()),
            );
            return Ok(());
        }

        // Still mark DB row closed if it was already detached.
        let updated = hub.db().write(|tx| {
            Ok(tx.execute(
                "UPDATE browser_sessions SET status = 'closed', closed_at = coalesce(closed_at, ?2), last_active_at = ?2
                 WHERE id = ?1",
                params![session_id.to_string(), now],
            )?)
        })?;
        if updated == 0 {
            return Err(HubError::BrowserSessionNotFound {
                id: session_id.to_string(),
            });
        }
        Ok(())
    }

    async fn enforce_navigation_policy(
        &self,
        hub: &Hub,
        live: &Arc<LiveSession>,
        raw_url: &str,
        is_human: bool,
    ) -> HubResult<()> {
        let eval_ctx = PolicyEvalContext {
            workspace_id: Some(live.workspace_id),
            project_id: live.project_id,
            session_id: Some(live.id),
            task_id: live.task_id,
            action_kind: ActionKind::ExecuteUrl,
            hub_mcp_port: None,
        };
        match evaluate_url(hub, raw_url, &eval_ctx) {
            PolicyVerdict::Allow => Ok(()),
            PolicyVerdict::HardBlock(block) => {
                // Humans in direct Take Over may interact with auth/payment pages, but NEVER Hub MCP or metadata.
                if is_human
                    && matches!(
                        block,
                        super::policy::HardBlockKind::AuthRequired { .. }
                            | super::policy::HardBlockKind::PaymentRequired { .. }
                    )
                {
                    return Ok(());
                }
                let origin = url::Url::parse(raw_url).ok().map(|u| canonical_origin(&u));
                let step = live.step_counter.fetch_add(1, Ordering::SeqCst);
                let _ = record_fact(
                    hub,
                    RecordFactInput {
                        session_id: live.id,
                        task_id: live.task_id,
                        attempt_id: live.attempt_id.clone(),
                        step_index: step,
                        event_kind: "blocked",
                        origin: origin.clone(),
                        url: Some(raw_url.to_string()),
                        status_code: None,
                        block_reason: Some(block.reason_code().into()),
                        vault_artifact_id: None,
                        vault_sha256: None,
                        console_error_delta: 0,
                        failed_request_delta: 0,
                        details: json!({ "kind": block.reason_code() }),
                    },
                );
                if matches!(
                    block,
                    super::policy::HardBlockKind::AuthRequired { .. }
                        | super::policy::HardBlockKind::PaymentRequired { .. }
                ) {
                    self.update_status(hub, live, "waiting_human", Some(raw_url))
                        .await;
                    publish_human_required(
                        hub,
                        live,
                        block.reason_code(),
                        origin.as_deref().unwrap_or(""),
                        raw_url,
                    );
                }
                Err(block.into_hub_error(raw_url))
            }
            PolicyVerdict::Deny { origin, reason } => {
                let step = live.step_counter.fetch_add(1, Ordering::SeqCst);
                let _ = record_fact(
                    hub,
                    RecordFactInput {
                        session_id: live.id,
                        task_id: live.task_id,
                        attempt_id: live.attempt_id.clone(),
                        step_index: step,
                        event_kind: "blocked",
                        origin: Some(origin.clone()),
                        url: Some(raw_url.to_string()),
                        status_code: None,
                        block_reason: Some("denied".into()),
                        vault_artifact_id: None,
                        vault_sha256: None,
                        console_error_delta: 0,
                        failed_request_delta: 0,
                        details: json!({ "reason": reason }),
                    },
                );
                Err(HubError::BrowserOriginDenied { origin, reason })
            }
            PolicyVerdict::Ask {
                origin,
                origin_key,
                reason,
            } => {
                if is_human {
                    return Ok(());
                }
                self.update_status(hub, live, "waiting_permission", Some(raw_url))
                    .await;
                let timeout = permission_timeout(hub);
                let result = await_human_permission(
                    hub,
                    live.id,
                    live.workspace_id,
                    live.project_id,
                    live.task_id,
                    live.agent_id.clone(),
                    ActionKind::ExecuteUrl,
                    origin.clone(),
                    origin_key,
                    raw_url.to_string(),
                    reason,
                    timeout,
                )
                .await;
                if let Err(err) = result {
                    let step = live.step_counter.fetch_add(1, Ordering::SeqCst);
                    let _ = record_fact(
                        hub,
                        RecordFactInput {
                            session_id: live.id,
                            task_id: live.task_id,
                            attempt_id: live.attempt_id.clone(),
                            step_index: step,
                            event_kind: "permission_declined",
                            origin: Some(origin),
                            url: Some(raw_url.to_string()),
                            status_code: None,
                            block_reason: Some("permission_declined".into()),
                            vault_artifact_id: None,
                            vault_sha256: None,
                            console_error_delta: 0,
                            failed_request_delta: 0,
                            details: json!({ "error": err.to_string() }),
                        },
                    );
                    self.update_status(hub, live, "idle", None).await;
                    return Err(err);
                }
                Ok(())
            }
        }
    }

    async fn update_status(
        &self,
        hub: &Hub,
        live: &Arc<LiveSession>,
        status: &str,
        url: Option<&str>,
    ) {
        *live.status.lock().await = status.to_string();
        if let Some(u) = url {
            *live.current_url.lock().await = Some(u.to_string());
        }
        let now = hub.clock().now_ms();
        let current_url = live.current_url.lock().await.clone();
        let _ = hub.db().write(|tx| {
            tx.execute(
                "UPDATE browser_sessions SET status = ?2, current_url = ?3, last_active_at = ?4
                 WHERE id = ?1",
                params![live.id.to_string(), status, current_url, now],
            )?;
            Ok(())
        });
        hub.events().publish(
            HubEvent::new(
                now,
                "browser.session_updated",
                EntityRef::new("browser_session", live.id.to_string()),
                json!({
                    "sessionId": live.id.to_string(),
                    "status": status,
                    "currentUrl": current_url.as_deref().map(redact_url_query),
                }),
            )
            .workspace(live.workspace_id.to_string()),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_cdp_event_pump(
    cdp: Arc<CdpConnection>,
    cdp_session_id: String,
    session_id_str: String,
    diagnostics: Arc<AsyncMutex<DiagnosticsBuffer>>,
    frame_tx: broadcast::Sender<ScreencastFrame>,
    frame_seq: Arc<AtomicU64>,
    cursor: Arc<AsyncMutex<Option<(f64, f64)>>>,
    viewport_width: u32,
    viewport_height: u32,
) -> tokio::task::JoinHandle<()> {
    let mut rx = cdp.subscribe_events();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if ev.session_id.as_deref() != Some(cdp_session_id.as_str()) {
                        continue;
                    }
                    let ts = crate::clock::SystemClock::unix_ms();
                    if ev.method == "Page.screencastFrame" {
                        if let Some(ack_id) = ev.params.get("sessionId").and_then(Value::as_i64) {
                            // Always ack immediately to maintain CDP backpressure health.
                            ack_screencast_frame(&cdp, &cdp_session_id, ack_id).await;
                        }
                        if let Some(data) = ev.params.get("data").and_then(Value::as_str) {
                            let meta = ev.params.get("metadata");
                            let width = meta
                                .and_then(|m| m.get("deviceWidth"))
                                .and_then(Value::as_u64)
                                .map(|v| v as u32)
                                .unwrap_or(viewport_width);
                            let height = meta
                                .and_then(|m| m.get("deviceHeight"))
                                .and_then(Value::as_u64)
                                .map(|v| v as u32)
                                .unwrap_or(viewport_height);
                            let cur = *cursor.lock().await;
                            let seq = frame_seq.fetch_add(1, Ordering::Relaxed) + 1;
                            let _ = frame_tx.send(ScreencastFrame {
                                session_id: session_id_str.clone(),
                                data_base64: data.to_string(),
                                mime: "image/jpeg".into(),
                                width,
                                height,
                                seq,
                                ts,
                                cursor_x: cur.map(|(x, _)| x),
                                cursor_y: cur.map(|(_, y)| y),
                            });
                        }
                    } else {
                        diagnostics
                            .lock()
                            .await
                            .ingest_cdp_event(&ev.method, &ev.params, ts);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    })
}

async fn capture_and_store_keyframe(hub: &Hub, live: &Arc<LiveSession>, url: &str, label: &str) {
    let current_len = live.keyframes.lock().await.len();
    if current_len >= MAX_KEYFRAMES_PER_SESSION {
        return;
    }
    if let Some((bytes, b64)) = capture_jpeg_keyframe(&live.cdp, &live.cdp_session_id).await {
        let ts = hub.clock().now_ms();
        let _ = live.sandbox.store_keyframe(current_len, ts, &bytes);
        live.keyframes.lock().await.push(KeyframeMeta {
            index: current_len,
            ts,
            url: redact_url_query(url),
            label: label.to_string(),
            data_base64: b64,
        });
    }
}

async fn wait_for_document_ready(cdp: &CdpConnection, cdp_session_id: &str, timeout: Duration) {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if let Ok(res) = cdp
            .send(
                Some(cdp_session_id),
                "Runtime.evaluate",
                json!({ "expression": "document.readyState", "returnByValue": true }),
            )
            .await
            && matches!(
                res.get("result")
                    .and_then(|r| r.get("value"))
                    .and_then(Value::as_str),
                Some("complete" | "interactive")
            )
        {
            tokio::time::sleep(Duration::from_millis(150)).await;
            return;
        }
        if tokio::time::Instant::now() >= deadline {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn read_title_and_challenge(
    cdp: &CdpConnection,
    cdp_session_id: &str,
) -> (String, String, Vec<String>) {
    let expr = r#"(() => {
        const markers = [];
        if (document.querySelector('#cf-challenge-running, .cf-turnstile')) markers.push('cf-turnstile');
        if (document.querySelector('iframe[src*="recaptcha"], .g-recaptcha')) markers.push('recaptcha');
        if (document.querySelector('iframe[src*="hcaptcha"], .h-captcha')) markers.push('hcaptcha');
        if (document.querySelector('#px-captcha')) markers.push('px-captcha');
        if (document.querySelector('altcha-widget')) markers.push('altcha');
        if (document.querySelector('[data-sitekey]')) markers.push('data-sitekey');
        return {
            title: (document.title || '').trim(),
            body: (document.body ? document.body.innerText : '').slice(0, 2500),
            markers
        };
    })()"#;
    if let Ok(res) = cdp
        .send(
            Some(cdp_session_id),
            "Runtime.evaluate",
            json!({ "expression": expr, "returnByValue": true }),
        )
        .await
        && let Some(val) = res.get("result").and_then(|r| r.get("value"))
    {
        let title = val
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let body = val
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let markers = val
            .get("markers")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        return (title, body, markers);
    }
    (String::new(), String::new(), Vec::new())
}

fn publish_human_required(hub: &Hub, live: &Arc<LiveSession>, kind: &str, origin: &str, url: &str) {
    hub.events().publish(
        HubEvent::new(
            hub.clock().now_ms(),
            "browser.human_required",
            EntityRef::new("browser_session", live.id.to_string()),
            json!({
                "sessionId": live.id.to_string(),
                "kind": kind,
                "origin": origin,
                "url": redact_url_query(url),
            }),
        )
        .workspace(live.workspace_id.to_string()),
    );
}

async fn live_to_view(live: &LiveSession, last_active_at: i64) -> BrowserSessionView {
    let status = live.status.lock().await.clone();
    let current_url = live
        .current_url
        .lock()
        .await
        .as_deref()
        .map(redact_url_query);
    let (ce, fe) = {
        let diag = live.diagnostics.lock().await;
        (diag.total_console_errors, diag.total_failed_requests)
    };
    let kf_count = live.keyframes.lock().await.len();
    BrowserSessionView {
        id: live.id.to_string(),
        workspace_id: live.workspace_id.to_string(),
        project_id: live.project_id.map(|p| p.to_string()),
        task_id: live.task_id.map(|t| t.to_string()),
        attempt_id: live.attempt_id.clone(),
        agent_id: live.agent_id.clone(),
        engine: live.engine.clone(),
        status,
        current_url,
        viewport_width: live.viewport_width,
        viewport_height: live.viewport_height,
        created_at: live.created_at,
        last_active_at,
        closed_at: None,
        sandbox_upload_dir_hint: live.sandbox.uploads_dir.to_string_lossy().into_owned(),
        console_error_count: ce,
        failed_request_count: fe,
        takeover_active: live.takeover_active.load(Ordering::SeqCst),
        keyframe_count: kf_count,
    }
}

fn db_session_from_row(row: &Row<'_>) -> rusqlite::Result<BrowserSessionView> {
    Ok(BrowserSessionView {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        project_id: row.get(2)?,
        task_id: row.get(3)?,
        attempt_id: row.get(4)?,
        agent_id: row.get(5)?,
        engine: row.get(6)?,
        status: row.get(7)?,
        current_url: row.get(8)?,
        viewport_width: row.get::<_, i64>(9)?.max(1) as u32,
        viewport_height: row.get::<_, i64>(10)?.max(1) as u32,
        created_at: row.get(11)?,
        last_active_at: row.get(12)?,
        closed_at: row.get(13)?,
        sandbox_upload_dir_hint: String::new(),
        console_error_count: 0,
        failed_request_count: 0,
        takeover_active: false,
        keyframe_count: 0,
    })
}

fn max_concurrent_sessions(hub: &Hub) -> usize {
    hub.db()
        .read(|conn| {
            crate::settings::get_in_conn(
                conn,
                crate::settings::Scope::Computer,
                None,
                "browser.max_sessions",
            )
        })
        .ok()
        .flatten()
        .and_then(|v| v.as_u64())
        .map(|n| (n as usize).clamp(1, 12))
        .unwrap_or(DEFAULT_MAX_CONCURRENT_SESSIONS)
}

fn permission_timeout(hub: &Hub) -> Duration {
    let secs = hub
        .db()
        .read(|conn| {
            crate::settings::get_in_conn(
                conn,
                crate::settings::Scope::Computer,
                None,
                "browser.permission_timeout_secs",
            )
        })
        .ok()
        .flatten()
        .and_then(|v| v.as_u64())
        .map(|s| s.clamp(1, 600))
        .unwrap_or(DEFAULT_PERMISSION_TIMEOUT_SECS);
    Duration::from_secs(secs)
}

/// Resolve the active workspace_id for an optional project_id or the most recently opened workspace.
pub fn resolve_default_workspace(
    hub: &Hub,
    project_id: Option<ProjectId>,
) -> HubResult<WorkspaceId> {
    if let Some(pid) = project_id {
        let project = crate::project::get(hub, pid)?;
        return Ok(project.workspace_id);
    }
    hub.db()
        .read(|conn| {
            let id: Option<String> = conn
                .query_row(
                    "SELECT id FROM workspaces WHERE status = 'active' ORDER BY coalesce(last_opened_at, updated_at) DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(id)
        })?
        .ok_or_else(|| HubError::InvalidInput {
            field: Some("workspace_id".into()),
            message: "no active workspace found for browser session".into(),
        })?
        .parse()
        .map_err(|err| HubError::internal(format!("invalid workspace id: {err}")))
}
