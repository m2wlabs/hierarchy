//! Read-only, capability-isolated hidden child webview (`ai-research`) for Engine 1
//! web search, `dom_smoothie` webpage reading, and link-only stock image search (B2).
//!
//! Ported from Aurer Studio's `ai_browser.rs`:
//! * Scoped exclusively by `src-tauri/capabilities/ai-browser.json` (`"webviews": ["ai-research"]`,
//!   `local: false`, allowing ONLY `plugin:ai-browser|browser_ai_report`).
//! * Uses 32-byte OS CSPRNG single-use nonces + `tokio::sync::oneshot` so strict-CSP sites
//!   work reliably and page JS cannot spoof or replay extraction payloads.
//! * Implements `hierarchy_hub::browser::research::ResearchBridge` so both MCP tools and
//!   UI commands automatically execute research through the isolated native webview.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hierarchy_hub::browser::policy::{ensure_public_resolved_host, validate_public_http_url};
use hierarchy_hub::browser::research::{
    BoxFuture, ImageSearchHit, ImageSearchResponse, ReadPageResponse, ResearchBridge, WebSearchHit,
    WebSearchResponse, build_image_search_url, build_web_search_url, extract_readable_article,
    image_source_chain, normalize_whitespace, query_openverse, query_wikimedia,
    unwrap_search_redirect, web_engine_chain,
};
use serde_json::Value;
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, State, Url, Webview, WebviewUrl, Window,
    webview::{PageLoadEvent, WebviewBuilder},
};
use tokio::sync::{Mutex as AsyncMutex, oneshot};

pub const AI_RESEARCH_LABEL: &str = "ai-research";

const DEFAULT_WIDTH: f64 = 1280.0;
const DEFAULT_HEIGHT: f64 = 900.0;
const PAGE_LOAD_TIMEOUT: Duration = Duration::from_secs(14);
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(9);
const MAX_REPORT_BYTES: usize = 2 * 1024 * 1024;
const NONCE_BYTES: usize = 32;

#[derive(Default)]
struct AiResearchInner {
    generation: u64,
    load_waiter: Option<oneshot::Sender<String>>,
    pending_reports: HashMap<String, oneshot::Sender<String>>,
}

pub struct AiResearchState {
    queue: AsyncMutex<()>,
    http: reqwest::Client,
    inner: Mutex<AiResearchInner>,
}

impl Default for AiResearchState {
    fn default() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .connect_timeout(Duration::from_secs(6))
            .redirect(reqwest::redirect::Policy::limited(4))
            .user_agent("Hierarchy/0.1 (+https://hierarchy.local)")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            queue: AsyncMutex::new(()),
            http,
            inner: Mutex::new(AiResearchInner::default()),
        }
    }
}

impl AiResearchState {
    fn current_generation(&self) -> u64 {
        self.inner.lock().map(|g| g.generation).unwrap_or(0)
    }

    pub(crate) fn register_report_nonce(
        &self,
    ) -> Result<(String, oneshot::Receiver<String>), String> {
        let mut bytes = [0u8; NONCE_BYTES];
        getrandom::fill(&mut bytes).map_err(|err| format!("Failed to generate nonce: {err}"))?;
        let mut nonce = String::with_capacity(NONCE_BYTES * 2);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut nonce, "{b:02x}");
        }
        let (tx, rx) = oneshot::channel();
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| "AI research state lock poisoned.".to_string())?;
        guard.pending_reports.insert(nonce.clone(), tx);
        Ok((nonce, rx))
    }

    pub(crate) fn remove_report_nonce(&self, nonce: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.pending_reports.remove(nonce);
        }
    }

    pub(crate) fn submit_report(&self, nonce: &str, payload: String) -> Result<(), String> {
        if payload.len() > MAX_REPORT_BYTES {
            return Err("AI research report payload exceeds size limit.".into());
        }
        if nonce.len() != NONCE_BYTES * 2 || !nonce.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid AI research report nonce.".into());
        }
        let sender = {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "AI research state lock poisoned.".to_string())?;
            guard.pending_reports.remove(nonce)
        };
        let Some(tx) = sender else {
            return Err("Unknown or expired AI research report nonce.".into());
        };
        let _ = tx.send(payload);
        Ok(())
    }

    fn set_load_waiter(&self, tx: oneshot::Sender<String>) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.load_waiter = Some(tx);
        }
    }

    fn clear_load_waiter(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.load_waiter = None;
        }
    }

    fn notify_page_loaded(&self, url: String) {
        let waiter = self
            .inner
            .lock()
            .ok()
            .and_then(|mut guard| guard.load_waiter.take());
        if let Some(tx) = waiter {
            let _ = tx.send(url);
        }
    }

    pub fn cancel_all(&self, app: &AppHandle) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.generation = guard.generation.wrapping_add(1);
            guard.load_waiter = None;
            guard.pending_reports.clear();
        }
        if let Some(wv) = app.get_webview(AI_RESEARCH_LABEL) {
            let _ = wv.hide();
        }
    }
}

