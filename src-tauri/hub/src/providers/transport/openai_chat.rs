//! OpenAI Chat Completions SSE (`POST /chat/completions`).

use serde_json::{Value, json};

use super::{
    ModelRequest, ModelStreamEvent, TokenUsage, TransportConfig, apply_auth, base_url,
    map_status_error, map_transport_error, parse_json, read_sse_stream,
};
use crate::error::{HubError, HubResult};

pub async fn stream(
    client: &reqwest::Client,
    config: &TransportConfig,
    request: &ModelRequest,
    sink: &mut (dyn FnMut(ModelStreamEvent) + Send),
) -> HubResult<TokenUsage> {
    let url = format!("{}/chat/completions", base_url(config));
    let mut messages: Vec<Value> = Vec::new();
    if let Some(system) = request.system.as_deref().filter(|s| !s.is_empty()) {
        messages.push(json!({ "role": "system", "content": system }));
    }
    for message in &request.messages {
        messages.push(json!({ "role": message.role, "content": message.content }));
    }
    let mut body = json!({
        "model": request.model,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if let Some(max) = request.max_output_tokens {
        body["max_tokens"] = json!(max);
    }
    if let Some(temperature) = request.temperature {
        body["temperature"] = json!(temperature);
    }
    if let Some(effort) = request
        .reasoning_effort
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        body["reasoning_effort"] = json!(effort);
    }
    if !request.tools.is_empty() {
        body["tools"] = json!(request.tools);
    }

    let builder = apply_auth(client.post(&url), config)
        .header("Accept", "text/event-stream")
        .json(&body);
    let mut response = builder.send().await.map_err(map_transport_error)?;
    if matches!(response.status().as_u16(), 400 | 422)
        && body
            .as_object()
            .is_some_and(|obj| obj.contains_key("stream_options"))
    {
        // Some OpenAI-compatible gateways reject `stream_options`; retry once without it.
        if let Some(obj) = body.as_object_mut() {
            obj.remove("stream_options");
        }
        response = apply_auth(client.post(&url), config)
            .header("Accept", "text/event-stream")
            .json(&body)
            .send()
            .await
            .map_err(map_transport_error)?;
    }
    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        return Err(map_status_error(&config.provider_id, status, &text));
    }

    let mut usage = TokenUsage::default();
    let mut stop_reason: Option<String> = None;

    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if content_type.contains("application/json") {
        let raw = response.text().await.unwrap_or_default();
        if let Some(value) = parse_json(&raw) {
            if let Some(error) = value.get("error") {
                let message = error["message"]
                    .as_str()
                    .unwrap_or("upstream provider error")
                    .chars()
                    .take(200)
                    .collect::<String>();
                return Err(HubError::ProviderUpstreamFailed { message });
            }
            if let Some(top_usage) = value.get("usage").filter(|v| !v.is_null()) {
                let prompt = top_usage["prompt_tokens"].as_i64().unwrap_or(0);
                let cached = top_usage["prompt_tokens_details"]["cached_tokens"]
                    .as_i64()
                    .unwrap_or(0)
                    .min(prompt);
                usage.input_tokens = (prompt - cached).max(0);
                usage.cached_tokens = cached;
                usage.output_tokens = top_usage["completion_tokens"].as_i64().unwrap_or(0);
                usage.thinking_tokens = top_usage["completion_tokens_details"]["reasoning_tokens"]
                    .as_i64()
                    .unwrap_or(0);
            }
            if let Some(choice) = value["choices"].get(0) {
                if let Some(text) = choice["message"]["content"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                {
                    sink(ModelStreamEvent::TextDelta {
                        text: text.to_string(),
                    });
                }
                if let Some(reason) = choice["finish_reason"].as_str() {
                    stop_reason = Some(reason.to_string());
                }
            }
        }
        sink(ModelStreamEvent::Done {
            stop_reason: stop_reason.clone(),
        });
        return Ok(usage);
    }

    read_sse_stream(&mut response, |event| {
        let data = event.data.trim();
        if data.is_empty() {
            return Ok(true);
        }
        if data == "[DONE]" {
            return Ok(false);
        }
        let Some(value) = parse_json(data) else {
            return Ok(true);
        };
        if let Some(error) = value.get("error") {
            let message = error["message"]
                .as_str()
                .unwrap_or("upstream provider error")
                .chars()
                .take(200)
                .collect::<String>();
            return Err(HubError::ProviderUpstreamFailed { message });
        }
        if let Some(top_usage) = value.get("usage").filter(|v| !v.is_null()) {
            let prompt = top_usage["prompt_tokens"].as_i64().unwrap_or(0);
            let cached = top_usage["prompt_tokens_details"]["cached_tokens"]
                .as_i64()
                .unwrap_or(0)
                .min(prompt);
            usage.input_tokens = (prompt - cached).max(0);
            usage.cached_tokens = cached;
            usage.output_tokens = top_usage["completion_tokens"].as_i64().unwrap_or(0);
            usage.thinking_tokens = top_usage["completion_tokens_details"]["reasoning_tokens"]
                .as_i64()
                .unwrap_or(0);
            // OpenRouter reports `usage.cost` as the total request cost in USD.
            usage.cost_micro_usd = top_usage.get("cost").and_then(|cost| {
                let amount = match cost {
                    serde_json::Value::Number(number) => number.as_f64()?,
                    serde_json::Value::String(text) => text.trim().parse::<f64>().ok()?,
                    _ => return None,
                };
                if !amount.is_finite() || amount < 0.0 {
                    return None;
                }
                Some((amount * 1_000_000.0).round() as i64)
            });
        }
        if let Some(choice) = value["choices"].get(0) {
            if let Some(delta) = choice.get("delta") {
                if let Some(text) = delta["content"].as_str().filter(|s| !s.is_empty()) {
                    sink(ModelStreamEvent::TextDelta {
                        text: text.to_string(),
                    });
                }
                let thinking = delta["reasoning_content"]
                    .as_str()
                    .or_else(|| delta["reasoning"].as_str());
                if let Some(text) = thinking.filter(|s| !s.is_empty()) {
                    sink(ModelStreamEvent::ThinkingDelta {
                        text: text.to_string(),
                    });
                }
                if let Some(tool_calls) = delta["tool_calls"].as_array() {
                    for tool_call in tool_calls {
                        sink(ModelStreamEvent::ToolCallDelta {
                            index: tool_call["index"].as_u64().unwrap_or(0) as usize,
                            id: tool_call["id"].as_str().map(str::to_string),
                            name: tool_call["function"]["name"].as_str().map(str::to_string),
                            arguments: tool_call["function"]["arguments"]
                                .as_str()
                                .map(str::to_string),
                        });
                    }
                }
            }
            if let Some(reason) = choice["finish_reason"].as_str() {
                stop_reason = Some(reason.to_string());
            }
        }
        Ok(true)
    })
    .await?;

    sink(ModelStreamEvent::Done {
        stop_reason: stop_reason.clone(),
    });
    Ok(usage)
}
