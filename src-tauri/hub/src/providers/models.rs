//! Dynamic `/models` discovery, capability inference and connection probes.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ConnectionContext;
use super::auth::RequestAuth;
use super::catalog::{self, ProviderProtocol};
use super::transport::{
    TransportConfig, apply_auth, map_status_error, map_transport_error,
    usd_per_token_to_micro_usd_per_mtok,
};
use crate::error::HubResult;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscoveredModel {
    pub model_id: String,
    pub label: String,
    pub protocol_override: Option<String>,
    pub api_base_url_override: Option<String>,
    pub context_window: i64,
    pub max_output_tokens: i64,
    pub supports_vision: bool,
    pub supports_reasoning: bool,
    pub supports_prompt_cache: bool,
    pub reasoning_efforts: Vec<String>,
    pub input_price_micro_usd_per_mtok: Option<i64>,
    pub output_price_micro_usd_per_mtok: Option<i64>,
    pub cached_price_micro_usd_per_mtok: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct ProbeResult {
    pub ok: bool,
    pub latency_ms: i64,
    pub message: String,
}

/// Filter out non-chat models (embeddings, speech, images, moderation, ...).
pub fn is_chat_model(model_id: &str) -> bool {
    let lower = model_id.to_ascii_lowercase();
    const EXCLUDED: &[&str] = &[
        "embed",
        "tts",
        "whisper",
        "transcribe",
        "moderation",
        "dall-e",
        "sora",
        "imagen",
        "veo",
        "rerank",
        "realtime",
        "audio",
        "image",
    ];
    !EXCLUDED.iter().any(|needle| lower.contains(needle))
}

struct Inferred {
    context_window: i64,
    max_output_tokens: i64,
    vision: bool,
    reasoning: bool,
    prompt_cache: bool,
    reasoning_efforts: Vec<String>,
}

fn infer_model(model_id: &str) -> Inferred {
    let lower = model_id.to_ascii_lowercase();
    let context_window = if lower.contains("savant") {
        4_000_000
    } else if lower.contains("snap") && lower.contains("subq") {
        384_000
    } else if lower.contains("gemini") && (lower.contains("2.5") || lower.contains("1.5")) {
        1_048_576
    } else if lower.contains("claude")
        || lower.contains("o1")
        || lower.contains("o3")
        || lower.contains("o4")
    {
        200_000
    } else if lower.contains("grok") || lower.contains("kimi") || lower.contains("qwen") {
        256_000
    } else {
        128_000
    };
    let max_output_tokens = if lower.contains("gemini") {
        65_536
    } else if lower.contains("claude")
        || lower.contains("grok")
        || lower.contains("kimi")
        || lower.contains("glm")
        || lower.contains("minimax")
        || lower.contains("savant")
    {
        32_000
    } else {
        16_384
    };
    let vision = [
        "gpt-4o", "gpt-4.1", "gpt-5", "claude", "gemini", "grok", "vision", "llava", "pixtral",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
        && !lower.contains("deepseek");
    let reasoning = [
        "o1",
        "o3",
        "o4",
        "r1",
        "reason",
        "thinking",
        "savant",
        "claude-opus",
        "claude-sonnet",
        "gemini-2.5",
        "grok-4",
        "kimi-k2",
        "glm-4.6",
        "minimax-m2",
        "qwq",
    ]
    .iter()
    .any(|needle| lower.contains(needle));
    let reasoning_efforts = if reasoning {
        vec!["low".into(), "medium".into(), "high".into()]
    } else {
        Vec::new()
    };
    Inferred {
        context_window,
        max_output_tokens,
        vision,
        reasoning,
        prompt_cache: true,
        reasoning_efforts,
    }
}

fn price_pair(
    pricing: &Value,
    input_key: &str,
    output_key: &str,
    cached_key: &str,
) -> (Option<i64>, Option<i64>, Option<i64>) {
    let input = pricing
        .get(input_key)
        .and_then(usd_per_token_to_micro_usd_per_mtok);
    let output = pricing
        .get(output_key)
        .and_then(usd_per_token_to_micro_usd_per_mtok);
    let cached = pricing
        .get(cached_key)
        .and_then(usd_per_token_to_micro_usd_per_mtok);
    (input, output, cached)
}

/// Parse `/models` JSON from any supported provider dialect.
pub fn parse_models_response(protocol: ProviderProtocol, value: &Value) -> Vec<DiscoveredModel> {
    let mut models: Vec<DiscoveredModel> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    if let Some(items) = value.get("data").and_then(|data| data.as_array()) {
        for item in items {
            let Some(id) = item["id"]
                .as_str()
                .map(str::trim)
                .filter(|id| !id.is_empty())
            else {
                continue;
            };
            if !is_chat_model(id) || !seen.insert(id.to_string()) {
                continue;
            }
            let inferred = infer_model(id);
            let label = item["label"]
                .as_str()
                .or_else(|| item["display_name"].as_str())
                .or_else(|| item["name"].as_str())
                .unwrap_or(id)
                .to_string();
            let context_window = item["context_length"]
                .as_i64()
                .or_else(|| item["context_window"].as_i64())
                .or_else(|| item["contextWindow"].as_i64())
                .or_else(|| item["top_provider"]["context_length"].as_i64())
                .filter(|value| *value > 0)
                .unwrap_or(inferred.context_window);
            let max_output_tokens = item["max_output_tokens"]
                .as_i64()
                .or_else(|| item["top_provider"]["max_completion_tokens"].as_i64())
                .filter(|value| *value > 0)
                .unwrap_or(inferred.max_output_tokens);
            let modalities_vision = item["architecture"]["input_modalities"]
                .as_array()
                .map(|arr| arr.iter().any(|m| m.as_str() == Some("image")))
                .unwrap_or(false);
            let vision = inferred.vision || modalities_vision;
            let reasoning = inferred.reasoning
                || item["supports_reasoning"].as_bool().unwrap_or(false)
                || item["capabilities"]["reasoning"].as_bool().unwrap_or(false);
            let pricing = &item["pricing"];
            let (input_price, output_price, cached_price) =
                price_pair(pricing, "prompt", "completion", "input_cache_read");
            let protocol_override = item["protocol"]
                .as_str()
                .filter(|raw| raw.parse::<ProviderProtocol>().is_ok())
                .map(str::to_string);
            let api_base_url_override = item["api_base_url"]
                .as_str()
                .and_then(|raw| catalog::validate_provider_url(raw).ok());
            models.push(DiscoveredModel {
                model_id: id.to_string(),
                label,
                protocol_override,
                api_base_url_override,
                context_window,
                max_output_tokens,
                supports_vision: vision,
                supports_reasoning: reasoning,
                supports_prompt_cache: inferred.prompt_cache,
                reasoning_efforts: if reasoning {
                    inferred.reasoning_efforts
                } else {
                    Vec::new()
                },
                input_price_micro_usd_per_mtok: input_price,
                output_price_micro_usd_per_mtok: output_price,
                cached_price_micro_usd_per_mtok: cached_price,
            });
        }
    }

    if let Some(items) = value.get("models").and_then(|data| data.as_array()) {
        for item in items {
            let raw_name = item["name"].as_str().unwrap_or_default().trim();
            let id = raw_name.strip_prefix("models/").unwrap_or(raw_name);
            if id.is_empty() || !is_chat_model(id) || !seen.insert(id.to_string()) {
                continue;
            }
            let supports_generate = item["supportedGenerationMethods"]
                .as_array()
                .map(|methods| {
                    methods
                        .iter()
                        .any(|m| m.as_str() == Some("generateContent"))
                })
                .unwrap_or(true);
            if !supports_generate {
                continue;
            }
            let inferred = infer_model(id);
            let label = item["displayName"].as_str().unwrap_or(id).to_string();
            let context_window = item["inputTokenLimit"]
                .as_i64()
                .filter(|v| *v > 0)
                .unwrap_or(inferred.context_window);
            let max_output_tokens = item["outputTokenLimit"]
                .as_i64()
                .filter(|v| *v > 0)
                .unwrap_or(inferred.max_output_tokens);
            models.push(DiscoveredModel {
                model_id: id.to_string(),
                label,
                protocol_override: None,
                api_base_url_override: None,
                context_window,
                max_output_tokens,
                supports_vision: inferred.vision,
                supports_reasoning: inferred.reasoning,
                supports_prompt_cache: inferred.prompt_cache,
                reasoning_efforts: if inferred.reasoning {
                    inferred.reasoning_efforts
                } else {
                    Vec::new()
                },
                input_price_micro_usd_per_mtok: None,
                output_price_micro_usd_per_mtok: None,
                cached_price_micro_usd_per_mtok: None,
            });
        }
    }

    let _ = protocol;
    models.sort_by(|a, b| a.model_id.cmp(&b.model_id));
    models
}

fn models_url(ctx: &ConnectionContext) -> String {
    format!("{}/models", ctx.base_url.trim_end_matches('/'))
}

fn transport_config(ctx: &ConnectionContext, auth: &RequestAuth) -> TransportConfig {
    TransportConfig {
        provider_id: ctx.provider_id.clone(),
        protocol: ctx.protocol,
        base_url: ctx.base_url.clone(),
        auth: auth.clone(),
        headers: BTreeMap::from_iter(ctx.headers.clone()),
    }
}

/// Fetch `/models` from the provider and return normalized chat models.
pub async fn fetch_models_http(
    client: &reqwest::Client,
    ctx: &ConnectionContext,
    auth: &RequestAuth,
) -> HubResult<Vec<DiscoveredModel>> {
    let url = models_url(ctx);
    let config = transport_config(ctx, auth);
    let builder = apply_auth(client.get(&url), &config)
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(30));
    let response = builder.send().await.map_err(map_transport_error)?;
    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        return Err(map_status_error(&ctx.provider_id, status, &text));
    }
    let value: Value =
        response
            .json()
            .await
            .map_err(|_| crate::error::HubError::ProviderUpstreamFailed {
                message: "model list response was not JSON".into(),
            })?;
    Ok(parse_models_response(ctx.protocol, &value))
}

