//! Gemini (`v1beta` `streamGenerateContent?alt=sse`) with thought signatures.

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
    let url = format!(
        "{}/models/{}:streamGenerateContent?alt=sse",
        base_url(config),
        request.model
    );
    let contents: Vec<Value> = request
        .messages
        .iter()
        .map(|message| {
            let role = if message.role == "assistant" {
                "model"
            } else {
                "user"
            };
            json!({
                "role": role,
                "parts": [{ "text": message.content }],
            })
        })
        .collect();
    let mut body = json!({
        "contents": contents,
        "generationConfig": {},
    });
    if let Some(system) = request.system.as_deref().filter(|s| !s.is_empty()) {
        body["systemInstruction"] = json!({ "parts": [{ "text": system }] });
    }
    if let Some(max) = request.max_output_tokens {
        body["generationConfig"]["maxOutputTokens"] = json!(max);
    }
    if let Some(temperature) = request.temperature {
        body["generationConfig"]["temperature"] = json!(temperature);
    }
    if let Some(budget) = thinking_budget(request.reasoning_effort.as_deref()) {
        body["generationConfig"]["thinkingConfig"] = json!({
            "includeThoughts": true,
            "thinkingBudget": budget,
        });
    }

    let builder = apply_auth(client.post(&url), config)
        .header("Accept", "text/event-stream")
        .json(&body);
    let mut response = builder.send().await.map_err(map_transport_error)?;
    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        return Err(map_status_error(&config.provider_id, status, &text));
    }

    let mut usage = TokenUsage::default();
    let mut stop_reason: Option<String> = None;

    read_sse_stream(&mut response, |event| {
        let data = event.data.trim();
        if data.is_empty() {
            return Ok(true);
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
        if let Some(candidate) = value["candidates"].get(0) {
            if let Some(parts) = candidate["content"]["parts"].as_array() {
                for (index, part) in parts.iter().enumerate() {
                    if let Some(signature) = part["thoughtSignature"]
                        .as_str()
                        .or_else(|| part["thought_signature"].as_str())
                    {
                        sink(ModelStreamEvent::ThoughtSignature {
                            signature: signature.to_string(),
                        });
                    }
                    if let Some(text) = part["text"].as_str().filter(|s| !s.is_empty()) {
                        if part["thought"].as_bool() == Some(true) {
                            sink(ModelStreamEvent::ThinkingDelta {
                                text: text.to_string(),
                            });
                        } else {
                            sink(ModelStreamEvent::TextDelta {
                                text: text.to_string(),
                            });
                        }
                    }
                    if let Some(call) = part.get("functionCall") {
                        sink(ModelStreamEvent::ToolCallDelta {
                            index,
                            id: call["id"].as_str().map(str::to_string),
                            name: call["name"].as_str().map(str::to_string),
                            arguments: call
                                .get("args")
                                .filter(|args| !args.is_null())
                                .map(Value::to_string),
                        });
                    }
                }
            }
            if let Some(reason) = candidate["finishReason"].as_str() {
                stop_reason = Some(reason.to_string());
            }
        }
        if let Some(meta) = value.get("usageMetadata").filter(|v| v.is_object()) {
            let prompt = meta["promptTokenCount"].as_i64().unwrap_or(0);
            let cached = meta["cachedContentTokenCount"]
                .as_i64()
                .unwrap_or(0)
                .min(prompt);
            usage.input_tokens = (prompt - cached).max(0);
            usage.cached_tokens = cached;
            usage.output_tokens = meta["candidatesTokenCount"].as_i64().unwrap_or(0);
            usage.thinking_tokens = meta["thoughtsTokenCount"].as_i64().unwrap_or(0);
        }
        Ok(true)
    })
    .await?;

    sink(ModelStreamEvent::Done {
        stop_reason: stop_reason.clone(),
    });
    Ok(usage)
}
