//! Engine 1 — Research Layer (B2).
//!
//! Ported from Aurer Studio's read-only web research engine and adapted for
//! Hierarchy Hub:
//! * Zero-key multi-engine search (`DuckDuckGo -> Bing -> Brave`) with redirect
//!   unwrapping (`/l/?uddg=`, Bing base64url `/ck/a`) and challenge detection.
//! * Rust Readability (`dom_smoothie`) article extraction with strict char budget
//!   (default 8,000, clamped 200..=24,000).
//! * Link-only stock image search (`Unsplash -> Pexels -> Pixabay -> Openverse -> Wikimedia`).
//! * 7-minute TTL in-memory cache (64 entries) + public-IP/DNS SSRF guard.
//! * Pluggable [`ResearchBridge`] trait so the Tauri desktop shell injects its
//!   isolated `ai-research` hidden child webview while headless / MCP / unit-test
//!   runs cleanly fall back to direct HTTP + HTML parsing!

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use dom_smoothie::{Config as ReadabilityConfig, Readability};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use crate::Hub;
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};

use super::policy::{
    ActionKind, PolicyEvalContext, PolicyVerdict, detect_captcha_signature,
    ensure_public_resolved_host, evaluate_url, validate_public_http_url,
};

pub const CACHE_TTL: Duration = Duration::from_secs(7 * 60);
pub const CACHE_MAX_ENTRIES: usize = 64;
pub const DEFAULT_MAX_CHARS: usize = 8_000;
pub const MIN_PAGE_CHARS: usize = 200;
pub const MAX_PAGE_CHARS: usize = 24_000;
const HTTP_TIMEOUT: Duration = Duration::from_secs(12);
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Hierarchy/0.1 Safari/537.36";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WebSearchHit {
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSearchResponse {
    pub engine: String,
    pub results: Vec<WebSearchHit>,
    #[serde(default)]
    pub fallback_notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadPageResponse {
    pub title: String,
    pub url: String,
    pub excerpt: String,
    pub content: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImageSearchHit {
    pub url: String,
    #[serde(default)]
    pub alt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageSearchResponse {
    pub source: String,
    pub results: Vec<ImageSearchHit>,
    #[serde(default)]
    pub fallback_notes: Vec<String>,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Desktop bridge implemented by `src-tauri/src/ai_browser.rs` using the
/// capability-isolated hidden `ai-research` child webview.
pub trait ResearchBridge: Send + Sync {
    fn web_search<'a>(
        &'a self,
        query: String,
        engine: Option<String>,
        limit: usize,
    ) -> BoxFuture<'a, Result<WebSearchResponse, String>>;

    fn read_page<'a>(
        &'a self,
        url: String,
        max_chars: usize,
    ) -> BoxFuture<'a, Result<ReadPageResponse, String>>;

    fn image_search<'a>(
        &'a self,
        query: String,
        source: Option<String>,
        orientation: Option<String>,
        limit: usize,
    ) -> BoxFuture<'a, Result<ImageSearchResponse, String>>;
}

struct CacheEntry {
    stored_at: Instant,
    payload: String,
}

pub struct ResearchCache {
    entries: Mutex<HashMap<String, CacheEntry>>,
    http: reqwest::Client,
}

impl Default for ResearchCache {
    fn default() -> Self {
        let http = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .connect_timeout(Duration::from_secs(6))
            .redirect(reqwest::redirect::Policy::limited(4))
            .user_agent(USER_AGENT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            entries: Mutex::new(HashMap::new()),
            http,
        }
    }
}

impl ResearchCache {
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub fn get(&self, key: &str) -> Option<String> {
        let mut guard = self.entries.lock().ok()?;
        let now = Instant::now();
        if let Some(entry) = guard.get(key) {
            if now.duration_since(entry.stored_at) <= CACHE_TTL {
                return Some(entry.payload.clone());
            }
            guard.remove(key);
        }
        None
    }

    pub fn put(&self, key: String, payload: String) {
        let Ok(mut guard) = self.entries.lock() else {
            return;
        };
        let now = Instant::now();
        guard.retain(|_, entry| now.duration_since(entry.stored_at) <= CACHE_TTL);
        if guard.len() >= CACHE_MAX_ENTRIES
            && let Some(oldest) = guard
                .iter()
                .min_by_key(|(_, e)| e.stored_at)
                .map(|(k, _)| k.clone())
        {
            guard.remove(&oldest);
        }
        guard.insert(
            key,
            CacheEntry {
                stored_at: now,
                payload,
            },
        );
    }
}

// ── Search URL & redirect helpers (shared with Tauri ai-research webview) ────

pub fn web_engine_chain(requested: Option<&str>) -> Vec<&'static str> {
    match requested
        .unwrap_or("auto")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "duckduckgo" | "ddg" => vec!["duckduckgo"],
        "bing" => vec!["bing"],
        "brave" => vec!["brave"],
        _ => vec!["duckduckgo", "bing", "brave"],
    }
}

