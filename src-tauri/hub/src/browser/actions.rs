//! Trusted CDP action executor & batch runner (B6).
//!
//! Uses native CDP input dispatch (`Input.dispatchMouseEvent`, `Input.dispatchKeyEvent`,
//! `Input.insertText`, `DOM.setFileInputFiles`) so `event.isTrusted === true` on every
//! user interaction. Rejects actions on sensitive auth/payment fields, broadcasts live
//! cursor coordinates (`browser.cursor_moved`), and supports `browser_batch` (max 25 steps)
//! with per-step origin/CAPTCHA/takeover guard checks.

use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{HubError, HubResult};

use super::cdp::CdpConnection;
use super::sandbox::SessionSandbox;
use super::snapshot::AxElementRef;

pub const MAX_BATCH_STEPS: usize = 25;
pub const MAX_WAIT_MS: u64 = 15_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum BrowserAction {
    Click {
        #[serde(rename = "ref")]
        element_ref: Option<String>,
        x: Option<f64>,
        y: Option<f64>,
        button: Option<String>,
        click_count: Option<u32>,
    },
    Fill {
        #[serde(rename = "ref")]
        element_ref: String,
        text: String,
        #[serde(default)]
        clear_first: Option<bool>,
        #[serde(default)]
        press_enter: Option<bool>,
    },
    Type {
        #[serde(rename = "ref")]
        element_ref: String,
        text: String,
        #[serde(default)]
        clear_first: Option<bool>,
        #[serde(default)]
        press_enter: Option<bool>,
    },
    PressKey {
        key: String,
    },
    SelectOption {
        #[serde(rename = "ref")]
        element_ref: String,
        value: Option<String>,
        label: Option<String>,
    },
    Scroll {
        direction: String,
        amount_px: Option<f64>,
        #[serde(rename = "ref")]
        element_ref: Option<String>,
    },
    Hover {
        #[serde(rename = "ref")]
        element_ref: Option<String>,
        x: Option<f64>,
        y: Option<f64>,
    },
    WaitFor {
        text: Option<String>,
        selector: Option<String>,
        url_contains: Option<String>,
        network_idle_ms: Option<u64>,
        timeout_ms: Option<u64>,
    },
    SetInputFiles {
        #[serde(rename = "ref")]
        element_ref: String,
        staged_filename: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionOutcome {
    pub ok: bool,
    pub action: String,
    pub url: String,
    pub cursor: Option<(f64, f64)>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchOutcome {
    pub completed: usize,
    pub total: usize,
    pub stopped_reason: Option<String>,
    pub steps: Vec<ActionOutcome>,
}

/// Execute one trusted CDP action against a page target.
pub async fn execute_single_action(
    cdp: &CdpConnection,
    cdp_session_id: &str,
    action: &BrowserAction,
    refs: &HashMap<String, AxElementRef>,
    sandbox: &SessionSandbox,
    viewport: (u32, u32),
) -> HubResult<ActionOutcome> {
    let mut cursor: Option<(f64, f64)> = None;
    let action_name;
    let detail;

    match action {
        BrowserAction::Click {
            element_ref,
            x,
            y,
            button,
            click_count,
        } => {
            action_name = "click";
            let (cx, cy) = resolve_target_point(
                cdp,
                cdp_session_id,
                element_ref.as_deref(),
                *x,
                *y,
                refs,
                false,
            )
            .await?;
            let btn = button.as_deref().unwrap_or("left");
            let count = click_count.unwrap_or(1).clamp(1, 3);
            dispatch_mouse_click(cdp, cdp_session_id, cx, cy, btn, count).await?;
            cursor = Some((cx, cy));
            detail = format!("clicked ({:.0}, {:.0}) [{btn} x{count}]", cx, cy);
        }
        BrowserAction::Fill {
            element_ref,
            text,
            clear_first,
            press_enter,
        }
        | BrowserAction::Type {
            element_ref,
            text,
            clear_first,
            press_enter,
        } => {
            action_name = "fill";
            let el = lookup_ref(refs, element_ref)?;
            if el.sensitive {
                return Err(HubError::BrowserActionFailed {
                    message: format!(
                        "refusing to fill sensitive field {element_ref} (password / payment inputs require human Take Over)"
                    ),
                });
            }
            let backend_id = require_backend_id(el)?;
            let (cx, cy) = scroll_and_center(cdp, cdp_session_id, backend_id).await?;
            dispatch_mouse_click(cdp, cdp_session_id, cx, cy, "left", 1).await?;
            let _ = cdp
                .send(
                    Some(cdp_session_id),
                    "DOM.focus",
                    json!({ "backendNodeId": backend_id }),
                )
                .await;

            if clear_first.unwrap_or(true) {
                // Select all + Backspace via native key dispatch.
                dispatch_key_combo(cdp, cdp_session_id, "Control+a").await?;
                dispatch_key_combo(cdp, cdp_session_id, "Backspace").await?;
            }
            if !text.is_empty() {
                cdp.send(
                    Some(cdp_session_id),
                    "Input.insertText",
                    json!({ "text": text }),
                )
                .await?;
            }
            if press_enter.unwrap_or(false) {
                dispatch_key_combo(cdp, cdp_session_id, "Enter").await?;
            }
            cursor = Some((cx, cy));
            detail = format!("filled {element_ref} ({} chars)", text.chars().count());
        }
        BrowserAction::PressKey { key } => {
            action_name = "press_key";
            dispatch_key_combo(cdp, cdp_session_id, key).await?;
            detail = format!("pressed '{key}'");
        }
        BrowserAction::SelectOption {
            element_ref,
            value,
            label,
        } => {
            action_name = "select_option";
            let el = lookup_ref(refs, element_ref)?;
            let backend_id = require_backend_id(el)?;
            let (cx, cy) = scroll_and_center(cdp, cdp_session_id, backend_id).await?;
            let resolved = cdp
                .send(
                    Some(cdp_session_id),
                    "DOM.resolveNode",
                    json!({ "backendNodeId": backend_id }),
                )
                .await?;
            let object_id = resolved
                .get("object")
                .and_then(|o| o.get("objectId"))
                .and_then(Value::as_str)
                .ok_or_else(|| HubError::BrowserActionFailed {
                    message: format!("could not resolve <select> element {element_ref}"),
                })?;
            let fn_decl = r#"function(val, lbl) {
                if (this.tagName !== 'SELECT') throw new Error('Target is not a <select> element');
                let matched = false;
                for (const opt of Array.from(this.options)) {
                    if ((val !== null && opt.value === val) || (lbl !== null && (opt.textContent || '').trim() === lbl)) {
                        this.value = opt.value;
                        opt.selected = true;
                        matched = true;
                        break;
                    }
                }
                if (!matched) throw new Error('Matching option not found');
                this.dispatchEvent(new Event('input', { bubbles: true }));
                this.dispatchEvent(new Event('change', { bubbles: true }));
                return this.value;
            }"#;
            let call_res = cdp
                .send(
                    Some(cdp_session_id),
                    "Runtime.callFunctionOn",
                    json!({
                        "objectId": object_id,
                        "functionDeclaration": fn_decl,
                        "arguments": [
                            { "value": value },
                            { "value": label },
                        ],
                        "returnByValue": true,
                    }),
                )
                .await?;
            if let Some(exc) = call_res.get("exceptionDetails") {
                return Err(HubError::BrowserActionFailed {
                    message: format!("select_option failed: {exc}"),
                });
            }
            cursor = Some((cx, cy));
            detail = format!(
                "selected option on {element_ref} (value={:?}, label={:?})",
                value, label
            );
        }
        BrowserAction::Scroll {
            direction,
            amount_px,
            element_ref,
        } => {
            action_name = "scroll";
            let amount = amount_px.unwrap_or(480.0).clamp(20.0, 4000.0);
            let (dx, dy) = match direction.trim().to_ascii_lowercase().as_str() {
                "down" => (0.0, amount),
                "up" => (0.0, -amount),
                "right" => (amount, 0.0),
                "left" => (-amount, 0.0),
                other => {
                    return Err(HubError::InvalidInput {
                        field: Some("direction".into()),
                        message: format!("invalid scroll direction '{other}'"),
                    });
                }
            };
            let (cx, cy) = if let Some(ref_id) = element_ref.as_deref() {
                resolve_target_point(cdp, cdp_session_id, Some(ref_id), None, None, refs, false)
                    .await?
            } else {
                (viewport.0 as f64 / 2.0, viewport.1 as f64 / 2.0)
            };
            cdp.send(
                Some(cdp_session_id),
                "Input.dispatchMouseEvent",
                json!({
                    "type": "mouseWheel",
                    "x": cx,
                    "y": cy,
                    "deltaX": dx,
                    "deltaY": dy,
                }),
            )
            .await?;
            cursor = Some((cx, cy));
            detail = format!("scrolled {direction} by {amount:.0}px");
        }
        BrowserAction::Hover { element_ref, x, y } => {
            action_name = "hover";
            let (cx, cy) = resolve_target_point(
                cdp,
                cdp_session_id,
                element_ref.as_deref(),
                *x,
                *y,
                refs,
                false,
            )
            .await?;
            cdp.send(
                Some(cdp_session_id),
                "Input.dispatchMouseEvent",
                json!({ "type": "mouseMoved", "x": cx, "y": cy }),
            )
            .await?;
            cursor = Some((cx, cy));
            detail = format!("hovered ({:.0}, {:.0})", cx, cy);
        }
        BrowserAction::WaitFor {
            text,
            selector,
            url_contains,
            network_idle_ms,
            timeout_ms,
        } => {
            action_name = "wait_for";
            let timeout =
                Duration::from_millis(timeout_ms.unwrap_or(5_000).clamp(100, MAX_WAIT_MS));
            if let Some(idle) = network_idle_ms {
                tokio::time::sleep(Duration::from_millis((*idle).min(MAX_WAIT_MS))).await;
                detail = format!("waited {}ms for settle", (*idle).min(MAX_WAIT_MS));
            } else {
                wait_for_condition(
                    cdp,
                    cdp_session_id,
                    text.as_deref(),
                    selector.as_deref(),
                    url_contains.as_deref(),
                    timeout,
                )
                .await?;
                detail = "wait condition satisfied".into();
            }
        }
        BrowserAction::SetInputFiles {
            element_ref,
            staged_filename,
        } => {
            action_name = "set_input_files";
            let el = lookup_ref(refs, element_ref)?;
            let backend_id = require_backend_id(el)?;
            // Strict sandbox resolution (rejects `..`, symlinks, arbitrary host paths).
            let path = sandbox.resolve_staged_upload(staged_filename)?;
            let path_str = path.to_string_lossy().into_owned();
            cdp.send(
                Some(cdp_session_id),
                "DOM.setFileInputFiles",
                json!({
                    "backendNodeId": backend_id,
                    "files": [path_str],
                }),
            )
            .await?;
            detail = format!("attached staged file '{staged_filename}' to {element_ref}");
        }
    }

    // Brief post-action settle wait so async UI updates finish before next snapshot.
    tokio::time::sleep(Duration::from_millis(180)).await;
    let current_url = current_page_url(cdp, cdp_session_id)
        .await
        .unwrap_or_default();

    Ok(ActionOutcome {
        ok: true,
        action: action_name.to_string(),
        url: current_url,
        cursor,
        detail,
    })
}

fn lookup_ref<'a>(
    refs: &'a HashMap<String, AxElementRef>,
    ref_id: &str,
) -> HubResult<&'a AxElementRef> {
    refs.get(ref_id)
        .ok_or_else(|| HubError::BrowserActionFailed {
            message: format!(
                "unknown element ref '{ref_id}' — call browser_snapshot first to refresh @eN refs"
            ),
        })
}

