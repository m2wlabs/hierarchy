//! Engine 2 — Managed Chrome DevTools Protocol (CDP) driver (B4).
//!
//! * Auto-discovers installed Chrome / Edge / Brave / Chromium binaries across
//!   Windows, macOS, and Linux (never silently downloads binaries).
//! * Launches isolated ephemeral `--user-data-dir` + `--remote-debugging-port=0`
//!   with `kill_on_drop(true)` for guaranteed process teardown.
//! * Optional attached-Chrome mode (`http://127.0.0.1:<port>`).
//! * Pure-Rust JSON-RPC 2.0 WebSocket client (`tokio-tungstenite`) with flattened
//!   `sessionId` routing and isolated `Target.createBrowserContext` per session.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, broadcast, mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

use crate::error::{HubError, HubResult};

const CDP_LAUNCH_TIMEOUT: Duration = Duration::from_secs(15);
const CDP_CMD_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DetectedBrowserRuntime {
    pub id: String,
    pub name: String,
    pub path: String,
    pub version: Option<String>,
    pub cdp_supported: bool,
}

#[derive(Debug, Clone)]
pub struct CdpEvent {
    pub session_id: Option<String>,
    pub method: String,
    pub params: Value,
}

struct PendingCall {
    tx: oneshot::Sender<Result<Value, String>>,
}

/// Multiplexed CDP WebSocket connection to a managed or attached Chromium browser.
pub struct CdpConnection {
    next_id: AtomicU64,
    outbound: mpsc::UnboundedSender<String>,
    pending: Arc<Mutex<HashMap<u64, PendingCall>>>,
    events: broadcast::Sender<CdpEvent>,
    ws_url: String,
    child: Mutex<Option<Child>>,
    reader_task: tokio::task::JoinHandle<()>,
    writer_task: tokio::task::JoinHandle<()>,
}

impl Drop for CdpConnection {
    fn drop(&mut self) {
        self.reader_task.abort();
        self.writer_task.abort();
        if let Ok(mut guard) = self.child.try_lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.start_kill();
        }
    }
}

impl CdpConnection {
    pub fn ws_url(&self) -> &str {
        &self.ws_url
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<CdpEvent> {
        self.events.subscribe()
    }

    /// Launch an isolated headless Chromium/Edge instance bound to `profile_dir`.
    pub async fn launch_isolated(
        binary_path: &Path,
        profile_dir: &Path,
        viewport_width: u32,
        viewport_height: u32,
        headless: bool,
    ) -> HubResult<Arc<Self>> {
        std::fs::create_dir_all(profile_dir).map_err(|err| HubError::BrowserCdpUnavailable {
            message: format!("cannot create profile dir {}: {err}", profile_dir.display()),
        })?;

        let mut cmd = Command::new(binary_path);
        if headless {
            cmd.arg("--headless=new");
        }
        cmd.arg("--remote-debugging-port=0")
            .arg("--remote-debugging-address=127.0.0.1")
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .arg(format!("--window-size={viewport_width},{viewport_height}"))
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--disable-extensions")
            .arg("--disable-background-networking")
            .arg("--disable-sync")
            .arg("--disable-translate")
            .arg("--disable-default-apps")
            .arg("--disable-popup-blocking")
            .arg("--mute-audio")
            .arg("--metrics-recording-only")
            .arg("--password-store=basic")
            .arg("--use-mock-keychain")
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            if headless {
                cmd.creation_flags(CREATE_NO_WINDOW);
            }
        }

        let mut child = cmd.spawn().map_err(|err| HubError::BrowserCdpUnavailable {
            message: format!("failed to launch {}: {err}", binary_path.display()),
        })?;

        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| HubError::BrowserCdpUnavailable {
                message: "Chromium process did not expose stderr for DevTools port discovery"
                    .into(),
            })?;

        let ws_url =
            match tokio::time::timeout(CDP_LAUNCH_TIMEOUT, read_devtools_ws_url(stderr)).await {
                Ok(Ok(url)) => url,
                Ok(Err(msg)) => {
                    let _ = child.kill().await;
                    return Err(HubError::BrowserCdpUnavailable { message: msg });
                }
                Err(_) => {
                    let _ = child.kill().await;
                    return Err(HubError::BrowserCdpUnavailable {
                        message: format!(
                            "timed out after {}s waiting for DevTools WebSocket URL from {}",
                            CDP_LAUNCH_TIMEOUT.as_secs(),
                            binary_path.display()
                        ),
                    });
                }
            };

