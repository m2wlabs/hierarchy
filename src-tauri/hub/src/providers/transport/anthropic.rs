//! Anthropic Messages API SSE (`POST /messages`) with extended thinking and
//! explicit `cache_control` breakpoints.

use serde_json::{Value, json};

use super::{
    ModelRequest, ModelStreamEvent, TokenUsage, TransportConfig, apply_auth, base_url,
    map_status_error, map_transport_error, parse_json, read_sse_stream,
};
use crate::error::{HubError, HubResult};

fn thinking_budget(effort: Option<&str>) -> Option<i64> {
    match effort {
        Some("low") => Some(1024),
        Some("medium") => Some(4096),
        Some("high") | Some("max") => Some(8192),
        _ => None,
    }
}

pub async fn stream(
    client: &reqwest::Client,
    config: &TransportConfig,
    request: &ModelRequest,
    sink: &mut (dyn FnMut(ModelStreamEvent) + Send),
) -> HubResult<TokenUsage> {
    let url = format!("{}/messages", base_url(config));
    let messages: Vec<Value> = request
        .messages
        .iter()
        .map(|message| {
            let role = if message.role == "assistant" {
                "assistant"
            } else {
                "user"
            };
            json!({ "role": role, "content": message.content })
        })
        .collect();

    let budget = thinking_budget(request.reasoning_effort.as_deref());
    let mut max_tokens = request.max_output_tokens.unwrap_or(4096);
    if let Some(budget) = budget {
        max_tokens = max_tokens.max(budget + 1024);
    }
    let mut body = json!({
        "model": request.model,
        "max_tokens": max_tokens,
        "messages": messages,
        "stream": true,
    });
    if let Some(system) = request.system.as_deref().filter(|s| !s.is_empty()) {
        body["system"] = json!([{
            "type": "text",
            "text": system,
            "cache_control": { "type": "ephemeral" },
        }]);
    }
    if let Some(temperature) = request.temperature {
        body["temperature"] = json!(temperature);
    }
    if let Some(budget) = budget {
        body["thinking"] = json!({ "type": "enabled", "budget_tokens": budget });
    }
    if !request.tools.is_empty() {
        body["tools"] = json!(request.tools);
    }

    let mut builder = apply_auth(client.post(&url), config)
        .header("Accept", "text/event-stream")
        .json(&body);
    if request.system.is_some() {
        builder = builder.header("anthropic-beta", "prompt-caching-2024-07-31");
    }
    let mut response = builder.send().await.map_err(map_transport_error)?;
    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        return Err(map_status_error(&config.provider_id, status, &text));
    }

    let mut usage = TokenUsage::default();
    let mut stop_reason: Option<String> = None;

    read_sse_stream(&mut response, |event| {
        if event.data.trim().is_empty() {
            return Ok(true);
        }
        let Some(value) = parse_json(&event.data) else {
            return Ok(true);
        };
        let kind = value["type"]
            .as_str()
            .or(event.event.as_deref())
            .unwrap_or_default();
        match kind {
            "message_start" => {
                let message_usage = &value["message"]["usage"];
                let cached = message_usage["cache_read_input_tokens"]
                    .as_i64()
                    .unwrap_or(0);
                usage.input_tokens = message_usage["input_tokens"].as_i64().unwrap_or(0);
                usage.cached_tokens = cached;
                usage.cache_write_tokens = message_usage["cache_creation_input_tokens"]
                    .as_i64()
                    .unwrap_or(0);
            }
            "content_block_start" => {
                let block = &value["content_block"];
                if block["type"] == "tool_use" {
                    sink(ModelStreamEvent::ToolCallDelta {
                        index: value["index"].as_u64().unwrap_or(0) as usize,
                        id: block["id"].as_str().map(str::to_string),
                        name: block["name"].as_str().map(str::to_string),
                        arguments: block["input"].as_str().map(str::to_string),
                    });
                }
            }
            "content_block_delta" => {
                let delta = &value["delta"];
                match delta["type"].as_str().unwrap_or_default() {
                    "text_delta" => {
                        if let Some(text) = delta["text"].as_str().filter(|s| !s.is_empty()) {
                            sink(ModelStreamEvent::TextDelta {
                                text: text.to_string(),
                            });
                        }
                    }
                    "thinking_delta" => {
                        if let Some(text) = delta["thinking"].as_str().filter(|s| !s.is_empty()) {
                            sink(ModelStreamEvent::ThinkingDelta {
                                text: text.to_string(),
                            });
                        }
                    }
                    "signature_delta" => {
                        if let Some(signature) = delta["signature"].as_str() {
                            sink(ModelStreamEvent::ThoughtSignature {
                                signature: signature.to_string(),
                            });
                        }
                    }
                    "input_json_delta" => {
                        if let Some(partial) = delta["partial_json"].as_str() {
                            sink(ModelStreamEvent::ToolCallDelta {
                                index: value["index"].as_u64().unwrap_or(0) as usize,
                                id: None,
                                name: None,
                                arguments: Some(partial.to_string()),
                            });
                        }
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(reason) = value["delta"]["stop_reason"].as_str() {
                    stop_reason = Some(reason.to_string());
                }
                if let Some(output) = value["usage"]["output_tokens"].as_i64() {
                    usage.output_tokens = output;
                }
                if let Some(input) = value["usage"]["input_tokens"].as_i64() {
                    usage.input_tokens = input;
                }
                if let Some(cached) = value["usage"]["cache_read_input_tokens"].as_i64() {
                    usage.cached_tokens = cached;
                }
            }
            "message_stop" => {
                return Ok(false);
            }
            "error" => {
                let message = value["error"]["message"]
                    .as_str()
                    .unwrap_or("upstream provider error")
                    .chars()
                    .take(200)
                    .collect::<String>();
                return Err(HubError::ProviderUpstreamFailed { message });
            }
            _ => {}
        }
        Ok(true)
    })
    .await?;

    sink(ModelStreamEvent::Done {
        stop_reason: stop_reason.clone(),
    });
    Ok(usage)
}