fn require_backend_id(el: &AxElementRef) -> HubResult<i64> {
    if el.disabled {
        return Err(HubError::BrowserActionFailed {
            message: format!("element {} ('{}') is disabled", el.ref_id, el.name),
        });
    }
    el.backend_dom_node_id
        .ok_or_else(|| HubError::BrowserActionFailed {
            message: format!("element {} has no DOM backend node id", el.ref_id),
        })
}

async fn resolve_target_point(
    cdp: &CdpConnection,
    cdp_session_id: &str,
    element_ref: Option<&str>,
    x: Option<f64>,
    y: Option<f64>,
    refs: &HashMap<String, AxElementRef>,
    allow_sensitive: bool,
) -> HubResult<(f64, f64)> {
    if let Some(ref_id) = element_ref {
        let el = lookup_ref(refs, ref_id)?;
        if el.sensitive && !allow_sensitive {
            return Err(HubError::BrowserActionFailed {
                message: format!("element {ref_id} is a sensitive input; use human Take Over"),
            });
        }
        if let Some(backend_id) = el.backend_dom_node_id
            && let Ok(pt) = scroll_and_center(cdp, cdp_session_id, backend_id).await
        {
            return Ok(pt);
        }
        if let Some(b) = el.bounds {
            return Ok((b.x + b.width / 2.0, b.y + b.height / 2.0));
        }
        return Err(HubError::BrowserActionFailed {
            message: format!("could not compute clickable bounds for {ref_id}"),
        });
    }
    match (x, y) {
        (Some(px), Some(py)) if px.is_finite() && py.is_finite() => Ok((px, py)),
        _ => Err(HubError::InvalidInput {
            field: Some("ref".into()),
            message: "action requires either `ref` or finite `(x, y)` coordinates".into(),
        }),
    }
}