pub fn image_source_chain(requested: Option<&str>) -> Vec<&'static str> {
    match requested
        .unwrap_or("auto")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "unsplash" => vec!["unsplash"],
        "pexels" => vec!["pexels"],
        "pixabay" => vec!["pixabay"],
        "openverse" => vec!["openverse", "wikimedia"],
        "wikimedia" => vec!["wikimedia"],
        _ => vec!["unsplash", "pexels", "pixabay", "openverse", "wikimedia"],
    }
}

pub fn encode_query(query: &str) -> String {
    utf8_percent_encode(query.trim(), NON_ALPHANUMERIC).to_string()
}

pub fn slugify_query(query: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in query.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        encode_query(query)
    } else {
        out
    }
}

pub fn build_web_search_url(engine: &str, query: &str) -> HubResult<String> {
    let encoded = encode_query(query);
    match engine {
        "duckduckgo" => Ok(format!("https://html.duckduckgo.com/html/?q={encoded}")),
        "bing" => Ok(format!("https://www.bing.com/search?q={encoded}")),
        "brave" => Ok(format!("https://search.brave.com/search?q={encoded}")),
        other => Err(HubError::InvalidInput {
            field: Some("engine".into()),
            message: format!("unsupported web search engine '{other}'"),
        }),
    }
}

pub fn build_image_search_url(
    source: &str,
    query: &str,
    orientation: Option<&str>,
) -> Option<String> {
    let orient = orientation.map(|o| o.trim().to_ascii_lowercase());
    match source {
        "unsplash" => {
            let slug = slugify_query(query);
            let suffix = match orient.as_deref() {
                Some("landscape") => "?orientation=landscape",
                Some("portrait") => "?orientation=portrait",
                Some("square") => "?orientation=squarish",
                _ => "",
            };
            Some(format!("https://unsplash.com/s/photos/{slug}{suffix}"))
        }
        "pexels" => {
            let encoded = encode_query(query);
            let suffix = match orient.as_deref() {
                Some("landscape") => "?orientation=landscape",
                Some("portrait") => "?orientation=portrait",
                Some("square") => "?orientation=square",
                _ => "",
            };
            Some(format!("https://www.pexels.com/search/{encoded}/{suffix}"))
        }
        "pixabay" => {
            let encoded = encode_query(query);
            let suffix = match orient.as_deref() {
                Some("landscape") => "?orientation=horizontal",
                Some("portrait") => "?orientation=vertical",
                _ => "",
            };
            Some(format!(
                "https://pixabay.com/images/search/{encoded}/{suffix}"
            ))
        }
        _ => None,
    }
}

