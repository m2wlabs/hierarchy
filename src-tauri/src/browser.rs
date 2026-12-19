//! Human In-App Browser native child webview (`inapp-browser`), ported from Aurer Studio (B2).
//!
//! Runs strictly outside `"main"` capability scope (see `capabilities/default.json` narrowed to
//! `"webviews": ["main"]`), so untrusted external web pages can NEVER invoke Hierarchy Hub commands.

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Url, Webview, WebviewUrl, Window,
    webview::{PageLoadEvent, WebviewBuilder},
};

pub const INAPP_BROWSER_LABEL: &str = "inapp-browser";
pub const INAPP_BROWSER_LOAD_EVENT: &str = "inapp-browser://load";
const MAIN_LABEL: &str = "main";

#[derive(Clone, Serialize)]
struct BrowserLoadPayload {
    url: String,
    loading: bool,
}

fn require_main_webview(webview: &Webview) -> Result<(), String> {
    if webview.label() != MAIN_LABEL {
        return Err("Only the main Hierarchy webview may control the in-app browser.".into());
    }
    Ok(())
}

fn parse_http_url(raw: &str) -> Result<Url, String> {
    let parsed = Url::parse(raw.trim()).map_err(|err| format!("Invalid URL \"{raw}\": {err}"))?;
    match parsed.scheme() {
        "http" | "https" => Ok(parsed),
        scheme => Err(format!("Unsupported URL scheme \"{scheme}\"")),
    }
}

pub(crate) fn sanitize_bounds(x: f64, y: f64, width: f64, height: f64) -> (f64, f64, f64, f64) {
    let safe_x = if x.is_finite() { x.max(0.0) } else { 0.0 };
    let safe_y = if y.is_finite() { y.max(0.0) } else { 0.0 };
    let safe_w = if width.is_finite() {
        width.max(1.0)
    } else {
        1.0
    };
    let safe_h = if height.is_finite() {
        height.max(1.0)
    } else {
        1.0
    };
    (safe_x, safe_y, safe_w, safe_h)
}

/// Opens or navigates the embedded native child webview.
///
/// Must stay `async`: synchronous Tauri commands run on the main UI thread, where
/// `Window::add_child` deadlocks waiting on a main-thread channel reply on Windows WebView2.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn inapp_browser_open(
    app: AppHandle,
    webview: Webview,
    window: Window,
    url: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    visible: Option<bool>,
) -> Result<(), String> {
    require_main_webview(&webview)?;
    let parsed = parse_http_url(&url)?;
    let (x, y, width, height) = sanitize_bounds(x, y, width, height);
    let show = visible.unwrap_or(true);

    if let Some(existing) = app.get_webview(INAPP_BROWSER_LABEL) {
        existing
            .set_position(LogicalPosition::new(x, y))
            .map_err(|err| err.to_string())?;
        existing
            .set_size(LogicalSize::new(width, height))
            .map_err(|err| err.to_string())?;
        existing.navigate(parsed).map_err(|err| err.to_string())?;
        if show {
            existing.show().map_err(|err| err.to_string())?;
        } else {
            existing.hide().map_err(|err| err.to_string())?;
        }
        return Ok(());
    }

    let emit_handle = app.clone();
    let builder = WebviewBuilder::new(INAPP_BROWSER_LABEL, WebviewUrl::External(parsed))
        .on_navigation(|target| {
            matches!(target.scheme(), "http" | "https") || target.as_str() == "about:blank"
        })
        .on_page_load(move |_webview, payload| {
            let loading = matches!(payload.event(), PageLoadEvent::Started);
            let loaded_url = payload.url();
            let safe_url = if matches!(loaded_url.scheme(), "http" | "https") {
                loaded_url.to_string()
            } else {
                String::new()
            };
            if safe_url.is_empty() && loading {
                return;
            }
            let _ = emit_handle.emit_to(
                MAIN_LABEL,
                INAPP_BROWSER_LOAD_EVENT,
                BrowserLoadPayload {
                    url: safe_url,
                    loading,
                },
            );
        });

    let child = window
        .add_child(
            builder,
            LogicalPosition::new(x, y),
            LogicalSize::new(width, height),
        )
        .map_err(|err| format!("Could not create browser webview: {err}"))?;

    if show {
        let _ = child.show();
    } else {
        let _ = child.hide();
    }
    Ok(())
}

#[tauri::command]
pub async fn inapp_browser_set_bounds(
    app: AppHandle,
    webview: Webview,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    require_main_webview(&webview)?;
    let Some(child) = app.get_webview(INAPP_BROWSER_LABEL) else {
        return Ok(());
    };
    let (x, y, width, height) = sanitize_bounds(x, y, width, height);
    child
        .set_position(LogicalPosition::new(x, y))
        .map_err(|err| err.to_string())?;
    child
        .set_size(LogicalSize::new(width, height))
        .map_err(|err| err.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn inapp_browser_set_visible(
    app: AppHandle,
    webview: Webview,
    visible: bool,
) -> Result<(), String> {
    require_main_webview(&webview)?;
    let Some(child) = app.get_webview(INAPP_BROWSER_LABEL) else {
        return Ok(());
    };
    if visible {
        child.show().map_err(|err| err.to_string())
    } else {
        child.hide().map_err(|err| err.to_string())
    }
}

#[tauri::command]
pub async fn inapp_browser_reload(app: AppHandle, webview: Webview) -> Result<(), String> {
    require_main_webview(&webview)?;
    let Some(child) = app.get_webview(INAPP_BROWSER_LABEL) else {
        return Ok(());
    };
    child.reload().map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn inapp_browser_close(app: AppHandle, webview: Webview) -> Result<(), String> {
    require_main_webview(&webview)?;
    let Some(child) = app.get_webview(INAPP_BROWSER_LABEL) else {
        return Ok(());
    };
    let _ = child.hide();
    child.close().map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_http_url_allows_only_http_and_https() {
        assert!(parse_http_url("https://example.com").is_ok());
        assert!(parse_http_url("http://localhost:3000").is_ok());
        assert!(parse_http_url("file:///C:/Windows/win.ini").is_err());
        assert!(parse_http_url("javascript:alert(1)").is_err());
    }

    #[test]
    fn sanitize_bounds_clamps_non_finite_and_tiny_values() {
        assert_eq!(
            sanitize_bounds(-10.0, f64::NAN, 0.0, -5.0),
            (0.0, 0.0, 1.0, 1.0)
        );
        assert_eq!(
            sanitize_bounds(12.5, 48.0, 800.0, 600.0),
            (12.5, 48.0, 800.0, 600.0)
        );
    }
}