/// Registers the inlined `ai-browser` plugin containing ONLY `browser_ai_report`, scoped by
/// `src-tauri/capabilities/ai-browser.json` exclusively to the `"ai-research"` child webview.
pub fn init_report_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("ai-browser")
        .invoke_handler(tauri::generate_handler![browser_ai_report])
        .build()
}

#[tauri::command]
fn browser_ai_report(
    webview: Webview,
    state: State<'_, Arc<AiResearchState>>,
    nonce: String,
    payload: String,
) -> Result<(), String> {
    if webview.label() != AI_RESEARCH_LABEL {
        return Err("Forbidden caller webview.".into());
    }
    state.submit_report(&nonce, payload)
}

/// Bridge registered on `Hub::browser()` at desktop startup so MCP tools and UI commands
/// both route through the isolated `ai-research` hidden child webview.
pub struct TauriResearchBridge {
    app: AppHandle,
    state: Arc<AiResearchState>,
}

impl TauriResearchBridge {
    pub fn new(app: AppHandle, state: Arc<AiResearchState>) -> Self {
        Self { app, state }
    }
}

impl ResearchBridge for TauriResearchBridge {
    fn web_search<'a>(
        &'a self,
        query: String,
        engine: Option<String>,
        limit: usize,
    ) -> BoxFuture<'a, Result<WebSearchResponse, String>> {
        Box::pin(async move {
            run_webview_web_search(&self.app, &self.state, &query, engine.as_deref(), limit).await
        })
    }

    fn read_page<'a>(
        &'a self,
        url: String,
        max_chars: usize,
    ) -> BoxFuture<'a, Result<ReadPageResponse, String>> {
        Box::pin(
            async move { run_webview_read_page(&self.app, &self.state, &url, max_chars).await },
        )
    }

    fn image_search<'a>(
        &'a self,
        query: String,
        source: Option<String>,
        orientation: Option<String>,
        limit: usize,
    ) -> BoxFuture<'a, Result<ImageSearchResponse, String>> {
        Box::pin(async move {
            run_webview_image_search(
                &self.app,
                &self.state,
                &query,
                source.as_deref(),
                orientation.as_deref(),
                limit,
            )
            .await
        })
    }
}

fn ensure_ai_webview(
    app: &AppHandle,
    window: &Window,
    initial_url: Url,
) -> Result<(Webview, bool), String> {
    if let Some(existing) = app.get_webview(AI_RESEARCH_LABEL) {
        return Ok((existing, false));
    }
    let load_handle = app.clone();
    let builder = WebviewBuilder::new(AI_RESEARCH_LABEL, WebviewUrl::External(initial_url))
        .on_navigation(|target| {
            target.as_str() == "about:blank" || validate_public_http_url(target.as_str()).is_ok()
        })
        .on_page_load(move |_wv, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished) {
                let loaded = payload.url().to_string();
                if loaded != "about:blank" && validate_public_http_url(&loaded).is_ok() {
                    load_handle
                        .state::<Arc<AiResearchState>>()
                        .notify_page_loaded(loaded);
                }
            }
        });
    let webview = window
        .add_child(
            builder,
            LogicalPosition::new(0.0, 0.0),
            LogicalSize::new(DEFAULT_WIDTH, DEFAULT_HEIGHT),
        )
        .map_err(|err| format!("Could not create ai-research webview: {err}"))?;
    let _ = webview.hide();
    Ok((webview, true))
}