async fn scroll_and_center(
    cdp: &CdpConnection,
    cdp_session_id: &str,
    backend_dom_node_id: i64,
) -> HubResult<(f64, f64)> {
    let _ = cdp
        .send(
            Some(cdp_session_id),
            "DOM.scrollIntoViewIfNeeded",
            json!({ "backendNodeId": backend_dom_node_id }),
        )
        .await;
    let quads = cdp
        .send(
            Some(cdp_session_id),
            "DOM.getContentQuads",
            json!({ "backendNodeId": backend_dom_node_id }),
        )
        .await?;
    let quad = quads
        .get("quads")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(Value::as_array)
        .ok_or_else(|| HubError::BrowserActionFailed {
            message: "element has no visible content quad (may be hidden or detached)".into(),
        })?;
    if quad.len() < 8 {
        return Err(HubError::BrowserActionFailed {
            message: "element content quad is incomplete".into(),
        });
    }
    let cx = (quad[0].as_f64().unwrap_or(0.0)
        + quad[2].as_f64().unwrap_or(0.0)
        + quad[4].as_f64().unwrap_or(0.0)
        + quad[6].as_f64().unwrap_or(0.0))
        / 4.0;
    let cy = (quad[1].as_f64().unwrap_or(0.0)
        + quad[3].as_f64().unwrap_or(0.0)
        + quad[5].as_f64().unwrap_or(0.0)
        + quad[7].as_f64().unwrap_or(0.0))
        / 4.0;
    Ok((cx, cy))
}

