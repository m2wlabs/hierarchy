//! Unified model transport: four canonical SSE wire protocols normalized into
//! [`ModelStreamEvent`] and [`TokenUsage`].

pub mod anthropic;
pub mod gemini;
pub mod openai_chat;
pub mod openai_responses;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::auth::RequestAuth;
use super::catalog::ProviderProtocol;
use crate::error::{HubError, HubResult};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelRequest {
    pub model: String,
    #[serde(default)]
    pub system: Option<String>,
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub max_output_tokens: Option<i64>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub previous_response_id: Option<String>,
    #[serde(default)]
    pub prompt_cache_key: Option<String>,
    #[serde(default)]
    pub tools: Vec<Value>,
}

/// Normalized token usage. `input_tokens` is uncached input; `cached_tokens`
/// is cache read; `output_tokens` includes thinking tokens.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsage {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cached_tokens: i64,
    pub cache_write_tokens: i64,
    pub thinking_tokens: i64,
    /// Explicit USD-cost reported by gateways such as OpenRouter, in micro-USD.
    pub cost_micro_usd: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModelStreamEvent {
    TextDelta {
        text: String,
    },
    ThinkingDelta {
        text: String,
    },
    ToolCallDelta {
        index: usize,
        id: Option<String>,
        name: Option<String>,
        arguments: Option<String>,
    },
    ThoughtSignature {
        signature: String,
    },
    Done {
        stop_reason: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub struct TransportConfig {
    pub provider_id: String,
    pub protocol: ProviderProtocol,
    pub base_url: String,
    pub auth: RequestAuth,
    pub headers: BTreeMap<String, String>,
}

/// Dispatch a streaming request to the protocol module.
pub async fn stream_chat(
    client: &reqwest::Client,
    config: &TransportConfig,
    request: &ModelRequest,
    sink: &mut (dyn FnMut(ModelStreamEvent) + Send),
) -> HubResult<TokenUsage> {
    match config.protocol {
        ProviderProtocol::OpenAiChat => openai_chat::stream(client, config, request, sink).await,
        ProviderProtocol::OpenAiResponses => {
            openai_responses::stream(client, config, request, sink).await
        }
        ProviderProtocol::AnthropicMessages => {
            anthropic::stream(client, config, request, sink).await
        }
        ProviderProtocol::GeminiInteractions => gemini::stream(client, config, request, sink).await,
    }
}

pub(crate) fn base_url(config: &TransportConfig) -> String {
    config.base_url.trim_end_matches('/').to_string()
}

pub(crate) fn apply_auth(
    mut builder: reqwest::RequestBuilder,
    config: &TransportConfig,
) -> reqwest::RequestBuilder {
    for (name, value) in &config.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    match config.protocol {
        ProviderProtocol::AnthropicMessages => {
            if let Some(key) = &config.auth.api_key {
                builder = builder.header("x-api-key", key.as_str());
            }
            if let Some(bearer) = &config.auth.bearer {
                builder = builder.header("Authorization", format!("Bearer {bearer}"));
            }
            builder = builder.header("anthropic-version", "2023-06-01");
        }
        ProviderProtocol::GeminiInteractions => {
            if let Some(key) = &config.auth.api_key {
                builder = builder.header("x-goog-api-key", key.as_str());
            }
            if let Some(bearer) = &config.auth.bearer {
                builder = builder.header("Authorization", format!("Bearer {bearer}"));
            }
        }
        _ => {
            if let Some(bearer) = &config.auth.bearer {
                builder = builder.header("Authorization", format!("Bearer {bearer}"));
            } else if let Some(key) = &config.auth.api_key {
                builder = builder.header("Authorization", format!("Bearer {key}"));
            }
        }
    }
    builder
}

pub(crate) fn map_status_error(
    provider_id: &str,
    status: reqwest::StatusCode,
    body: &str,
) -> HubError {
    let code = status.as_u16();
    let mut preview: String = body.chars().take(200).collect();
    if body.chars().count() > 200 {
        preview.push('…');
    }
    let preview = preview.trim().to_string();
    let message = if preview.is_empty() {
        format!("HTTP {code}")
    } else {
        format!("HTTP {code}: {preview}")
    };
    match code {
        401 | 403 => HubError::ProviderAuthExpired {
            provider_id: provider_id.to_string(),
        },
        400 | 404 | 422 => HubError::ProviderRequestInvalid { message },
        429 => HubError::ProviderRateLimited { message },
        _ => HubError::ProviderUpstreamFailed { message },
    }
}

pub(crate) fn map_transport_error(err: reqwest::Error) -> HubError {
    if err.is_timeout() {
        return HubError::ProviderUpstreamFailed {
            message: "request timed out".into(),
        };
    }
    if err.is_connect() {
        return HubError::ProviderUpstreamFailed {
            message: "connection failed".into(),
        };
    }
    HubError::ProviderUpstreamFailed {
        message: "network request failed".into(),
    }
}

pub(crate) async fn read_sse_stream(
    response: &mut reqwest::Response,
    mut on_event: impl FnMut(SseEvent) -> HubResult<bool>,
) -> HubResult<()> {
    let mut parser = SseParser::default();
    while let Some(chunk) = response.chunk().await.map_err(map_transport_error)? {
        let text = String::from_utf8_lossy(&chunk);
        for event in parser.push(&text) {
            if !on_event(event)? {
                return Ok(());
            }
        }
    }
    for event in parser.finish() {
        if !on_event(event)? {
            return Ok(());
        }
    }
    Ok(())
}

/// Minimal Server-Sent Events parser.
#[derive(Debug, Default)]
pub struct SseParser {
    buffer: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

impl SseParser {
    fn parse_block(block: &str) -> Option<SseEvent> {
        let mut event = None;
        let mut data_lines: Vec<&str> = Vec::new();
        for line in block.lines() {
            if line.is_empty() || line.starts_with(':') {
                continue;
            }
            let (field, value) = match line.split_once(':') {
                Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
                None => (line, ""),
            };
            match field {
                "event" => event = Some(value.to_string()),
                "data" => data_lines.push(value),
                _ => {}
            }
        }
        if data_lines.is_empty() && event.is_none() {
            return None;
        }
        Some(SseEvent {
            event,
            data: data_lines.join("\n"),
        })
    }

    pub fn push(&mut self, chunk: &str) -> Vec<SseEvent> {
        self.buffer.push_str(chunk);
        if self.buffer.contains('\r') {
            self.buffer = self.buffer.replace("\r\n", "\n").replace('\r', "\n");
        }
        let mut events = Vec::new();
        while let Some(index) = self.buffer.find("\n\n") {
            let block = self.buffer[..index].to_string();
            self.buffer.drain(..index + 2);
            if let Some(event) = Self::parse_block(&block) {
                events.push(event);
            }
        }
        events
    }

    pub fn finish(&mut self) -> Vec<SseEvent> {
        let remaining = std::mem::take(&mut self.buffer);
        Self::parse_block(&remaining).into_iter().collect()
    }
}

pub(crate) fn parse_json(data: &str) -> Option<Value> {
    serde_json::from_str(data.trim()).ok()
}

/// Convert a USD-per-token price string/number to micro-USD per million tokens.
pub(crate) fn usd_per_token_to_micro_usd_per_mtok(value: &Value) -> Option<i64> {
    let amount = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    if !amount.is_finite() || amount < 0.0 {
        return None;
    }
    let converted = (amount * 1_000_000_000_000.0).round();
    if !converted.is_finite() || converted > i64::MAX as f64 {
        return None;
    }
    Some(converted as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_parser_splits_events_and_multiline_data() {
        let mut parser = SseParser::default();
        let events = parser.push(
            "event: message_start\ndata: {\"a\":1}\n\ndata: line1\ndata: line2\n\nevent: ping\n\n",
        );
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].event.as_deref(), Some("message_start"));
        assert_eq!(events[0].data, "{\"a\":1}");
        assert_eq!(events[1].event, None);
        assert_eq!(events[1].data, "line1\nline2");
        assert_eq!(events[2].event.as_deref(), Some("ping"));
        assert_eq!(events[2].data, "");
    }

    #[test]
    fn sse_parser_handles_crlf_and_split_chunks() {
        let mut parser = SseParser::default();
        assert!(parser.push("data: {\"x\":").is_empty());
        let events = parser.push("2}\r\n\r\ndata: [DONE]\r\n\r\n");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].data, "{\"x\":2}");
        assert_eq!(events[1].data, "[DONE]");
    }

    #[test]
    fn converts_openrouter_prices_to_micro_usd_per_mtok() {
        assert_eq!(
            usd_per_token_to_micro_usd_per_mtok(&serde_json::json!("0.000003")),
            Some(3_000_000)
        );
        assert_eq!(
            usd_per_token_to_micro_usd_per_mtok(&serde_json::json!(0.00000015)),
            Some(150_000)
        );
        assert_eq!(
            usd_per_token_to_micro_usd_per_mtok(&serde_json::json!("-1")),
            None
        );
    }
}