async fn navigate_and_wait(
    app: &AppHandle,
    window: &Window,
    state: &AiResearchState,
    target_url: Url,
) -> Result<Webview, String> {
    let (tx, rx) = oneshot::channel();
    state.set_load_waiter(tx);
    let (webview, created) = match ensure_ai_webview(app, window, target_url.clone()) {
        Ok(pair) => pair,
        Err(err) => {
            state.clear_load_waiter();
            return Err(err);
        }
    };
    if !created && let Err(err) = webview.navigate(target_url) {
        state.clear_load_waiter();
        return Err(format!("Failed to navigate ai-research webview: {err}"));
    }
    match tokio::time::timeout(PAGE_LOAD_TIMEOUT, rx).await {
        Ok(Ok(_)) => Ok(webview),
        Ok(Err(_)) => Err("AI research load was cancelled.".into()),
        Err(_) => {
            state.clear_load_waiter();
            Err("Timed out waiting for page to load.".into())
        }
    }
}

async fn eval_extract(
    webview: &Webview,
    state: &AiResearchState,
    body_js: &str,
) -> Result<Value, String> {
    let (nonce, rx) = state.register_report_nonce()?;
    let nonce_json = serde_json::to_string(&nonce).map_err(|err| err.to_string())?;
    let script = format!(
        r#"(async () => {{
  const __nonce = {nonce_json};
  const __send = async (obj) => {{
    const inv = window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke;
    if (typeof inv !== "function") return;
    try {{
      await inv("plugin:ai-browser|browser_ai_report", {{ nonce: __nonce, payload: JSON.stringify(obj) }});
    }} catch (_) {{}}
  }};
  const __isChallenge = () => {{
    const title = (document.title || "").toLowerCase();
    const text = (document.body ? document.body.innerText : "").slice(0, 2500).toLowerCase();
    return Boolean(
      document.querySelector('#cf-challenge-running, .cf-turnstile, iframe[src*="captcha"], #px-captcha, [data-sitekey]') ||
      /just a moment|attention required|verify you are human|are you a robot|unusual traffic|complete the security check|access denied/.test(title + " " + text)
    );
  }};
  const __sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  try {{
    const __data = await (async () => {{ {body_js} }})();
    await __send(__data);
  }} catch (err) {{
    await __send({{ __error: String(err && err.message ? err.message : err) }});
  }}
}})();"#
    );

    if let Err(err) = webview.eval(&script) {
        state.remove_report_nonce(&nonce);
        return Err(format!("Failed to run ai-research extractor: {err}"));
    }

    let raw = match tokio::time::timeout(EXTRACT_TIMEOUT, rx).await {
        Ok(Ok(payload)) => payload,
        Ok(Err(_)) => {
            state.remove_report_nonce(&nonce);
            return Err("AI research extraction was cancelled.".into());
        }
        Err(_) => {
            state.remove_report_nonce(&nonce);
            return Err("Timed out waiting for AI research extraction.".into());
        }
    };
    let parsed: Value =
        serde_json::from_str(&raw).map_err(|err| format!("Invalid extractor JSON: {err}"))?;
    if let Some(msg) = parsed.get("__error").and_then(Value::as_str) {
        return Err(msg.to_string());
    }
    Ok(parsed)
}