/// Unwrap DuckDuckGo `/l/?uddg=` and Bing `/ck/a?u=a1...` redirect links into
/// validated public HTTP(S) URLs.
pub fn unwrap_search_redirect(raw: &str) -> Option<String> {
    let normalized = if raw.starts_with("//") {
        format!("https:{raw}")
    } else {
        raw.trim().to_string()
    };
    let parsed = Url::parse(&normalized).ok()?;
    if let Some(host) = parsed.host_str() {
        if host.ends_with("duckduckgo.com") && parsed.path().starts_with("/l/") {
            for (k, v) in parsed.query_pairs() {
                if k == "uddg" {
                    let decoded = percent_decode_str(&v).decode_utf8_lossy().into_owned();
                    return validate_public_http_url(&decoded)
                        .ok()
                        .map(|u| u.to_string());
                }
            }
            return None;
        }
        if host.ends_with("bing.com") && parsed.path().starts_with("/ck/a") {
            for (k, v) in parsed.query_pairs() {
                if k == "u"
                    && let Some(b64) = v.strip_prefix("a1")
                    && let Some(decoded) = decode_base64url_utf8(b64)
                {
                    return validate_public_http_url(&decoded)
                        .ok()
                        .map(|u| u.to_string());
                }
            }
        }
    }
    validate_public_http_url(&normalized)
        .ok()
        .map(|u| u.to_string())
}

pub fn decode_base64url_utf8(input: &str) -> Option<String> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for byte in input.bytes() {
        let val = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    String::from_utf8(out).ok()
}

// ── Readability extraction (`dom_smoothie`) ──────────────────────────────────

pub fn normalize_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(MAX_PAGE_CHARS));
    let mut blank_run = 0usize;
    for raw_line in text.lines() {
        let line = raw_line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            if !out.is_empty() && blank_run < 1 {
                out.push('\n');
                blank_run += 1;
            }
        } else {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&line);
            blank_run = 0;
        }
    }
    out.trim().to_string()
}

pub fn truncate_chars(text: &str, max_chars: usize) -> (String, bool) {
    let count = text.chars().count();
    if count <= max_chars {
        return (text.to_string(), false);
    }
    let cut: String = text.chars().take(max_chars).collect();
    (cut.trim_end().to_string(), true)
}

pub fn extract_readable_article(
    html: &str,
    url: &str,
    max_chars: usize,
) -> HubResult<(String, String, String, bool)> {
    let limit = max_chars.clamp(MIN_PAGE_CHARS, MAX_PAGE_CHARS);
    let cfg = ReadabilityConfig::default();
    let mut reader = Readability::new(html, Some(url), Some(cfg)).map_err(|err| {
        HubError::BrowserActionFailed {
            message: format!("HTML parse failed: {err}"),
        }
    })?;
    let article = reader
        .parse()
        .map_err(|err| HubError::BrowserActionFailed {
            message: format!("could not extract readable content: {err}"),
        })?;
    let title = normalize_whitespace(&article.title);
    let excerpt = normalize_whitespace(article.excerpt.as_deref().unwrap_or(""));
    let normalized = normalize_whitespace(&article.text_content);
    let (content, truncated) = truncate_chars(&normalized, limit);
    Ok((title, excerpt, content, truncated))
}

// ── Public API entry points (Hub service layer) ──────────────────────────────

fn emit_research_status(hub: &Hub, active: bool, kind: &str, label: &str, url: &str) {
    hub.events().publish(HubEvent::new(
        hub.clock().now_ms(),
        "browser.research_status",
        EntityRef::new("browser", "research"),
        json!({
            "active": active,
            "kind": kind,
            "label": label,
            "url": url,
        }),
    ));
}

