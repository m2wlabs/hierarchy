//! Live CDP screencast streaming, human takeover input forwarding, and
//! scrubbable keyframe recording (B8).
//!
//! * Drives `Page.startScreencast` (JPEG quality 76) with mandatory
//!   `Page.screencastFrameAck` backpressure so frame queues never blow up.
//! * Broadcasts [`ScreencastFrame`] to Tauri v2 `Channel` subscribers (React `<canvas>`).
//! * Forwards human mouse / wheel / keyboard input directly to CDP during Take Over.
//! * Captures low-FPS JPEG keyframes into `<sandbox>/keyframes/` (max 120 frames/session).

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::HubResult;

use super::actions::dispatch_key_combo;
use super::cdp::CdpConnection;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreencastFrame {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyframeMeta {
    pub index: usize,
    pub ts: i64,
    pub url: String,
    pub label: String,
    pub data_base64: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HumanInputEvent {
    MouseMove {
        x: f64,
        y: f64,
    },
    MouseDown {
        x: f64,
        y: f64,
        button: Option<String>,
        click_count: Option<u32>,
    },
    MouseUp {
        x: f64,
        y: f64,
        button: Option<String>,
        click_count: Option<u32>,
    },
    Wheel {
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
    },
    KeyDown {
        key: String,
        text: Option<String>,
        modifiers: Option<u32>,
    },
    KeyUp {
        key: String,
        modifiers: Option<u32>,
    },
    InsertText {
        text: String,
    },
}

pub async fn start_screencast(
    cdp: &CdpConnection,
    cdp_session_id: &str,
    max_width: u32,
    max_height: u32,
) -> HubResult<()> {
    let _ = cdp
        .send(
            Some(cdp_session_id),
            "Page.startScreencast",
            json!({
                "format": "jpeg",
                "quality": 76,
                "maxWidth": max_width,
                "maxHeight": max_height,
                "everyNthFrame": 1,
            }),
        )
        .await?;
    Ok(())
}

pub async fn stop_screencast(cdp: &CdpConnection, cdp_session_id: &str) {
    let _ = cdp
        .send(Some(cdp_session_id), "Page.stopScreencast", json!({}))
        .await;
}

pub async fn ack_screencast_frame(
    cdp: &CdpConnection,
    cdp_session_id: &str,
    frame_session_id: i64,
) {
    let _ = cdp
        .send(
            Some(cdp_session_id),
            "Page.screencastFrameAck",
            json!({ "sessionId": frame_session_id }),
        )
        .await;
}

/// Forward a live human mouse/wheel/keyboard event from the React `<canvas>` straight to CDP.
pub async fn dispatch_human_input(
    cdp: &CdpConnection,
    cdp_session_id: &str,
    event: &HumanInputEvent,
) -> HubResult<()> {
    match event {
        HumanInputEvent::MouseMove { x, y } => {
            cdp.send(
                Some(cdp_session_id),
                "Input.dispatchMouseEvent",
                json!({ "type": "mouseMoved", "x": x, "y": y }),
            )
            .await?;
        }
        HumanInputEvent::MouseDown {
            x,
            y,
            button,
            click_count,
        } => {
            cdp.send(
                Some(cdp_session_id),
                "Input.dispatchMouseEvent",
                json!({
                    "type": "mousePressed",
                    "x": x,
                    "y": y,
                    "button": button.as_deref().unwrap_or("left"),
                    "clickCount": click_count.unwrap_or(1),
                }),
            )
            .await?;
        }
        HumanInputEvent::MouseUp {
            x,
            y,
            button,
            click_count,
        } => {
            cdp.send(
                Some(cdp_session_id),
                "Input.dispatchMouseEvent",
                json!({
                    "type": "mouseReleased",
                    "x": x,
                    "y": y,
                    "button": button.as_deref().unwrap_or("left"),
                    "clickCount": click_count.unwrap_or(1),
                }),
            )
            .await?;
        }
        HumanInputEvent::Wheel {
            x,
            y,
            delta_x,
            delta_y,
        } => {
            cdp.send(
                Some(cdp_session_id),
                "Input.dispatchMouseEvent",
                json!({
                    "type": "mouseWheel",
                    "x": x,
                    "y": y,
                    "deltaX": delta_x,
                    "deltaY": delta_y,
                }),
            )
            .await?;
        }
        HumanInputEvent::KeyDown {
            key,
            text,
            modifiers,
        } => {
            if let Some(t) = text
                && t.chars().count() == 1
                && modifiers.unwrap_or(0) == 0
            {
                cdp.send(
                    Some(cdp_session_id),
                    "Input.insertText",
                    json!({ "text": t }),
                )
                .await?;
            } else {
                dispatch_key_combo(cdp, cdp_session_id, key).await?;
            }
        }
        HumanInputEvent::KeyUp { key, modifiers } => {
            let _ = cdp
                .send(
                    Some(cdp_session_id),
                    "Input.dispatchKeyEvent",
                    json!({
                        "type": "keyUp",
                        "key": key,
                        "modifiers": modifiers.unwrap_or(0),
                    }),
                )
                .await;
        }
        HumanInputEvent::InsertText { text } => {
            cdp.send(
                Some(cdp_session_id),
                "Input.insertText",
                json!({ "text": text }),
            )
            .await?;
        }
    }
    Ok(())
}

/// Capture a lightweight JPEG keyframe from the current CDP viewport.
pub async fn capture_jpeg_keyframe(
    cdp: &CdpConnection,
    cdp_session_id: &str,
) -> Option<(Vec<u8>, String)> {
    let shot = cdp
        .send(
            Some(cdp_session_id),
            "Page.captureScreenshot",
            json!({ "format": "jpeg", "quality": 65 }),
        )
        .await
        .ok()?;
    let b64 = shot.get("data")?.as_str()?.to_string();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&b64)
        .ok()?;
    Some((bytes, b64))
}