fn web_search_extractor_js(engine: &str, limit: usize) -> String {
    let limit_u = limit.clamp(1, 20);
    match engine {
        "duckduckgo" => format!(
            r#"
            for (let i = 0; i < 8; i++) {{
              if (__isChallenge()) return {{ challenge: true, items: [] }};
              const nodes = document.querySelectorAll('.result:not(.result--ad) a.result__a');
              if (nodes.length > 0) {{
                const items = [];
                for (const a of nodes) {{
                  if (items.length >= {limit_u}) break;
                  const box = a.closest('.result');
                  const snip = box ? box.querySelector('.result__snippet') : null;
                  const href = a.getAttribute('href') || '';
                  const title = (a.textContent || '').trim();
                  if (title && href) items.push({{ title, url: href, snippet: (snip ? snip.textContent : '').trim() }});
                }}
                return {{ challenge: false, items }};
              }}
              await __sleep(250);
            }}
            return {{ challenge: __isChallenge(), items: [] }};
            "#
        ),
        "bing" => format!(
            r#"
            for (let i = 0; i < 10; i++) {{
              if (__isChallenge()) return {{ challenge: true, items: [] }};
              const nodes = document.querySelectorAll('#b_results li.b_algo h2 a');
              if (nodes.length > 0) {{
                const items = [];
                for (const a of nodes) {{
                  if (items.length >= {limit_u}) break;
                  const li = a.closest('li.b_algo');
                  if (li && li.classList.contains('b_ad')) continue;
                  const snip = li ? li.querySelector('.b_caption p, p.b_lineclamp2, p.b_lineclamp3') : null;
                  const href = a.getAttribute('href') || '';
                  const title = (a.textContent || '').trim();
                  if (title && href) items.push({{ title, url: href, snippet: (snip ? snip.textContent : '').trim() }});
                }}
                return {{ challenge: false, items }};
              }}
              await __sleep(300);
            }}
            return {{ challenge: __isChallenge(), items: [] }};
            "#
        ),
        _ => format!(
            r#"
            for (let i = 0; i < 10; i++) {{
              if (__isChallenge()) return {{ challenge: true, items: [] }};
              const cards = document.querySelectorAll('#results .snippet[data-type="web"], #results [data-type="web"]');
              if (cards.length > 0) {{
                const items = [];
                for (const card of cards) {{
                  if (items.length >= {limit_u}) break;
                  const a = card.querySelector('a.heading-serpresult, a[href^="http"]');
                  if (!a) continue;
                  const titleEl = card.querySelector('.title, .snippet-title') || a;
                  const snipEl = card.querySelector('.snippet-description, .snippet-content');
                  const href = a.getAttribute('href') || '';
                  const title = (titleEl.textContent || '').trim();
                  if (title && href) items.push({{ title, url: href, snippet: (snipEl ? snipEl.textContent : '').trim() }});
                }}
                if (items.length > 0) return {{ challenge: false, items }};
              }}
              await __sleep(300);
            }}
            return {{ challenge: __isChallenge(), items: [] }};
            "#
        ),
    }
}

fn image_search_extractor_js(source: &str, limit: usize) -> String {
    let limit_u = limit.clamp(1, 20);
    let allowed_host = match source {
        "unsplash" => "images.unsplash.com",
        "pexels" => "images.pexels.com",
        "pixabay" => "cdn.pixabay.com",
        _ => "",
    };
    format!(
        r#"
        const ALLOWED = {allowed_host_json};
        const SOURCE = {source_json};
        const badPattern = /\/(avatar|profile|users?|icon|logo|badge|emoji|sprite)s?\b|profile-|gravatar|plus\.unsplash\.com|media\.istockphoto|shutterstock|gettyimages|__180\.|__150\.|_150\./i;
        for (let i = 0; i < 12; i++) {{
          if (__isChallenge()) return {{ challenge: true, items: [] }};
          const imgs = Array.from(document.querySelectorAll('img'));
          const seen = new Set();
          const items = [];
          for (const img of imgs) {{
            if (items.length >= {limit_u}) break;
            const rawSrc = img.getAttribute('data-lazy-src') || img.currentSrc || img.getAttribute('src') || '';
            if (!rawSrc || !rawSrc.startsWith('https://') || badPattern.test(rawSrc)) continue;
            let host = '';
            try {{ host = new URL(rawSrc).hostname.toLowerCase(); }} catch {{ continue; }}
            if (ALLOWED && host !== ALLOWED) continue;
            const w = img.complete && img.naturalWidth > 0 ? img.naturalWidth : 0;
            const h = img.complete && img.naturalHeight > 0 ? img.naturalHeight : 0;
            if (w > 0 && w < 400) continue;
            const key = rawSrc.split('?')[0];
            if (seen.has(key)) continue;
            seen.add(key);
            items.push({{
              url: rawSrc,
              alt: (img.getAttribute('alt') || '').trim().slice(0, 140),
              width: w > 0 ? w : null,
              height: h > 0 ? h : null,
              source: SOURCE,
              attribution: null,
            }});
          }}
          if (items.length >= Math.min({limit_u}, 4) || (i >= 6 && items.length > 0)) {{
            return {{ challenge: false, items }};
          }}
          await __sleep(300);
        }}
        return {{ challenge: __isChallenge(), items: [] }};
        "#,
        allowed_host_json = serde_json::to_string(allowed_host).unwrap_or_else(|_| "\"\"".into()),
        source_json = serde_json::to_string(source).unwrap_or_else(|_| "\"\"".into()),
    )
}