        Self::connect_ws(ws_url, Some(child)).await
    }

    /// Attach to an already-running local Chromium instance listening on `--remote-debugging-port`.
    pub async fn attach_local(debug_port: u16) -> HubResult<Arc<Self>> {
        let endpoint = format!("http://127.0.0.1:{debug_port}/json/version");
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|err| HubError::BrowserCdpUnavailable {
                message: err.to_string(),
            })?;
        let resp: Value = client
            .get(&endpoint)
            .send()
            .await
            .map_err(|err| HubError::BrowserCdpUnavailable {
                message: format!("could not connect to Chrome DevTools at {endpoint}: {err}"),
            })?
            .json()
            .await
            .map_err(|err| HubError::BrowserCdpUnavailable {
                message: format!("invalid DevTools /json/version response: {err}"),
            })?;
        let ws_url = resp
            .get("webSocketDebuggerUrl")
            .and_then(Value::as_str)
            .ok_or_else(|| HubError::BrowserCdpUnavailable {
                message: "DevTools endpoint did not advertise webSocketDebuggerUrl".into(),
            })?
            .to_string();
        Self::connect_ws(ws_url, None).await
    }

    async fn connect_ws(ws_url: String, child: Option<Child>) -> HubResult<Arc<Self>> {
        let (ws_stream, _) = tokio_tungstenite::connect_async(&ws_url)
            .await
            .map_err(|err| HubError::BrowserCdpUnavailable {
                message: format!("CDP WebSocket handshake failed ({ws_url}): {err}"),
            })?;

        let (mut ws_sink, mut ws_source) = ws_stream.split();
        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<String>();
        let pending: Arc<Mutex<HashMap<u64, PendingCall>>> = Arc::new(Mutex::new(HashMap::new()));
        let (events_tx, _) = broadcast::channel::<CdpEvent>(512);

        let writer_task = tokio::spawn(async move {
            while let Some(payload) = outbound_rx.recv().await {
                if ws_sink.send(Message::Text(payload.into())).await.is_err() {
                    break;
                }
            }
        });

        let pending_reader = pending.clone();
        let events_reader = events_tx.clone();
        let reader_task = tokio::spawn(async move {
            while let Some(frame) = ws_source.next().await {
                let Ok(msg) = frame else {
                    break;
                };
                let text = match msg {
                    Message::Text(s) => s.to_string(),
                    Message::Binary(b) => match String::from_utf8(b.to_vec()) {
                        Ok(s) => s,
                        Err(_) => continue,
                    },
                    Message::Close(_) => break,
                    _ => continue,
                };
                let Ok(val) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                if let Some(id) = val.get("id").and_then(Value::as_u64) {
                    let call = pending_reader.lock().await.remove(&id);
                    if let Some(call) = call {
                        if let Some(err) = val.get("error") {
                            let msg = err
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("CDP command error")
                                .to_string();
                            let _ = call.tx.send(Err(msg));
                        } else {
                            let result = val.get("result").cloned().unwrap_or(Value::Null);
                            let _ = call.tx.send(Ok(result));
                        }
                    }
                } else if let Some(method) = val.get("method").and_then(Value::as_str) {
                    let event = CdpEvent {
                        session_id: val
                            .get("sessionId")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        method: method.to_string(),
                        params: val.get("params").cloned().unwrap_or(Value::Null),
                    };
                    let _ = events_reader.send(event);
                }
            }
            // Fail any remaining waiters on disconnect.
            let mut guard = pending_reader.lock().await;
            for (_, call) in guard.drain() {
                let _ = call.tx.send(Err("CDP WebSocket disconnected".into()));
            }
        });

        Ok(Arc::new(Self {
            next_id: AtomicU64::new(1),
            outbound: outbound_tx,
            pending,
            events: events_tx,
            ws_url,
            child: Mutex::new(child),
            reader_task,
            writer_task,
        }))
    }

    /// Send a CDP command (browser-level if `session_id` is `None`, or page-scoped).
    pub async fn send(
        &self,
        session_id: Option<&str>,
        method: &str,
        params: Value,
    ) -> HubResult<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, PendingCall { tx });

        let mut payload = json!({
            "id": id,
            "method": method,
            "params": params,
        });
        if let Some(sid) = session_id {
            payload["sessionId"] = Value::String(sid.to_string());
        }
        let encoded = serde_json::to_string(&payload)
            .map_err(|err| HubError::internal(format!("CDP encode failed: {err}")))?;
        if self.outbound.send(encoded).is_err() {
            self.pending.lock().await.remove(&id);
            return Err(HubError::BrowserCdpUnavailable {
                message: "CDP connection closed".into(),
            });
        }

        match tokio::time::timeout(CDP_CMD_TIMEOUT, rx).await {
            Ok(Ok(Ok(value))) => Ok(value),
            Ok(Ok(Err(msg))) => Err(HubError::BrowserActionFailed {
                message: format!("CDP {method} failed: {msg}"),
            }),
            Ok(Err(_)) => Err(HubError::BrowserCdpUnavailable {
                message: format!("CDP channel dropped during {method}"),
            }),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                Err(HubError::BrowserActionFailed {
                    message: format!(
                        "CDP {method} timed out after {}s",
                        CDP_CMD_TIMEOUT.as_secs()
                    ),
                })
            }
        }
    }

    /// Create an isolated BrowserContext + Target page and attach with `flatten: true`
    /// so cookies/storage never leak across parallel sessions.
    pub async fn create_isolated_target(
        &self,
        viewport_width: u32,
        viewport_height: u32,
    ) -> HubResult<(
        String, /* browser_context_id */
        String, /* target_id */
        String, /* cdp_session_id */
    )> {
        let ctx_res = self
            .send(
                None,
                "Target.createBrowserContext",
                json!({ "disposeOnDetach": true }),
            )
            .await?;
        let browser_context_id = ctx_res
            .get("browserContextId")
            .and_then(Value::as_str)
            .ok_or_else(|| HubError::BrowserActionFailed {
                message: "Target.createBrowserContext did not return browserContextId".into(),
            })?
            .to_string();

        let target_res = self
            .send(
                None,
                "Target.createTarget",
                json!({
                    "url": "about:blank",
                    "width": viewport_width,
                    "height": viewport_height,
                    "browserContextId": browser_context_id,
                }),
            )
            .await?;
        let target_id = target_res
            .get("targetId")
            .and_then(Value::as_str)
            .ok_or_else(|| HubError::BrowserActionFailed {
                message: "Target.createTarget did not return targetId".into(),
            })?
            .to_string();

        let attach_res = self
            .send(
                None,
                "Target.attachToTarget",
                json!({ "targetId": target_id, "flatten": true }),
            )
            .await?;
        let cdp_session_id = attach_res
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or_else(|| HubError::BrowserActionFailed {
                message: "Target.attachToTarget did not return sessionId".into(),
            })?
            .to_string();

        // Enable core CDP domains for this isolated page target.
        for domain in [
            "Page.enable",
            "DOM.enable",
            "Accessibility.enable",
            "Runtime.enable",
            "Network.enable",
            "Log.enable",
        ] {
            let _ = self.send(Some(&cdp_session_id), domain, json!({})).await;
        }
        let _ = self
            .send(
                Some(&cdp_session_id),
                "Page.setInterceptFileChooserDialog",
                json!({ "enabled": true }),
            )
            .await;
        let _ = self
            .send(
                Some(&cdp_session_id),
                "Emulation.setDeviceMetricsOverride",
                json!({
                    "width": viewport_width,
                    "height": viewport_height,
                    "deviceScaleFactor": 1,
                    "mobile": viewport_width <= 480,
                }),
            )
            .await;

        Ok((browser_context_id, target_id, cdp_session_id))
    }

    pub async fn close_target(&self, target_id: &str, browser_context_id: &str) {
        let _ = self
            .send(None, "Target.closeTarget", json!({ "targetId": target_id }))
            .await;
        let _ = self
            .send(
                None,
                "Target.disposeBrowserContext",
                json!({ "browserContextId": browser_context_id }),
            )
            .await;
    }

    pub async fn shutdown(&self) {
        let _ = self.send(None, "Browser.close", json!({})).await;
        if let Some(mut child) = self.child.lock().await.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        self.reader_task.abort();
        self.writer_task.abort();
    }
}