pub async fn web_search(
    hub: &Hub,
    query: &str,
    engine: Option<&str>,
    limit: Option<usize>,
) -> HubResult<WebSearchResponse> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("query".into()),
            message: "search query must not be empty".into(),
        });
    }
    let capped = limit.unwrap_or(6).clamp(1, 20);
    let requested = engine.unwrap_or("auto").trim().to_ascii_lowercase();
    let cache_key = format!("web:{requested}:{capped}:{}", trimmed.to_ascii_lowercase());
    if let Some(cached) = hub.browser().research_cache.get(&cache_key)
        && let Ok(resp) = serde_json::from_str::<WebSearchResponse>(&cached)
    {
        return Ok(resp);
    }

    // Prefer Tauri's isolated `ai-research` native child webview if registered.
    if let Some(bridge) = hub.browser().research_bridge() {
        emit_research_status(
            hub,
            true,
            "web_search",
            &format!("Searching for \"{trimmed}\""),
            "",
        );
        let res = bridge
            .web_search(trimmed.to_string(), Some(requested.clone()), capped)
            .await;
        emit_research_status(hub, false, "", "", "");
        if let Ok(resp) = res
            && !resp.results.is_empty()
        {
            if let Ok(json_str) = serde_json::to_string(&resp) {
                hub.browser().research_cache.put(cache_key, json_str);
            }
            return Ok(resp);
        }
    }

    // Pure-Rust HTTP fallback (works identically in headless/MCP/test environments).
    let chain = web_engine_chain(Some(&requested));
    let mut notes = Vec::new();
    let mut chosen_engine = chain.first().copied().unwrap_or("duckduckgo").to_string();
    let mut results = Vec::new();

    for eng in chain {
        let search_url = build_web_search_url(eng, trimmed)?;
        emit_research_status(
            hub,
            true,
            "web_search",
            &format!("Searching {eng} for \"{trimmed}\""),
            &search_url,
        );
        match fetch_and_parse_serp(
            hub.browser().research_cache.http(),
            eng,
            &search_url,
            capped,
        )
        .await
        {
            Ok((hits, challenge)) => {
                if challenge {
                    notes.push(format!(
                        "{eng}: verification challenge encountered (skipped)"
                    ));
                    continue;
                }
                if !hits.is_empty() {
                    chosen_engine = eng.to_string();
                    results = hits;
                    break;
                }
                notes.push(format!("{eng}: no results extracted"));
            }
            Err(err) => notes.push(format!("{eng}: {err}")),
        }
    }
    emit_research_status(hub, false, "", "", "");

    let resp = WebSearchResponse {
        engine: chosen_engine,
        results,
        fallback_notes: notes,
    };
    if !resp.results.is_empty()
        && let Ok(serialized) = serde_json::to_string(&resp)
    {
        hub.browser().research_cache.put(cache_key, serialized);
    }
    Ok(resp)
}