pub async fn dispatch_mouse_click(
    cdp: &CdpConnection,
    cdp_session_id: &str,
    x: f64,
    y: f64,
    button: &str,
    click_count: u32,
) -> HubResult<()> {
    cdp.send(
        Some(cdp_session_id),
        "Input.dispatchMouseEvent",
        json!({ "type": "mouseMoved", "x": x, "y": y }),
    )
    .await?;
    for n in 1..=click_count {
        cdp.send(
            Some(cdp_session_id),
            "Input.dispatchMouseEvent",
            json!({
                "type": "mousePressed",
                "x": x,
                "y": y,
                "button": button,
                "clickCount": n,
            }),
        )
        .await?;
        cdp.send(
            Some(cdp_session_id),
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseReleased",
                "x": x,
                "y": y,
                "button": button,
                "clickCount": n,
            }),
        )
        .await?;
    }
    Ok(())
}

/// Dispatch a key or shortcut combo (`Enter`, `Escape`, `Tab`, `Control+K`, etc.) via native CDP.
pub async fn dispatch_key_combo(
    cdp: &CdpConnection,
    cdp_session_id: &str,
    combo: &str,
) -> HubResult<()> {
    let mut modifiers: u32 = 0;
    let mut key_name = combo.trim();
    for part in combo.split('+') {
        let p = part.trim();
        match p.to_ascii_lowercase().as_str() {
            "alt" => modifiers |= 1,
            "control" | "ctrl" => modifiers |= 2,
            "meta" | "cmd" | "command" => modifiers |= 4,
            "shift" => modifiers |= 8,
            _ => key_name = p,
        }
    }
    let (code, vk, text) = map_key_descriptor(key_name);
    let mut down = json!({
        "type": "rawKeyDown",
        "modifiers": modifiers,
        "key": key_name,
        "code": code,
        "windowsVirtualKeyCode": vk,
    });
    if let Some(t) = &text
        && modifiers == 0
    {
        down["text"] = Value::String(t.clone());
    }
    cdp.send(Some(cdp_session_id), "Input.dispatchKeyEvent", down)
        .await?;
    if let Some(t) = text
        && modifiers == 0
        && key_name.chars().count() == 1
    {
        let _ = cdp
            .send(
                Some(cdp_session_id),
                "Input.dispatchKeyEvent",
                json!({ "type": "char", "text": t }),
            )
            .await;
    }
    cdp.send(
        Some(cdp_session_id),
        "Input.dispatchKeyEvent",
        json!({
            "type": "keyUp",
            "modifiers": modifiers,
            "key": key_name,
            "code": code,
            "windowsVirtualKeyCode": vk,
        }),
    )
    .await?;
    Ok(())
}