async fn read_devtools_ws_url(stderr: tokio::process::ChildStderr) -> Result<String, String> {
    let mut lines = BufReader::new(stderr).lines();
    let mut recent = Vec::new();
    while let Ok(Some(line)) = lines.next_line().await {
        if let Some(idx) = line.find("DevTools listening on ") {
            let ws = line[idx + "DevTools listening on ".len()..].trim();
            if ws.starts_with("ws://") || ws.starts_with("wss://") {
                return Ok(ws.to_string());
            }
        }
        if recent.len() < 8 {
            recent.push(line);
        }
    }
    Err(format!(
        "Chromium exited before advertising DevTools WebSocket URL: {}",
        recent.join(" | ")
    ))
}

// ── Cross-platform browser binary auto-discovery ─────────────────────────────

/// Discover locally installed Chromium-family browsers (never downloads binaries).
pub fn detect_local_browsers() -> Vec<DetectedBrowserRuntime> {
    let candidates = platform_browser_candidates();
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for (id, name, path) in candidates {
        if path.is_file() {
            let canonical = path.to_string_lossy().into_owned();
            if seen.insert(canonical.to_ascii_lowercase()) {
                let version = probe_browser_version(&path);
                found.push(DetectedBrowserRuntime {
                    id: id.to_string(),
                    name: name.to_string(),
                    path: canonical,
                    version,
                    cdp_supported: true,
                });
            }
        }
    }
    found
}