pub async fn read_page(
    hub: &Hub,
    raw_url: &str,
    max_chars: Option<usize>,
) -> HubResult<ReadPageResponse> {
    let ctx = PolicyEvalContext {
        workspace_id: None,
        project_id: None,
        session_id: None,
        task_id: None,
        action_kind: ActionKind::ReadUrl,
        hub_mcp_port: None,
    };
    match evaluate_url(hub, raw_url, &ctx) {
        PolicyVerdict::Allow => {}
        PolicyVerdict::HardBlock(block) => return Err(block.into_hub_error(raw_url)),
        PolicyVerdict::Deny { origin, reason } | PolicyVerdict::Ask { origin, reason, .. } => {
            return Err(HubError::BrowserOriginDenied { origin, reason });
        }
    }
    let parsed_url = validate_public_http_url(raw_url).map_err(|b| b.into_hub_error(raw_url))?;
    ensure_public_resolved_host(&parsed_url).await?;

    let limit = max_chars
        .unwrap_or(DEFAULT_MAX_CHARS)
        .clamp(MIN_PAGE_CHARS, MAX_PAGE_CHARS);
    let canonical = parsed_url.to_string();
    let cache_key = format!("page:{limit}:{canonical}");
    if let Some(cached) = hub.browser().research_cache.get(&cache_key)
        && let Ok(resp) = serde_json::from_str::<ReadPageResponse>(&cached)
    {
        return Ok(resp);
    }

    if let Some(bridge) = hub.browser().research_bridge() {
        emit_research_status(
            hub,
            true,
            "read_page",
            &format!("Reading {}", parsed_url.host_str().unwrap_or("page")),
            &canonical,
        );
        let res = bridge.read_page(canonical.clone(), limit).await;
        emit_research_status(hub, false, "", "", "");
        if let Ok(resp) = res {
            if let Ok(serialized) = serde_json::to_string(&resp) {
                hub.browser().research_cache.put(cache_key, serialized);
            }
            return Ok(resp);
        }
    }

    emit_research_status(
        hub,
        true,
        "read_page",
        &format!("Reading {}", parsed_url.host_str().unwrap_or("page")),
        &canonical,
    );
    let response = hub
        .browser()
        .research_cache
        .http()
        .get(&canonical)
        .send()
        .await
        .map_err(|err| {
            emit_research_status(hub, false, "", "", "");
            HubError::BrowserActionFailed {
                message: format!("HTTP fetch failed: {err}"),
            }
        })?;
    let final_url = response.url().to_string();
    let validated_final = validate_public_http_url(&final_url)
        .map_err(|b| {
            emit_research_status(hub, false, "", "", "");
            b.into_hub_error(&final_url)
        })?
        .to_string();
    let html = response.text().await.map_err(|err| {
        emit_research_status(hub, false, "", "", "");
        HubError::BrowserActionFailed {
            message: format!("could not read HTTP body: {err}"),
        }
    })?;
    emit_research_status(hub, false, "", "", "");

    if detect_captcha_signature("", &html, &[]) {
        return Err(HubError::BrowserCaptchaRequired {
            origin: parsed_url.host_str().unwrap_or("").to_string(),
            url: validated_final,
        });
    }
    let (title, excerpt, content, truncated) =
        extract_readable_article(&html, &validated_final, limit)?;
    let out = ReadPageResponse {
        title,
        url: validated_final,
        excerpt,
        content,
        truncated,
    };
    if let Ok(serialized) = serde_json::to_string(&out) {
        hub.browser().research_cache.put(cache_key, serialized);
    }
    Ok(out)
}

pub async fn image_search(
    hub: &Hub,
    query: &str,
    source: Option<&str>,
    orientation: Option<&str>,
    limit: Option<usize>,
) -> HubResult<ImageSearchResponse> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("query".into()),
            message: "image search query must not be empty".into(),
        });
    }
    let capped = limit.unwrap_or(6).clamp(1, 20);
    let req_source = source.unwrap_or("auto").trim().to_ascii_lowercase();
    let cache_key = format!(
        "img:{req_source}:{}:{capped}:{}",
        orientation.unwrap_or("any"),
        trimmed.to_ascii_lowercase()
    );
    if let Some(cached) = hub.browser().research_cache.get(&cache_key)
        && let Ok(resp) = serde_json::from_str::<ImageSearchResponse>(&cached)
    {
        return Ok(resp);
    }

    if let Some(bridge) = hub.browser().research_bridge() {
        emit_research_status(
            hub,
            true,
            "image_search",
            &format!("Searching images for \"{trimmed}\""),
            "",
        );
        let res = bridge
            .image_search(
                trimmed.to_string(),
                Some(req_source.clone()),
                orientation.map(str::to_string),
                capped,
            )
            .await;
        emit_research_status(hub, false, "", "", "");
        if let Ok(resp) = res
            && !resp.results.is_empty()
        {
            if let Ok(serialized) = serde_json::to_string(&resp) {
                hub.browser().research_cache.put(cache_key, serialized);
            }
            return Ok(resp);
        }
    }

    // Direct public JSON API fallback: Openverse -> Wikimedia Commons (strictly link-only).
    let http = hub.browser().research_cache.http();
    let mut notes = Vec::new();
    let mut results = Vec::new();
    let mut chosen = "openverse".to_string();

    if matches!(
        req_source.as_str(),
        "auto" | "openverse" | "unsplash" | "pexels" | "pixabay"
    ) {
        match query_openverse(http, trimmed, orientation, capped).await {
            Ok(hits) if !hits.is_empty() => {
                chosen = "openverse".into();
                results = hits;
            }
            Ok(_) => notes.push("openverse: no images returned".into()),
            Err(err) => notes.push(format!("openverse: {err}")),
        }
    }
    if results.is_empty() {
        match query_wikimedia(http, trimmed, capped).await {
            Ok(hits) if !hits.is_empty() => {
                chosen = "wikimedia".into();
                results = hits;
            }
            Ok(_) => notes.push("wikimedia: no images returned".into()),
            Err(err) => notes.push(format!("wikimedia: {err}")),
        }
    }

    let resp = ImageSearchResponse {
        source: chosen,
        results,
        fallback_notes: notes,
    };
    if !resp.results.is_empty()
        && let Ok(serialized) = serde_json::to_string(&resp)
    {
        hub.browser().research_cache.put(cache_key, serialized);
    }
    Ok(resp)
}

