//! OpenAI Responses API SSE (`POST /responses`).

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
    let url = format!("{}/responses", base_url(config));
    let mut input: Vec<Value> = Vec::new();
    if let Some(system) = request.system.as_deref().filter(|s| !s.is_empty()) {
        input.push(json!({ "role": "system", "content": system }));
    }
    for message in &request.messages {
        input.push(json!({ "role": message.role, "content": message.content }));
    }
    let mut body = json!({
        "model": request.model,
        "input": input,
        "stream": true,
    });
    if let Some(max) = request.max_output_tokens {
        body["max_output_tokens"] = json!(max);
    }
    if let Some(temperature) = request.temperature {
        body["temperature"] = json!(temperature);
    }
    if let Some(effort) = request
        .reasoning_effort
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        body["reasoning"] = json!({ "effort": effort });
    }
    if let Some(previous) = request
        .previous_response_id
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        body["previous_response_id"] = json!(previous);
    }
    if let Some(key) = request
        .prompt_cache_key
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        body["prompt_cache_key"] = json!(key);
    }
    if !request.tools.is_empty() {
        body["tools"] = json!(request.tools);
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
        let Some(value) = parse_json(&event.data) else {
            return Ok(true);
        };
        let kind = value["type"]
            .as_str()
            .or(event.event.as_deref())
            .unwrap_or_default();
        match kind {
            "response.output_text.delta" => {
                if let Some(text) = value["delta"].as_str().filter(|s| !s.is_empty()) {
                    sink(ModelStreamEvent::TextDelta {
                        text: text.to_string(),
                    });
                }
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                if let Some(text) = value["delta"].as_str().filter(|s| !s.is_empty()) {
                    sink(ModelStreamEvent::ThinkingDelta {
                        text: text.to_string(),
                    });
                }
            }
            "response.output_item.added" | "response.output_item.done" => {
                let item = &value["item"];
                if item["type"] == "function_call" {
                    sink(ModelStreamEvent::ToolCallDelta {
                        index: value["output_index"].as_u64().unwrap_or(0) as usize,
                        id: item["call_id"]
                            .as_str()
                            .or_else(|| item["id"].as_str())
                            .map(str::to_string),
                        name: item["name"].as_str().map(str::to_string),
                        arguments: item["arguments"].as_str().map(str::to_string),
                    });
                }
            }
            "response.function_call_arguments.delta" => {
                if let Some(delta) = value["delta"].as_str().filter(|s| !s.is_empty()) {
                    sink(ModelStreamEvent::ToolCallDelta {
                        index: value["output_index"].as_u64().unwrap_or(0) as usize,
                        id: None,
                        name: None,
                        arguments: Some(delta.to_string()),
                    });
                }
            }
            "response.completed" | "response.incomplete" => {
                let response_value = &value["response"];
                if let Some(status) = response_value["status"].as_str() {
                    stop_reason = Some(status.to_string());
                }
                let response_usage = &response_value["usage"];
                if !response_usage.is_null() {
                    let input = response_usage["input_tokens"].as_i64().unwrap_or(0);
                    let cached = response_usage["input_tokens_details"]["cached_tokens"]
                        .as_i64()
                        .unwrap_or(0)
                        .min(input);
                    usage.input_tokens = (input - cached).max(0);
                    usage.cached_tokens = cached;
                    usage.output_tokens = response_usage["output_tokens"].as_i64().unwrap_or(0);
                    usage.thinking_tokens =
                        response_usage["output_tokens_details"]["reasoning_tokens"]
                            .as_i64()
                            .unwrap_or(0);
                }
            }
            "response.failed" | "error" => {
                let message = value["response"]["error"]["message"]
                    .as_str()
                    .or_else(|| value["error"]["message"].as_str())
                    .or_else(|| value["message"].as_str())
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