pub fn pick_preferred_browser_binary() -> HubResult<PathBuf> {
    if let Ok(explicit) = std::env::var("HIERARCHY_BROWSER_BIN") {
        let p = PathBuf::from(explicit.trim());
        if p.is_file() {
            return Ok(p);
        }
    }
    let detected = detect_local_browsers();
    detected
        .first()
        .map(|b| PathBuf::from(&b.path))
        .ok_or_else(|| HubError::BrowserCdpUnavailable {
            message: "No local Chrome, Edge, Brave, or Chromium binary was detected. Install Chrome or Edge, or set HIERARCHY_BROWSER_BIN.".into(),
        })
}

fn platform_browser_candidates() -> Vec<(&'static str, &'static str, PathBuf)> {
    let mut out = Vec::new();

    #[cfg(target_os = "windows")]
    {
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
        let pf86 =
            std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();

        out.push((
            "chrome",
            "Google Chrome",
            PathBuf::from(&pf).join(r"Google\Chrome\Application\chrome.exe"),
        ));
        out.push((
            "chrome",
            "Google Chrome",
            PathBuf::from(&pf86).join(r"Google\Chrome\Application\chrome.exe"),
        ));
        if !local.is_empty() {
            out.push((
                "chrome",
                "Google Chrome (User)",
                PathBuf::from(&local).join(r"Google\Chrome\Application\chrome.exe"),
            ));
        }
        out.push((
            "edge",
            "Microsoft Edge",
            PathBuf::from(&pf86).join(r"Microsoft\Edge\Application\msedge.exe"),
        ));
        out.push((
            "edge",
            "Microsoft Edge",
            PathBuf::from(&pf).join(r"Microsoft\Edge\Application\msedge.exe"),
        ));
        out.push((
            "brave",
            "Brave Browser",
            PathBuf::from(&pf).join(r"BraveSoftware\Brave-Browser\Application\brave.exe"),
        ));
        if !local.is_empty() {
            out.push((
                "chromium",
                "Chromium",
                PathBuf::from(&local).join(r"Chromium\Application\chrome.exe"),
            ));
        }
    }

    #[cfg(target_os = "macos")]
    {
        out.push((
            "chrome",
            "Google Chrome",
            PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
        ));
        out.push((
            "edge",
            "Microsoft Edge",
            PathBuf::from("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
        ));
        out.push((
            "brave",
            "Brave Browser",
            PathBuf::from("/Applications/Brave Browser.app/Contents/MacOS/Brave Browser"),
        ));
        out.push((
            "chromium",
            "Chromium",
            PathBuf::from("/Applications/Chromium.app/Contents/MacOS/Chromium"),
        ));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for (id, name, bin) in [
            ("chrome", "Google Chrome", "/usr/bin/google-chrome"),
            ("chrome", "Google Chrome", "/usr/bin/google-chrome-stable"),
            ("chromium", "Chromium", "/usr/bin/chromium"),
            ("chromium", "Chromium", "/usr/bin/chromium-browser"),
            ("edge", "Microsoft Edge", "/usr/bin/microsoft-edge"),
            ("brave", "Brave Browser", "/usr/bin/brave-browser"),
        ] {
            out.push((id, name, PathBuf::from(bin)));
        }
    }

    out
}

fn probe_browser_version(path: &Path) -> Option<String> {
    // On Windows, `chrome.exe --version` may spawn GUI or ignore stdout on some builds;
    // inspect the parent directory for a sibling version directory (e.g. `131.0.6778.86`).
    #[cfg(target_os = "windows")]
    {
        if let Some(parent) = path.parent()
            && let Ok(entries) = std::fs::read_dir(parent)
        {
            let mut versions: Vec<String> = entries
                .flatten()
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|name| {
                    name.split('.').count() >= 3
                        && name.chars().all(|c| c.is_ascii_digit() || c == '.')
                })
                .collect();
            versions.sort();
            if let Some(latest) = versions.pop() {
                return Some(latest);
            }
        }
        None
    }

    #[cfg(not(target_os = "windows"))]
    {
        let out = std::process::Command::new(path)
            .arg("--version")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }
}