/// Probe `/models` as a lightweight connection test.
pub async fn probe_http(
    client: &reqwest::Client,
    ctx: &ConnectionContext,
    auth: &RequestAuth,
) -> ProbeResult {
    let url = models_url(ctx);
    let config = transport_config(ctx, auth);
    let started = Instant::now();
    let builder = apply_auth(client.get(&url), &config)
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(10));
    match builder.send().await {
        Ok(response) => {
            let latency_ms = started.elapsed().as_millis() as i64;
            let status = response.status();
            if status.is_success() {
                ProbeResult {
                    ok: true,
                    latency_ms,
                    message: format!("Connected (HTTP {})", status.as_u16()),
                }
            } else {
                ProbeResult {
                    ok: false,
                    latency_ms,
                    message: format!("HTTP {}", status.as_u16()),
                }
            }
        }
        Err(err) => {
            let latency_ms = started.elapsed().as_millis() as i64;
            let message = map_transport_error(err).to_string();
            ProbeResult {
                ok: false,
                latency_ms,
                message: message.chars().take(160).collect(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn filters_non_chat_models() {
        assert!(is_chat_model("gpt-4o"));
        assert!(is_chat_model("claude-sonnet-4"));
        assert!(is_chat_model("openai/gpt-4o-mini"));
        assert!(!is_chat_model("text-embedding-3-small"));
        assert!(!is_chat_model("whisper-1"));
        assert!(!is_chat_model("tts-1"));
        assert!(!is_chat_model("dall-e-3"));
        assert!(!is_chat_model("gpt-image-1"));
        assert!(!is_chat_model("omni-moderation-latest"));
    }

    #[test]
    fn parses_openrouter_models_with_pricing_and_capabilities() {
        let value = json!({
            "data": [
                {
                    "id": "openai/gpt-4o-mini",
                    "name": "GPT-4o mini",
                    "context_length": 128000,
                    "architecture": { "input_modalities": ["text", "image"] },
                    "pricing": { "prompt": "0.00000015", "completion": "0.0000006", "input_cache_read": "0.000000075" }
                },
                { "id": "text-embedding-3-small" },
                {
                    "id": "anthropic/claude-sonnet-4",
                    "protocol": "anthropic-messages",
                    "api_base_url": "https://gateway.example.com/anthropic",
                    "pricing": { "prompt": "0.000003", "completion": "0.000015" }
                }
            ]
        });
        let models = parse_models_response(ProviderProtocol::OpenAiChat, &value);
        assert_eq!(models.len(), 2);
        let mini = models
            .iter()
            .find(|m| m.model_id == "openai/gpt-4o-mini")
            .unwrap();
        assert_eq!(mini.label, "GPT-4o mini");
        assert_eq!(mini.context_window, 128_000);
        assert!(mini.supports_vision);
        assert_eq!(mini.input_price_micro_usd_per_mtok, Some(150_000));
        assert_eq!(mini.output_price_micro_usd_per_mtok, Some(600_000));
        assert_eq!(mini.cached_price_micro_usd_per_mtok, Some(75_000));
        let sonnet = models
            .iter()
            .find(|m| m.model_id == "anthropic/claude-sonnet-4")
            .unwrap();
        assert_eq!(
            sonnet.protocol_override.as_deref(),
            Some("anthropic-messages")
        );
        assert_eq!(
            sonnet.api_base_url_override.as_deref(),
            Some("https://gateway.example.com/anthropic")
        );
        assert!(sonnet.supports_reasoning);
        assert_eq!(sonnet.input_price_micro_usd_per_mtok, Some(3_000_000));
    }

    #[test]
    fn parses_gemini_models_response() {
        let value = json!({
            "models": [
                { "name": "models/gemini-2.5-flash", "displayName": "Gemini 2.5 Flash", "inputTokenLimit": 1048576, "outputTokenLimit": 65536, "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/text-embedding-004", "supportedGenerationMethods": ["embedContent"] },
                { "name": "models/gemini-2.5-pro", "inputTokenLimit": 1048576, "outputTokenLimit": 65536, "supportedGenerationMethods": ["generateContent"] }
            ]
        });
        let models = parse_models_response(ProviderProtocol::GeminiInteractions, &value);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].model_id, "gemini-2.5-flash");
        assert_eq!(models[0].label, "Gemini 2.5 Flash");
        assert_eq!(models[0].context_window, 1_048_576);
        assert!(models[0].supports_vision);
    }

    #[test]
    fn rejects_unsafe_model_base_url_override() {
        let value = json!({
            "data": [{ "id": "m1", "api_base_url": "http://evil.example.com/v1" }]
        });
        let models = parse_models_response(ProviderProtocol::OpenAiChat, &value);
        assert_eq!(models[0].api_base_url_override, None);
        let safe = json!({
            "data": [{ "id": "m2", "api_base_url": "http://127.0.0.1:9000/v1" }]
        });
        let models = parse_models_response(ProviderProtocol::OpenAiChat, &safe);
        assert_eq!(
            models[0].api_base_url_override.as_deref(),
            Some("http://127.0.0.1:9000/v1")
        );
    }
}