async fn run_webview_web_search(
    app: &AppHandle,
    state: &AiResearchState,
    query: &str,
    engine: Option<&str>,
    limit: usize,
) -> Result<WebSearchResponse, String> {
    let window = app
        .get_window("main")
        .ok_or_else(|| "Main window unavailable for ai-research.".to_string())?;
    let start_gen = state.current_generation();
    let _guard = state.queue.lock().await;
    if state.current_generation() != start_gen {
        return Err("AI research search was cancelled.".into());
    }

    let chain = web_engine_chain(engine);
    let mut notes = Vec::new();
    let mut chosen = chain.first().copied().unwrap_or("duckduckgo").to_string();
    let mut results = Vec::new();

    for eng in chain {
        if state.current_generation() != start_gen {
            return Err("AI research search was cancelled.".into());
        }
        let search_url = build_web_search_url(eng, query).map_err(|e| e.to_string())?;
        let parsed = Url::parse(&search_url).map_err(|e| e.to_string())?;
        let wv = match navigate_and_wait(app, &window, state, parsed).await {
            Ok(wv) => wv,
            Err(err) => {
                notes.push(format!("{eng}: {err}"));
                continue;
            }
        };
        let js = web_search_extractor_js(eng, limit);
        let data = match eval_extract(&wv, state, &js).await {
            Ok(v) => v,
            Err(err) => {
                notes.push(format!("{eng}: {err}"));
                continue;
            }
        };
        if data
            .get("challenge")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            notes.push(format!("{eng}: challenge encountered (skipped)"));
            continue;
        }
        let mut cleaned = Vec::new();
        let mut seen = HashSet::new();
        if let Some(arr) = data.get("items").and_then(Value::as_array) {
            for item in arr {
                let title = item
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let raw_url = item.get("url").and_then(Value::as_str).unwrap_or("").trim();
                let snippet = item
                    .get("snippet")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if title.is_empty() || raw_url.is_empty() {
                    continue;
                }
                let Some(clean_url) = unwrap_search_redirect(raw_url) else {
                    continue;
                };
                if !seen.insert(clean_url.clone()) {
                    continue;
                }
                cleaned.push(WebSearchHit {
                    title: normalize_whitespace(title),
                    url: clean_url,
                    snippet: normalize_whitespace(snippet),
                });
                if cleaned.len() >= limit {
                    break;
                }
            }
        }
        if !cleaned.is_empty() {
            chosen = eng.to_string();
            results = cleaned;
            break;
        }
        notes.push(format!("{eng}: no results extracted"));
    }

    Ok(WebSearchResponse {
        engine: chosen,
        results,
        fallback_notes: notes,
    })
}

