//! Compact Accessibility Tree snapshotter + Rust-side Set-of-Mark & sensitive
//! pixel masking (B5).
//!
//! * Pulls `Accessibility.getFullAXTree` + viewport & sensitive element rects via CDP.
//! * Prunes ignored/empty/offscreen noise, assigns deterministic `@e1`, `@e2`, … refs.
//! * Masks `input[type="password"]`, `autocomplete="cc-*"` / `*-password` / `one-time-code`,
//!   and unapproved cross-origin `<iframe>` nodes BEFORE serialization.
//! * Renders solid-black redaction rectangles over sensitive pixel regions and optional
//!   numbered Set-of-Mark corner badges **purely in Rust** (`image` crate) — zero DOM mutation!

use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use base64::Engine as _;
use image::{ImageFormat, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use crate::error::{HubError, HubResult};

use super::cdp::CdpConnection;
use super::policy::{detect_captcha_signature, redact_url_query};

pub const DEFAULT_MAX_NODES: usize = 400;
pub const MAX_SNAPSHOT_CHARS: usize = 12_000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ElementRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AxElementRef {
    pub ref_id: String,
    pub index: usize,
    pub backend_dom_node_id: Option<i64>,
    pub frame_id: Option<String>,
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    pub disabled: bool,
    pub selected: Option<bool>,
    pub checked: Option<String>,
    pub sensitive: bool,
    pub bounds: Option<ElementRect>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotOptions {
    pub max_nodes: Option<usize>,
    pub scope_ref: Option<String>,
    pub include_som_screenshot: bool,
}

impl Default for SnapshotOptions {
    fn default() -> Self {
        Self {
            max_nodes: Some(DEFAULT_MAX_NODES),
            scope_ref: None,
            include_som_screenshot: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserSnapshot {
    pub url: String,
    pub title: String,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub scroll_x: f64,
    pub scroll_y: f64,
    pub scroll_height: f64,
    pub text: String,
    pub elements: Vec<AxElementRef>,
    pub sensitive_rects: Vec<ElementRect>,
    pub redacted_iframe_origins: Vec<String>,
    pub som_png_base64: Option<String>,
    pub captcha_detected: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct PageProbe {
    #[serde(default)]
    url: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    viewport_width: u32,
    #[serde(default)]
    viewport_height: u32,
    #[serde(default)]
    scroll_x: f64,
    #[serde(default)]
    scroll_y: f64,
    #[serde(default)]
    scroll_height: f64,
    #[serde(default)]
    body_excerpt: String,
    #[serde(default)]
    captcha_markers: Vec<String>,
    #[serde(default)]
    sensitive_rects: Vec<ElementRect>,
    #[serde(default)]
    redacted_iframes: Vec<RedactedIframeInfo>,
}

#[derive(Debug, Clone, Deserialize)]
struct RedactedIframeInfo {
    origin: String,
    rect: ElementRect,
}

const INTERACTIVE_OR_SEMANTIC_ROLES: &[&str] = &[
    "button",
    "link",
    "textbox",
    "searchbox",
    "combobox",
    "listbox",
    "option",
    "checkbox",
    "radio",
    "switch",
    "tab",
    "tabpanel",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "slider",
    "spinbutton",
    "heading",
    "dialog",
    "alertdialog",
    "alert",
    "status",
    "img",
    "table",
    "row",
    "cell",
    "columnheader",
    "navigation",
    "main",
    "form",
    "region",
    "banner",
    "contentinfo",
];

fn is_sensitive_name_or_autocomplete(
    role: &str,
    name: &str,
    props: &HashMap<String, Value>,
) -> bool {
    let lower_role = role.to_ascii_lowercase();
    let lower_name = name.to_ascii_lowercase();
    if lower_role.contains("password") {
        return true;
    }
    if let Some(ac) = props.get("autocomplete").and_then(Value::as_str) {
        let lac = ac.to_ascii_lowercase();
        if lac.starts_with("cc-")
            || lac.contains("password")
            || lac == "one-time-code"
            || lac.contains("credit")
        {
            return true;
        }
    }
    if props
        .get("isPassword")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return true;
    }
    if matches!(lower_role.as_str(), "textbox" | "searchbox" | "combobox")
        && (lower_name.contains("password")
            || lower_name.contains("passcode")
            || lower_name.contains("credit card")
            || lower_name.contains("card number")
            || lower_name.contains("cvv")
            || lower_name.contains("cvc")
            || lower_name.contains("security code"))
    {
        return true;
    }
    false
}

/// Capture a pruned AX tree snapshot and optional Set-of-Mark screenshot from a CDP target.
pub async fn capture_snapshot(
    cdp: &CdpConnection,
    cdp_session_id: &str,
    options: &SnapshotOptions,
    allowed_iframe_origins: &HashSet<String>,
    existing_refs: &HashMap<String, AxElementRef>,
) -> HubResult<BrowserSnapshot> {
    let probe = probe_page_metrics_and_sensitive_surfaces(cdp, cdp_session_id).await?;

    let ax_raw = cdp
        .send(
            Some(cdp_session_id),
            "Accessibility.getFullAXTree",
            json!({}),
        )
        .await?;
    let nodes = ax_raw
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    // Filter cross-origin iframes not in allowed_iframe_origins.
    let mut sensitive_rects = probe.sensitive_rects.clone();
    let mut redacted_iframe_origins = Vec::new();
    for iframe in &probe.redacted_iframes {
        if !allowed_iframe_origins.contains(&iframe.origin) {
            sensitive_rects.push(iframe.rect);
            if !redacted_iframe_origins.contains(&iframe.origin) {
                redacted_iframe_origins.push(iframe.origin.clone());
            }
        }
    }

    // Optional subtree scope filter by backend_dom_node_id from previous snapshot ref.
    let scope_backend_id = options
        .scope_ref
        .as_deref()
        .and_then(|r| existing_refs.get(r))
        .and_then(|el| el.backend_dom_node_id);

    let max_nodes = options
        .max_nodes
        .unwrap_or(DEFAULT_MAX_NODES)
        .clamp(1, DEFAULT_MAX_NODES);

    let mut elements = build_pruned_ax_elements(&nodes, scope_backend_id, max_nodes);

    // Resolve visible bounding boxes for interactive elements (batched best-effort).
    for el in elements.iter_mut().take(120) {
        if let Some(backend_id) = el.backend_dom_node_id
            && let Ok(rect) = resolve_node_rect(cdp, cdp_session_id, backend_id).await
            && rect.width > 0.0
            && rect.height > 0.0
        {
            if el.sensitive {
                sensitive_rects.push(rect);
            }
            el.bounds = Some(rect);
        }
    }

    let redacted_url = redact_url_query(&probe.url);
    let text = format_compact_snapshot(
        &redacted_url,
        probe.viewport_width,
        probe.viewport_height,
        probe.scroll_y,
        probe.scroll_height,
        &elements,
        &redacted_iframe_origins,
    );

    let captcha_detected =
        detect_captcha_signature(&probe.title, &probe.body_excerpt, &probe.captcha_markers);

    let som_png_base64 = if options.include_som_screenshot {
        let shot = cdp
            .send(
                Some(cdp_session_id),
                "Page.captureScreenshot",
                json!({ "format": "png" }),
            )
            .await?;
        if let Some(raw_b64) = shot.get("data").and_then(Value::as_str)
            && let Ok(raw_png) = base64::engine::general_purpose::STANDARD.decode(raw_b64)
        {
            let annotated = mask_and_annotate_png(&raw_png, &sensitive_rects, &elements, true)?;
            Some(base64::engine::general_purpose::STANDARD.encode(annotated))
        } else {
            None
        }
    } else {
        None
    };

    Ok(BrowserSnapshot {
        url: redacted_url,
        title: probe.title,
        viewport_width: probe.viewport_width,
        viewport_height: probe.viewport_height,
        scroll_x: probe.scroll_x,
        scroll_y: probe.scroll_y,
        scroll_height: probe.scroll_height,
        text,
        elements,
        sensitive_rects,
        redacted_iframe_origins,
        som_png_base64,
        captcha_detected,
    })
}

/// Read-only CDP Runtime probe to collect viewport metrics, password/CC bounding rects,
/// cross-origin iframe rects, and CAPTCHA markers without mutating the page DOM.
pub async fn probe_sensitive_rects(
    cdp: &CdpConnection,
    cdp_session_id: &str,
    allowed_iframe_origins: &HashSet<String>,
) -> HubResult<Vec<ElementRect>> {
    let probe = probe_page_metrics_and_sensitive_surfaces(cdp, cdp_session_id).await?;
    let mut rects = probe.sensitive_rects;
    for iframe in probe.redacted_iframes {
        if !allowed_iframe_origins.contains(&iframe.origin) {
            rects.push(iframe.rect);
        }
    }
    Ok(rects)
}

async fn probe_page_metrics_and_sensitive_surfaces(
    cdp: &CdpConnection,
    cdp_session_id: &str,
) -> HubResult<PageProbe> {
    let expr = r#"(() => {
      const origin = location.origin || "";
      const sensitive = [];
      const pushRect = (list, el) => {
        const r = el.getBoundingClientRect();
        if (r.width > 0 && r.height > 0 && r.bottom >= 0 && r.right >= 0 && r.top <= window.innerHeight && r.left <= window.innerWidth) {
          list.push({ x: r.left, y: r.top, width: r.width, height: r.height });
        }
      };
      const inputs = document.querySelectorAll('input, textarea');
      for (const inp of inputs) {
        const type = (inp.getAttribute('type') || '').toLowerCase();
        const ac = (inp.getAttribute('autocomplete') || '').toLowerCase();
        const name = ((inp.getAttribute('name') || '') + ' ' + (inp.getAttribute('id') || '')).toLowerCase();
        if (
          type === 'password' ||
          ac.startsWith('cc-') ||
          ac.includes('password') ||
          ac === 'one-time-code' ||
          /\b(password|passwd|cc-number|cvv|cvc|cardnumber)\b/.test(name)
        ) {
          pushRect(sensitive, inp);
        }
      }
      const redactedIframes = [];
      for (const frame of document.querySelectorAll('iframe')) {
        const src = frame.getAttribute('src') || '';
        let frameOrigin = '';
        try {
          if (src && !src.startsWith('about:') && !src.startsWith('javascript:')) {
            frameOrigin = new URL(src, location.href).origin;
          }
        } catch {}
        if (frameOrigin && frameOrigin !== origin) {
          const r = frame.getBoundingClientRect();
          if (r.width > 0 && r.height > 0) {
            redactedIframes.push({
              origin: frameOrigin,
              rect: { x: r.left, y: r.top, width: r.width, height: r.height }
            });
          }
        }
      }
      const markers = [];
      if (document.querySelector('#cf-challenge-running, .cf-turnstile')) markers.push('cf-turnstile');
      if (document.querySelector('iframe[src*="recaptcha"], .g-recaptcha')) markers.push('recaptcha');
      if (document.querySelector('iframe[src*="hcaptcha"], .h-captcha')) markers.push('hcaptcha');
      if (document.querySelector('#px-captcha')) markers.push('px-captcha');
      if (document.querySelector('altcha-widget')) markers.push('altcha');
      if (document.querySelector('[data-sitekey]')) markers.push('data-sitekey');
      const el = document.scrollingElement || document.documentElement;
      return {
        url: location.href || '',
        title: (document.title || '').trim(),
        viewport_width: Math.round(window.innerWidth || 1280),
        viewport_height: Math.round(window.innerHeight || 800),
        scroll_x: Math.round(window.scrollX || 0),
        scroll_y: Math.round(window.scrollY || 0),
        scroll_height: Math.round(el ? el.scrollHeight : window.innerHeight || 800),
        body_excerpt: (document.body ? document.body.innerText : '').slice(0, 2500),
        captcha_markers: markers,
        sensitive_rects: sensitive,
        redacted_iframes: redactedIframes
      };
    })()"#;

    let res = cdp
        .send(
            Some(cdp_session_id),
            "Runtime.evaluate",
            json!({
                "expression": expr,
                "returnByValue": true,
                "awaitPromise": false,
            }),
        )
        .await?;

    let val = res
        .get("result")
        .and_then(|r| r.get("value"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    Ok(serde_json::from_value::<PageProbe>(val).unwrap_or_default())
}

async fn resolve_node_rect(
    cdp: &CdpConnection,
    cdp_session_id: &str,
    backend_dom_node_id: i64,
) -> HubResult<ElementRect> {
    let res = cdp
        .send(
            Some(cdp_session_id),
            "DOM.getBoxModel",
            json!({ "backendNodeId": backend_dom_node_id }),
        )
        .await?;
    let quad = res
        .get("model")
        .and_then(|m| m.get("border"))
        .and_then(Value::as_array)
        .ok_or_else(|| HubError::BrowserActionFailed {
            message: "no box model quad".into(),
        })?;
    if quad.len() < 8 {
        return Err(HubError::BrowserActionFailed {
            message: "short box model quad".into(),
        });
    }
    let xs = [
        quad[0].as_f64().unwrap_or(0.0),
        quad[2].as_f64().unwrap_or(0.0),
        quad[4].as_f64().unwrap_or(0.0),
        quad[6].as_f64().unwrap_or(0.0),
    ];
    let ys = [
        quad[1].as_f64().unwrap_or(0.0),
        quad[3].as_f64().unwrap_or(0.0),
        quad[5].as_f64().unwrap_or(0.0),
        quad[7].as_f64().unwrap_or(0.0),
    ];
    let min_x = xs.into_iter().fold(f64::INFINITY, f64::min);
    let max_x = xs.into_iter().fold(f64::NEG_INFINITY, f64::max);
    let min_y = ys.into_iter().fold(f64::INFINITY, f64::min);
    let max_y = ys.into_iter().fold(f64::NEG_INFINITY, f64::max);
    Ok(ElementRect {
        x: min_x,
        y: min_y,
        width: (max_x - min_x).max(0.0),
        height: (max_y - min_y).max(0.0),
    })
}

/// Pure function: prune raw CDP AX tree nodes into deterministic `@e1..@eN` refs,
/// masking sensitive values before serialization.
pub fn build_pruned_ax_elements(
    nodes: &[Value],
    scope_backend_id: Option<i64>,
    max_nodes: usize,
) -> Vec<AxElementRef> {
    // Build parent -> child map when scoping to a subtree.
    let allowed_node_ids: Option<HashSet<String>> = scope_backend_id.map(|target_backend| {
        let mut by_id: HashMap<String, &Value> = HashMap::new();
        let mut root_ax_id: Option<String> = None;
        for n in nodes {
            if let Some(id) = n.get("nodeId").and_then(Value::as_str) {
                by_id.insert(id.to_string(), n);
                if n.get("backendDOMNodeId").and_then(Value::as_i64) == Some(target_backend) {
                    root_ax_id = Some(id.to_string());
                }
            }
        }
        let mut set = HashSet::new();
        if let Some(start) = root_ax_id {
            let mut stack = vec![start];
            while let Some(cur) = stack.pop() {
                if set.insert(cur.clone())
                    && let Some(node) = by_id.get(&cur)
                    && let Some(children) = node.get("childIds").and_then(Value::as_array)
                {
                    for child in children {
                        if let Some(cid) = child.as_str() {
                            stack.push(cid.to_string());
                        }
                    }
                }
            }
        }
        set
    });

    let mut out = Vec::new();
    let mut seen_text = HashSet::new();

    for node in nodes {
        if out.len() >= max_nodes {
            break;
        }
        if let Some(allowed) = &allowed_node_ids {
            let nid = node.get("nodeId").and_then(Value::as_str).unwrap_or("");
            if !allowed.contains(nid) {
                continue;
            }
        }
        if node
            .get("ignored")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let role = node
            .get("role")
            .and_then(|r| r.get("value"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if role.is_empty()
            || matches!(
                role.as_str(),
                "none" | "generic" | "presentation" | "inlinetextbox" | "linebreak" | "rootwebarea"
            )
        {
            continue;
        }

        let name = node
            .get("name")
            .and_then(|n| n.get("value"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        // Skip decorative images and empty static text.
        if role == "image" || role == "img" {
            if name.is_empty() {
                continue;
            }
        } else if role == "statictext" {
            if name.len() < 3 || !seen_text.insert(name.clone()) {
                continue;
            }
        } else if !INTERACTIVE_OR_SEMANTIC_ROLES.contains(&role.as_str()) {
            continue;
        }

        let mut props = HashMap::new();
        if let Some(arr) = node.get("properties").and_then(Value::as_array) {
            for prop in arr {
                if let Some(pname) = prop.get("name").and_then(Value::as_str) {
                    let pval = prop
                        .get("value")
                        .and_then(|v| v.get("value"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    props.insert(pname.to_string(), pval);
                }
            }
        }

        // Skip hidden nodes.
        if props
            .get("hidden")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }

        let sensitive = is_sensitive_name_or_autocomplete(&role, &name, &props);
        let raw_value = node
            .get("value")
            .and_then(|v| v.get("value"))
            .and_then(|v| match v {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            });
        let value = if sensitive {
            Some("[REDACTED]".to_string())
        } else {
            raw_value
        };

        let disabled = props
            .get("disabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let selected = props.get("selected").and_then(Value::as_bool);
        let checked = props.get("checked").and_then(|v| match v {
            Value::Bool(b) => Some(b.to_string()),
            Value::String(s) => Some(s.clone()),
            _ => None,
        });

        // Skip unlabelled structural wrappers that add no information.
        if name.is_empty()
            && value.is_none()
            && matches!(
                role.as_str(),
                "region"
                    | "navigation"
                    | "main"
                    | "form"
                    | "banner"
                    | "contentinfo"
                    | "table"
                    | "row"
            )
        {
            continue;
        }

        let index = out.len() + 1;
        out.push(AxElementRef {
            ref_id: format!("@e{index}"),
            index,
            backend_dom_node_id: node.get("backendDOMNodeId").and_then(Value::as_i64),
            frame_id: node
                .get("frameId")
                .and_then(Value::as_str)
                .map(str::to_string),
            role,
            name: name.chars().take(160).collect(),
            value: value.map(|v| v.chars().take(160).collect()),
            disabled,
            selected,
            checked,
            sensitive,
            bounds: None,
        });
    }

    out
}

pub fn format_compact_snapshot(
    url: &str,
    viewport_w: u32,
    viewport_h: u32,
    scroll_y: f64,
    scroll_height: f64,
    elements: &[AxElementRef],
    redacted_iframe_origins: &[String],
) -> String {
    let mut lines = Vec::with_capacity(elements.len() + redacted_iframe_origins.len() + 2);
    lines.push(format!(
        "[url: {url} | viewport: {viewport_w}x{viewport_h} | scroll: {}/{}]",
        scroll_y.round() as i64,
        scroll_height.round() as i64
    ));
    for origin in redacted_iframe_origins {
        lines.push(format!("[redacted cross-origin iframe: {origin}]"));
    }
    for el in elements {
        let mut line = format!("{:<5} {:<10} {:?}", el.ref_id, el.role, el.name);
        if let Some(val) = &el.value {
            line.push_str(&format!(" value={val:?}"));
        }
        if el.sensitive {
            line.push_str(" sensitive=true");
        }
        if el.disabled {
            line.push_str(" disabled=true");
        }
        if let Some(sel) = el.selected {
            line.push_str(&format!(" selected={sel}"));
        }
        if let Some(chk) = &el.checked {
            line.push_str(&format!(" checked={chk}"));
        }
        lines.push(line);
    }
    let joined = lines.join("\n");
    if joined.chars().count() <= MAX_SNAPSHOT_CHARS {
        joined
    } else {
        let truncated: String = joined.chars().take(MAX_SNAPSHOT_CHARS).collect();
        format!("{truncated}\n... [truncated at {MAX_SNAPSHOT_CHARS} chars]")
    }
}

// ── Pure-Rust PNG Sensitive Masking & Set-of-Mark Annotation ─────────────────

/// Physically scrubs every sensitive rectangle with solid black pixels (`#000000`),
/// and optionally draws numbered Set-of-Mark bounding boxes & corner badges in Rust.
pub fn mask_and_annotate_png(
    png_bytes: &[u8],
    sensitive_rects: &[ElementRect],
    elements: &[AxElementRef],
    draw_som_badges: bool,
) -> HubResult<Vec<u8>> {
    let decoded =
        image::load_from_memory(png_bytes).map_err(|err| HubError::BrowserActionFailed {
            message: format!("cannot decode screenshot PNG: {err}"),
        })?;
    let mut rgba: RgbaImage = decoded.to_rgba8();
    let img_w = rgba.width();
    let img_h = rgba.height();

    // 1. Paint solid black redaction boxes over sensitive pixels FIRST (and again AFTER SoM
    //    so badges can never accidentally reveal sensitive pixels).
    paint_black_masks(&mut rgba, sensitive_rects);

    // 2. Optional Set-of-Mark numbered bounding-box overlay.
    if draw_som_badges {
        let border = Rgba([22, 163, 74, 235]); // crisp emerald outline
        let badge_bg = Rgba([18, 18, 18, 240]);
        let badge_fg = Rgba([255, 255, 255, 255]);

        for el in elements {
            if el.sensitive {
                continue;
            }
            let Some(rect) = el.bounds else {
                continue;
            };
            if rect.width < 4.0 || rect.height < 4.0 {
                continue;
            }
            let x0 = (rect.x.floor().max(0.0) as u32).min(img_w.saturating_sub(1));
            let y0 = (rect.y.floor().max(0.0) as u32).min(img_h.saturating_sub(1));
            let x1 = ((rect.x + rect.width).ceil().max(0.0) as u32).min(img_w.saturating_sub(1));
            let y1 = ((rect.y + rect.height).ceil().max(0.0) as u32).min(img_h.saturating_sub(1));
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            draw_rect_outline(&mut rgba, x0, y0, x1, y1, border);
            let label = el.index.to_string();
            draw_badge(&mut rgba, x0, y0, &label, badge_bg, badge_fg);
        }
        // Re-apply sensitive redaction on top so no SoM line/badge overlaps sensitive content.
        paint_black_masks(&mut rgba, sensitive_rects);
    }

    let mut out = Cursor::new(Vec::with_capacity(png_bytes.len()));
    image::DynamicImage::ImageRgba8(rgba)
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|err| HubError::BrowserActionFailed {
            message: format!("cannot re-encode masked PNG: {err}"),
        })?;
    Ok(out.into_inner())
}

fn paint_black_masks(img: &mut RgbaImage, rects: &[ElementRect]) {
    let w = img.width();
    let h = img.height();
    let black = Rgba([0, 0, 0, 255]);
    for rect in rects {
        if rect.width <= 0.0 || rect.height <= 0.0 {
            continue;
        }
        let x0 = (rect.x.floor().max(0.0) as u32).min(w);
        let y0 = (rect.y.floor().max(0.0) as u32).min(h);
        let x1 = ((rect.x + rect.width).ceil().max(0.0) as u32).min(w);
        let y1 = ((rect.y + rect.height).ceil().max(0.0) as u32).min(h);
        for y in y0..y1 {
            for x in x0..x1 {
                img.put_pixel(x, y, black);
            }
        }
    }
}

fn draw_rect_outline(img: &mut RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32, color: Rgba<u8>) {
    let w = img.width();
    let h = img.height();
    for x in x0..=x1.min(w.saturating_sub(1)) {
        if y0 < h {
            img.put_pixel(x, y0, color);
        }
        if y1 < h {
            img.put_pixel(x, y1, color);
        }
    }
    for y in y0..=y1.min(h.saturating_sub(1)) {
        if x0 < w {
            img.put_pixel(x0, y, color);
        }
        if x1 < w {
            img.put_pixel(x1, y, color);
        }
    }
}

fn draw_badge(img: &mut RgbaImage, x: u32, y: u32, digits: &str, bg: Rgba<u8>, fg: Rgba<u8>) {
    let char_w = 4u32;
    let char_h = 5u32;
    let pad = 2u32;
    let bw = digits.len() as u32 * char_w + pad * 2;
    let bh = char_h + pad * 2;
    let w = img.width();
    let h = img.height();
    for py in y..(y + bh).min(h) {
        for px in x..(x + bw).min(w) {
            img.put_pixel(px, py, bg);
        }
    }
    for (idx, ch) in digits.chars().enumerate() {
        let glyph = digit_bitmap(ch);
        let gx = x + pad + (idx as u32) * char_w;
        let gy = y + pad;
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..3u32 {
                if (bits >> (2 - col)) & 1 == 1 {
                    let px = gx + col;
                    let py = gy + row as u32;
                    if px < w && py < h {
                        img.put_pixel(px, py, fg);
                    }
                }
            }
        }
    }
}

/// Compact 3x5 bitmap font for digits `0`–`9`.
fn digit_bitmap(ch: char) -> [u8; 5] {
    match ch {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        _ => [0b000, 0b000, 0b000, 0b000, 0b000],
    }
}

/// Extract origin string from raw URL (helper for iframe allowlist checks).
pub fn origin_of(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url).ok()?;
    let host = parsed.host_str()?;
    Some(match parsed.port() {
        Some(port) => format!("{}://{host}:{port}", parsed.scheme()),
        None => format!("{}://{host}", parsed.scheme()),
    })
}