// ── Direct HTTP SERP & Stock Image helpers ───────────────────────────────────

async fn fetch_and_parse_serp(
    http: &reqwest::Client,
    engine: &str,
    url: &str,
    limit: usize,
) -> Result<(Vec<WebSearchHit>, bool), String> {
    let resp = http
        .get(url)
        .header("Accept", "text/html,application/xhtml+xml")
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let html = resp.text().await.map_err(|err| err.to_string())?;
    if detect_captcha_signature("", &html, &[]) {
        return Ok((vec![], true));
    }
    let hits = parse_serp_html(engine, &html, limit);
    Ok((hits, false))
}

pub fn parse_serp_html(engine: &str, html: &str, limit: usize) -> Vec<WebSearchHit> {
    let pattern = match engine {
        "duckduckgo" => {
            r#"(?is)<a[^>]*class="[^"]*result__a[^"]*"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#
        }
        "bing" => {
            r#"(?is)<li[^>]*class="[^"]*b_algo[^"]*"[^>]*>.*?<h2[^>]*>\s*<a[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#
        }
        _ => {
            r#"(?is)<a[^>]*href="(https?://[^"]+)"[^>]*class="[^"]*heading-serpresult[^"]*"[^>]*>(.*?)</a>"#
        }
    };
    let Ok(re) = Regex::new(pattern) else {
        return vec![];
    };
    let Ok(tag_re) = Regex::new(r"(?is)<[^>]+>") else {
        return vec![];
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for caps in re.captures_iter(html) {
        if out.len() >= limit {
            break;
        }
        let raw_href = html_unescape(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
        let raw_title = tag_re.replace_all(caps.get(2).map(|m| m.as_str()).unwrap_or(""), " ");
        let title = normalize_whitespace(&html_unescape(&raw_title));
        if title.is_empty() || raw_href.is_empty() {
            continue;
        }
        let Some(clean_url) = unwrap_search_redirect(&raw_href) else {
            continue;
        };
        if !seen.insert(clean_url.clone()) {
            continue;
        }
        out.push(WebSearchHit {
            title,
            url: clean_url,
            snippet: String::new(),
        });
    }
    out
}

fn html_unescape(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
}

pub async fn query_openverse(
    http: &reqwest::Client,
    query: &str,
    orientation: Option<&str>,
    limit: usize,
) -> Result<Vec<ImageSearchHit>, String> {
    let mut url = format!(
        "https://api.openverse.org/v1/images/?q={}&page_size={}",
        encode_query(query),
        limit.clamp(1, 20)
    );
    if let Some(ar) = match orientation
        .map(|o| o.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("landscape") => Some("wide"),
        Some("portrait") => Some("tall"),
        Some("square") => Some("square"),
        _ => None,
    } {
        url.push_str("&aspect_ratio=");
        url.push_str(ar);
    }
    let resp = http
        .get(&url)
        .send()
        .await
        .map_err(|err| format!("Openverse request failed: {err}"))?;
    if !resp.status().is_success() {
        return Err(format!("Openverse returned HTTP {}", resp.status()));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|err| format!("Openverse JSON error: {err}"))?;
    let mut out = Vec::new();
    if let Some(arr) = body.get("results").and_then(Value::as_array) {
        for item in arr {
            if out.len() >= limit {
                break;
            }
            let Some(img_url) = item.get("url").and_then(Value::as_str) else {
                continue;
            };
            if !img_url.starts_with("https://") || validate_public_http_url(img_url).is_err() {
                continue;
            }
            let width = item.get("width").and_then(Value::as_u64).map(|v| v as u32);
            let height = item.get("height").and_then(Value::as_u64).map(|v| v as u32);
            if width.is_some_and(|w| w < 400) {
                continue;
            }
            let alt: String = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .chars()
                .take(140)
                .collect();
            let creator = item
                .get("creator")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let license = item
                .get("license")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let attribution = match (creator.is_empty(), license.is_empty()) {
                (false, false) => Some(format!("{creator} ({license})")),
                (false, true) => Some(creator.to_string()),
                (true, false) => Some(license.to_string()),
                (true, true) => None,
            };
            out.push(ImageSearchHit {
                url: img_url.to_string(),
                alt,
                width,
                height,
                source: "openverse".to_string(),
                attribution,
            });
        }
    }
    Ok(out)
}

pub async fn query_wikimedia(
    http: &reqwest::Client,
    query: &str,
    limit: usize,
) -> Result<Vec<ImageSearchHit>, String> {
    let url = format!(
        "https://commons.wikimedia.org/w/api.php?action=query&generator=search&gsrnamespace=6&gsrsearch={}%20filetype:bitmap&gsrlimit={}&prop=imageinfo&iiprop=url|size|extmetadata&iiurlwidth=1600&format=json",
        encode_query(query),
        limit.clamp(1, 20)
    );
    let resp = http
        .get(&url)
        .send()
        .await
        .map_err(|err| format!("Wikimedia request failed: {err}"))?;
    if !resp.status().is_success() {
        return Err(format!("Wikimedia returned HTTP {}", resp.status()));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|err| format!("Wikimedia JSON error: {err}"))?;
    let mut out = Vec::new();
    if let Some(pages) = body
        .get("query")
        .and_then(|q| q.get("pages"))
        .and_then(Value::as_object)
    {
        for page in pages.values() {
            if out.len() >= limit {
                break;
            }
            let Some(info) = page
                .get("imageinfo")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
            else {
                continue;
            };
            let chosen = info
                .get("thumburl")
                .and_then(Value::as_str)
                .or_else(|| info.get("url").and_then(Value::as_str));
            let Some(img_url) = chosen else {
                continue;
            };
            if !img_url.starts_with("https://upload.wikimedia.org/") {
                continue;
            }
            let width = info
                .get("thumbwidth")
                .or_else(|| info.get("width"))
                .and_then(Value::as_u64)
                .map(|v| v as u32);
            let height = info
                .get("thumbheight")
                .or_else(|| info.get("height"))
                .and_then(Value::as_u64)
                .map(|v| v as u32);
            if width.is_some_and(|w| w < 400) {
                continue;
            }
            let title = page
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .strip_prefix("File:")
                .unwrap_or("")
                .replace('_', " ");
            let license = info
                .get("extmetadata")
                .and_then(|m| m.get("LicenseShortName"))
                .and_then(|l| l.get("value"))
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            out.push(ImageSearchHit {
                url: img_url.to_string(),
                alt: title.chars().take(140).collect(),
                width,
                height,
                source: "wikimedia".to_string(),
                attribution: license,
            });
        }
    }
    Ok(out)
}