async fn run_webview_read_page(
    app: &AppHandle,
    state: &AiResearchState,
    raw_url: &str,
    max_chars: usize,
) -> Result<ReadPageResponse, String> {
    let parsed_url =
        validate_public_http_url(raw_url).map_err(|b| b.into_hub_error(raw_url).to_string())?;
    ensure_public_resolved_host(&parsed_url)
        .await
        .map_err(|e| e.to_string())?;
    let window = app
        .get_window("main")
        .ok_or_else(|| "Main window unavailable for ai-research.".to_string())?;

    let start_gen = state.current_generation();
    let _guard = state.queue.lock().await;
    if state.current_generation() != start_gen {
        return Err("AI research page read was cancelled.".into());
    }

    let wv = navigate_and_wait(app, &window, state, parsed_url.clone()).await?;
    let js = r#"
      await __sleep(400);
      if (__isChallenge()) return { challenge: true };
      const html = (document.documentElement ? document.documentElement.outerHTML : '').slice(0, 1800000);
      return { challenge: false, url: location.href, title: (document.title || '').trim(), html };
    "#;
    let data = eval_extract(&wv, state, js).await?;
    if data
        .get("challenge")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Err("The target page is gated by a verification challenge.".into());
    }
    let final_url = data
        .get("url")
        .and_then(Value::as_str)
        .and_then(|u| validate_public_http_url(u).ok())
        .map(|u| u.to_string())
        .unwrap_or_else(|| parsed_url.to_string());
    let html = data.get("html").and_then(Value::as_str).unwrap_or("");
    if html.is_empty() {
        return Err("The page returned empty HTML.".into());
    }
    let (parsed_title, excerpt, content, truncated) =
        extract_readable_article(html, &final_url, max_chars).map_err(|e| e.to_string())?;
    let fallback_title = data
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let title = if parsed_title.is_empty() {
        fallback_title.to_string()
    } else {
        parsed_title
    };
    Ok(ReadPageResponse {
        title,
        url: final_url,
        excerpt,
        content,
        truncated,
    })
}

async fn run_webview_image_search(
    app: &AppHandle,
    state: &AiResearchState,
    query: &str,
    source: Option<&str>,
    orientation: Option<&str>,
    limit: usize,
) -> Result<ImageSearchResponse, String> {
    let window = app
        .get_window("main")
        .ok_or_else(|| "Main window unavailable for ai-research.".to_string())?;
    let start_gen = state.current_generation();
    let _guard = state.queue.lock().await;
    if state.current_generation() != start_gen {
        return Err("AI research image search was cancelled.".into());
    }

    let chain = image_source_chain(source);
    let mut notes = Vec::new();
    let mut chosen = chain.first().copied().unwrap_or("openverse").to_string();
    let mut results: Vec<ImageSearchHit> = Vec::new();

    for src in chain {
        if src == "openverse" {
            match query_openverse(&state.http, query, orientation, limit).await {
                Ok(hits) if !hits.is_empty() => {
                    chosen = "openverse".into();
                    results = hits;
                    break;
                }
                Ok(_) => notes.push("openverse: no images".into()),
                Err(err) => notes.push(err),
            }
            continue;
        }
        if src == "wikimedia" {
            match query_wikimedia(&state.http, query, limit).await {
                Ok(hits) if !hits.is_empty() => {
                    chosen = "wikimedia".into();
                    results = hits;
                    break;
                }
                Ok(_) => notes.push("wikimedia: no images".into()),
                Err(err) => notes.push(err),
            }
            continue;
        }
        let Some(search_url) = build_image_search_url(src, query, orientation) else {
            continue;
        };
        let Ok(parsed) = Url::parse(&search_url) else {
            continue;
        };
        let wv = match navigate_and_wait(app, &window, state, parsed).await {
            Ok(wv) => wv,
            Err(err) => {
                notes.push(format!("{src}: {err}"));
                continue;
            }
        };
        let js = image_search_extractor_js(src, limit);
        if let Ok(data) = eval_extract(&wv, state, &js).await
            && !data
                .get("challenge")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            && let Ok(hits) = serde_json::from_value::<Vec<ImageSearchHit>>(
                data.get("items").cloned().unwrap_or(Value::Null),
            )
            && !hits.is_empty()
        {
            chosen = src.to_string();
            results = hits;
            break;
        }
        notes.push(format!("{src}: no images extracted"));
    }

    Ok(ImageSearchResponse {
        source: chosen,
        results,
        fallback_notes: notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_nonce_rejects_replay_and_invalid_hex() {
        let state = AiResearchState::default();
        assert!(state.submit_report("short", "{}".into()).is_err());
        let (nonce, mut rx) = state.register_report_nonce().unwrap();
        assert_eq!(nonce.len(), NONCE_BYTES * 2);
        state
            .submit_report(&nonce, r#"{"ok":true}"#.into())
            .unwrap();
        assert_eq!(rx.try_recv().unwrap(), r#"{"ok":true}"#);
        // Replay with same nonce must be rejected!
        assert!(state.submit_report(&nonce, "{}".into()).is_err());
    }
}