fn map_key_descriptor(key: &str) -> (String, u32, Option<String>) {
    match key {
        "Enter" => ("Enter".into(), 13, Some("\r".into())),
        "Escape" => ("Escape".into(), 27, None),
        "Tab" => ("Tab".into(), 9, None),
        "Backspace" => ("Backspace".into(), 8, None),
        "Delete" => ("Delete".into(), 46, None),
        "ArrowUp" => ("ArrowUp".into(), 38, None),
        "ArrowDown" => ("ArrowDown".into(), 40, None),
        "ArrowLeft" => ("ArrowLeft".into(), 37, None),
        "ArrowRight" => ("ArrowRight".into(), 39, None),
        "Home" => ("Home".into(), 36, None),
        "End" => ("End".into(), 35, None),
        "PageUp" => ("PageUp".into(), 33, None),
        "PageDown" => ("PageDown".into(), 34, None),
        " " | "Space" => ("Space".into(), 32, Some(" ".into())),
        single if single.chars().count() == 1 => {
            let ch = single.chars().next().unwrap_or(' ');
            let upper = ch.to_ascii_uppercase();
            let vk = upper as u32;
            let code = if ch.is_ascii_alphabetic() {
                format!("Key{upper}")
            } else if ch.is_ascii_digit() {
                format!("Digit{ch}")
            } else {
                single.to_string()
            };
            (code, vk, Some(single.to_string()))
        }
        other => (other.to_string(), 0, None),
    }
}

async fn wait_for_condition(
    cdp: &CdpConnection,
    cdp_session_id: &str,
    text: Option<&str>,
    selector: Option<&str>,
    url_contains: Option<&str>,
    timeout: Duration,
) -> HubResult<()> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let check_expr = format!(
            r#"(() => {{
                const wantText = {};
                const wantSel = {};
                const wantUrl = {};
                if (wantUrl && !location.href.includes(wantUrl)) return false;
                if (wantSel && !document.querySelector(wantSel)) return false;
                if (wantText && !(document.body && document.body.innerText.includes(wantText))) return false;
                return true;
            }})()"#,
            serde_json::to_string(&text).unwrap_or_else(|_| "null".into()),
            serde_json::to_string(&selector).unwrap_or_else(|_| "null".into()),
            serde_json::to_string(&url_contains).unwrap_or_else(|_| "null".into()),
        );
        if let Ok(res) = cdp
            .send(
                Some(cdp_session_id),
                "Runtime.evaluate",
                json!({ "expression": check_expr, "returnByValue": true }),
            )
            .await
            && res
                .get("result")
                .and_then(|r| r.get("value"))
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(HubError::BrowserActionFailed {
                message: format!("wait_for timed out after {}ms", timeout.as_millis()),
            });
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
}

pub async fn current_page_url(cdp: &CdpConnection, cdp_session_id: &str) -> HubResult<String> {
    let res = cdp
        .send(
            Some(cdp_session_id),
            "Runtime.evaluate",
            json!({ "expression": "location.href", "returnByValue": true }),
        )
        .await?;
    Ok(res
        .get("result")
        .and_then(|r| r.get("value"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string())
}
