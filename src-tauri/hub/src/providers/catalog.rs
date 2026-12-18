//! Built-in provider catalog, wire protocols, auth kinds and URL security.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::{HubError, HubResult};

/// The four canonical wire protocols every provider maps onto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderProtocol {
    OpenAiChat,
    OpenAiResponses,
    AnthropicMessages,
    GeminiInteractions,
}

impl ProviderProtocol {
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderProtocol::OpenAiChat => "openai-chat",
            ProviderProtocol::OpenAiResponses => "openai-responses",
            ProviderProtocol::AnthropicMessages => "anthropic-messages",
            ProviderProtocol::GeminiInteractions => "gemini-interactions",
        }
    }
}

impl fmt::Display for ProviderProtocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ProviderProtocol {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "openai-chat" => Ok(ProviderProtocol::OpenAiChat),
            "openai-responses" => Ok(ProviderProtocol::OpenAiResponses),
            "anthropic-messages" => Ok(ProviderProtocol::AnthropicMessages),
            "gemini-interactions" => Ok(ProviderProtocol::GeminiInteractions),
            other => Err(format!("unknown provider protocol '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthKind {
    ApiKey,
    OAuthPkce,
    DeviceCode,
    OpenRouterPkce,
    CliImport,
    Local,
}

impl AuthKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AuthKind::ApiKey => "api_key",
            AuthKind::OAuthPkce => "oauth_pkce",
            AuthKind::DeviceCode => "device_code",
            AuthKind::OpenRouterPkce => "openrouter_pkce",
            AuthKind::CliImport => "cli_import",
            AuthKind::Local => "local",
        }
    }
}

pub struct BuiltinModel {
    pub id: &'static str,
    pub label: &'static str,
    pub context_window: i64,
    pub max_output_tokens: i64,
    pub vision: bool,
    pub reasoning: bool,
    pub prompt_cache: bool,
    pub reasoning_efforts: &'static [&'static str],
}

pub struct BuiltinProvider {
    pub id: &'static str,
    pub display_name: &'static str,
    pub protocol: ProviderProtocol,
    pub base_url: &'static str,
    pub auth_kinds: &'static [AuthKind],
    pub local_only_safe: bool,
    pub models: &'static [BuiltinModel],
    /// Optional alternate endpoints (`preset_id`, `base_url`).
    pub presets: &'static [(&'static str, &'static str)],
}

const NO_MODELS: &[BuiltinModel] = &[];
const NO_PRESETS: &[(&str, &str)] = &[];

const CLAUDE_MODELS: &[BuiltinModel] = &[
    BuiltinModel {
        id: "claude-opus-4",
        label: "Claude Opus 4",
        context_window: 200_000,
        max_output_tokens: 32_000,
        vision: true,
        reasoning: true,
        prompt_cache: true,
        reasoning_efforts: &["low", "medium", "high"],
    },
    BuiltinModel {
        id: "claude-sonnet-4",
        label: "Claude Sonnet 4",
        context_window: 200_000,
        max_output_tokens: 32_000,
        vision: true,
        reasoning: true,
        prompt_cache: true,
        reasoning_efforts: &["low", "medium", "high"],
    },
    BuiltinModel {
        id: "claude-haiku-4",
        label: "Claude Haiku 4",
        context_window: 200_000,
        max_output_tokens: 16_000,
        vision: true,
        reasoning: false,
        prompt_cache: true,
        reasoning_efforts: &[],
    },
];

const OPENAI_MODELS: &[BuiltinModel] = &[
    BuiltinModel {
        id: "gpt-4o",
        label: "GPT-4o",
        context_window: 128_000,
        max_output_tokens: 16_384,
        vision: true,
        reasoning: false,
        prompt_cache: true,
        reasoning_efforts: &[],
    },
    BuiltinModel {
        id: "gpt-4o-mini",
        label: "GPT-4o mini",
        context_window: 128_000,
        max_output_tokens: 16_384,
        vision: true,
        reasoning: false,
        prompt_cache: true,
        reasoning_efforts: &[],
    },
    BuiltinModel {
        id: "o4-mini",
        label: "o4-mini",
        context_window: 200_000,
        max_output_tokens: 100_000,
        vision: true,
        reasoning: true,
        prompt_cache: true,
        reasoning_efforts: &["low", "medium", "high"],
    },
];

const GEMINI_MODELS: &[BuiltinModel] = &[
    BuiltinModel {
        id: "gemini-2.5-pro",
        label: "Gemini 2.5 Pro",
        context_window: 1_048_576,
        max_output_tokens: 65_536,
        vision: true,
        reasoning: true,
        prompt_cache: true,
        reasoning_efforts: &["low", "medium", "high"],
    },
    BuiltinModel {
        id: "gemini-2.5-flash",
        label: "Gemini 2.5 Flash",
        context_window: 1_048_576,
        max_output_tokens: 65_536,
        vision: true,
        reasoning: true,
        prompt_cache: true,
        reasoning_efforts: &["low", "medium", "high"],
    },
];

const GROK_MODELS: &[BuiltinModel] = &[BuiltinModel {
    id: "grok-4",
    label: "Grok 4",
    context_window: 256_000,
    max_output_tokens: 32_000,
    vision: true,
    reasoning: true,
    prompt_cache: true,
    reasoning_efforts: &["low", "high"],
}];

const DEEPSEEK_MODELS: &[BuiltinModel] = &[
    BuiltinModel {
        id: "deepseek-chat",
        label: "DeepSeek Chat",
        context_window: 128_000,
        max_output_tokens: 8_192,
        vision: false,
        reasoning: false,
        prompt_cache: true,
        reasoning_efforts: &[],
    },
    BuiltinModel {
        id: "deepseek-reasoner",
        label: "DeepSeek Reasoner",
        context_window: 128_000,
        max_output_tokens: 64_000,
        vision: false,
        reasoning: true,
        prompt_cache: true,
        reasoning_efforts: &["low", "medium", "high"],
    },
];

const KIMI_MODELS: &[BuiltinModel] = &[BuiltinModel {
    id: "kimi-k2",
    label: "Kimi K2",
    context_window: 256_000,
    max_output_tokens: 32_000,
    vision: false,
    reasoning: true,
    prompt_cache: true,
    reasoning_efforts: &["low", "medium", "high"],
}];

const GLM_MODELS: &[BuiltinModel] = &[BuiltinModel {
    id: "glm-4.6",
    label: "GLM-4.6",
    context_window: 200_000,
    max_output_tokens: 32_000,
    vision: false,
    reasoning: true,
    prompt_cache: true,
    reasoning_efforts: &["low", "medium", "high"],
}];

const MINIMAX_MODELS: &[BuiltinModel] = &[BuiltinModel {
    id: "MiniMax-M2",
    label: "MiniMax M2",
    context_window: 204_800,
    max_output_tokens: 32_000,
    vision: false,
    reasoning: true,
    prompt_cache: true,
    reasoning_efforts: &["low", "medium", "high"],
}];

const SUBQ_MODELS: &[BuiltinModel] = &[
    BuiltinModel {
        id: "subq-savant-1.4",
        label: "SubQ Savant 1.4",
        context_window: 4_000_000,
        max_output_tokens: 32_000,
        vision: false,
        reasoning: true,
        prompt_cache: true,
        reasoning_efforts: &["low", "medium", "high"],
    },
    BuiltinModel {
        id: "subq-savant-latest",
        label: "SubQ Savant Latest",
        context_window: 4_000_000,
        max_output_tokens: 32_000,
        vision: false,
        reasoning: true,
        prompt_cache: true,
        reasoning_efforts: &["low", "medium", "high"],
    },
    BuiltinModel {
        id: "subq-snap-1.3",
        label: "SubQ Snap 1.3",
        context_window: 384_000,
        max_output_tokens: 16_384,
        vision: false,
        reasoning: false,
        prompt_cache: true,
        reasoning_efforts: &[],
    },
];

/// Built-in providers, matching `.docs/blueprint-ai-providers.md` §3.3.
pub static CATALOG: &[BuiltinProvider] = &[
    BuiltinProvider {
        id: "anthropic",
        display_name: "Anthropic",
        protocol: ProviderProtocol::AnthropicMessages,
        base_url: "https://api.anthropic.com/v1",
        auth_kinds: &[AuthKind::OAuthPkce, AuthKind::CliImport, AuthKind::ApiKey],
        local_only_safe: false,
        models: CLAUDE_MODELS,
        presets: NO_PRESETS,
    },
    BuiltinProvider {
        id: "openai",
        display_name: "OpenAI",
        protocol: ProviderProtocol::OpenAiResponses,
        base_url: "https://api.openai.com/v1",
        auth_kinds: &[
            AuthKind::OAuthPkce,
            AuthKind::DeviceCode,
            AuthKind::CliImport,
            AuthKind::ApiKey,
        ],
        local_only_safe: false,
        models: OPENAI_MODELS,
        presets: &[("openai-chat", "https://api.openai.com/v1")],
    },
    BuiltinProvider {
        id: "google",
        display_name: "Google Gemini",
        protocol: ProviderProtocol::GeminiInteractions,
        base_url: "https://generativelanguage.googleapis.com/v1beta",
        auth_kinds: &[AuthKind::ApiKey, AuthKind::OAuthPkce],
        local_only_safe: false,
        models: GEMINI_MODELS,
        presets: NO_PRESETS,
    },
    BuiltinProvider {
        id: "openrouter",
        display_name: "OpenRouter",
        protocol: ProviderProtocol::OpenAiChat,
        base_url: "https://openrouter.ai/api/v1",
        auth_kinds: &[AuthKind::OpenRouterPkce, AuthKind::ApiKey],
        local_only_safe: false,
        models: NO_MODELS,
        presets: NO_PRESETS,
    },
    BuiltinProvider {
        id: "opencode",
        display_name: "OpenCode",
        protocol: ProviderProtocol::OpenAiChat,
        base_url: "https://opencode.ai/zen/v1",
        auth_kinds: &[AuthKind::ApiKey],
        local_only_safe: false,
        models: NO_MODELS,
        presets: &[
            ("opencode-zen", "https://opencode.ai/zen/v1"),
            ("opencode-go", "https://opencode.ai/zen/go/v1"),
        ],
    },
    BuiltinProvider {
        id: "xai",
        display_name: "xAI (Grok)",
        protocol: ProviderProtocol::OpenAiChat,
        base_url: "https://api.x.ai/v1",
        auth_kinds: &[AuthKind::ApiKey],
        local_only_safe: false,
        models: GROK_MODELS,
        presets: NO_PRESETS,
    },
    BuiltinProvider {
        id: "deepseek",
        display_name: "DeepSeek",
        protocol: ProviderProtocol::OpenAiChat,
        base_url: "https://api.deepseek.com/v1",
        auth_kinds: &[AuthKind::ApiKey],
        local_only_safe: false,
        models: DEEPSEEK_MODELS,
        presets: NO_PRESETS,
    },
    BuiltinProvider {
        id: "moonshot",
        display_name: "Moonshot AI (Kimi)",
        protocol: ProviderProtocol::OpenAiChat,
        base_url: "https://api.moonshot.ai/v1",
        auth_kinds: &[AuthKind::ApiKey],
        local_only_safe: false,
        models: KIMI_MODELS,
        presets: &[
            ("moonshot-global", "https://api.moonshot.ai/v1"),
            ("moonshot-cn", "https://api.moonshot.cn/v1"),
        ],
    },
    BuiltinProvider {
        id: "zai",
        display_name: "Z.ai (GLM)",
        protocol: ProviderProtocol::OpenAiChat,
        base_url: "https://api.z.ai/api/paas/v4",
        auth_kinds: &[AuthKind::ApiKey],
        local_only_safe: false,
        models: GLM_MODELS,
        presets: &[
            ("zai-payg", "https://api.z.ai/api/paas/v4"),
            ("zai-coding-plan", "https://api.z.ai/api/coding/paas/v4"),
        ],
    },
    BuiltinProvider {
        id: "minimax",
        display_name: "MiniMax",
        protocol: ProviderProtocol::AnthropicMessages,
        base_url: "https://api.minimax.io/anthropic",
        auth_kinds: &[AuthKind::DeviceCode, AuthKind::ApiKey],
        local_only_safe: false,
        models: MINIMAX_MODELS,
        presets: &[
            ("minimax-anthropic", "https://api.minimax.io/anthropic"),
            ("minimax-openai", "https://api.minimax.io/v1"),
        ],
    },
    BuiltinProvider {
        id: "subq",
        display_name: "SubQ AI",
        protocol: ProviderProtocol::OpenAiChat,
        base_url: "https://api.subq.ai/v1",
        auth_kinds: &[AuthKind::ApiKey],
        local_only_safe: false,
        models: SUBQ_MODELS,
        presets: NO_PRESETS,
    },
    BuiltinProvider {
        id: "ollama",
        display_name: "Ollama",
        protocol: ProviderProtocol::OpenAiChat,
        base_url: "http://127.0.0.1:11434/v1",
        auth_kinds: &[AuthKind::Local],
        local_only_safe: true,
        models: NO_MODELS,
        presets: NO_PRESETS,
    },
    BuiltinProvider {
        id: "lmstudio",
        display_name: "LM Studio",
        protocol: ProviderProtocol::OpenAiChat,
        base_url: "http://127.0.0.1:1234/v1",
        auth_kinds: &[AuthKind::Local],
        local_only_safe: true,
        models: NO_MODELS,
        presets: NO_PRESETS,
    },
    BuiltinProvider {
        id: "llamacpp",
        display_name: "llama.cpp",
        protocol: ProviderProtocol::OpenAiChat,
        base_url: "http://127.0.0.1:8080/v1",
        auth_kinds: &[AuthKind::Local],
        local_only_safe: true,
        models: NO_MODELS,
        presets: NO_PRESETS,
    },
    BuiltinProvider {
        id: "vllm",
        display_name: "vLLM",
        protocol: ProviderProtocol::OpenAiChat,
        base_url: "http://127.0.0.1:8000/v1",
        auth_kinds: &[AuthKind::Local],
        local_only_safe: true,
        models: NO_MODELS,
        presets: NO_PRESETS,
    },
];

pub fn lookup_builtin(id: &str) -> Option<&'static BuiltinProvider> {
    CATALOG.iter().find(|provider| provider.id == id)
}

/// True only for loopback hostnames (`localhost`, `127.0.0.1`, `::1`).
pub fn is_loopback_host(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]")
}

/// True when `base_url` parses and points at a loopback host.
pub fn is_loopback_base(base_url: &str) -> bool {
    Url::parse(base_url)
        .ok()
        .and_then(|url| url.host_str().map(is_loopback_host))
        .unwrap_or(false)
}

/// Validate a provider base URL.
///
/// Non-loopback endpoints must use `https://`; plain `http://` is allowed only
/// for `localhost`, `127.0.0.1` and `::1`. Embedded credentials and non-HTTP
/// schemes are rejected.
pub fn validate_provider_url(raw: &str) -> HubResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("base_url".into()),
            message: "base URL is required".into(),
        });
    }
    let url = Url::parse(trimmed).map_err(|_| HubError::InvalidInput {
        field: Some("base_url".into()),
        message: "base URL is not a valid URL".into(),
    })?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(HubError::InvalidInput {
            field: Some("base_url".into()),
            message: "base URL must use http or https".into(),
        });
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(HubError::InvalidInput {
            field: Some("base_url".into()),
            message: "base URL must not contain embedded credentials".into(),
        });
    }
    let Some(host) = url.host_str() else {
        return Err(HubError::InvalidInput {
            field: Some("base_url".into()),
            message: "base URL must include a host".into(),
        });
    };
    if url.scheme() == "http" && !is_loopback_host(host) {
        return Err(HubError::InvalidInput {
            field: Some("base_url".into()),
            message: "non-loopback providers must use https".into(),
        });
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(HubError::InvalidInput {
            field: Some("base_url".into()),
            message: "base URL must not include a query or fragment".into(),
        });
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

/// OAuth flow engines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthFlow {
    /// OAuth 2.1 Authorization Code + PKCE (S256) with a loopback listener.
    PkceLoopback,
    /// Device Code, JSON request/response dialect (OpenAI Codex).
    DeviceCodeOpenAi,
    /// Device Code with PKCE form dialect (MiniMax).
    DeviceCodeMinimax,
    /// OpenRouter PKCE key exchange: the code is exchanged for an API key.
    OpenRouterPkce,
}

impl OAuthFlow {
    pub fn flow_kind(self) -> &'static str {
        match self {
            OAuthFlow::PkceLoopback => "pkce_loopback",
            OAuthFlow::DeviceCodeOpenAi | OAuthFlow::DeviceCodeMinimax => "device_code",
            OAuthFlow::OpenRouterPkce => "openrouter_pkce",
        }
    }
}

#[derive(Debug, Clone)]
pub struct OAuthConfig {
    pub flow: OAuthFlow,
    pub client_id: String,
    pub authorize_url: String,
    pub token_url: String,
    pub device_url: Option<String>,
    pub scopes: Vec<String>,
    pub use_dpop: bool,
}

/// Built-in OAuth configuration for a provider, if it supports sign-in.
pub fn oauth_config_for(provider_id: &str) -> Option<OAuthConfig> {
    match provider_id {
        "anthropic" => Some(OAuthConfig {
            flow: OAuthFlow::PkceLoopback,
            client_id: "9d1c250a-e61b-44d9-88ed-5944d1962f5e".into(),
            authorize_url: "https://claude.ai/oauth/authorize".into(),
            token_url: "https://console.anthropic.com/v1/oauth/token".into(),
            device_url: None,
            scopes: vec![
                "org:create_api_key".into(),
                "user:profile".into(),
                "user:inference".into(),
            ],
            use_dpop: false,
        }),
        "openai" => Some(OAuthConfig {
            flow: OAuthFlow::DeviceCodeOpenAi,
            client_id: "app_EMoamEEZ73f0CkXaXp7hrann".into(),
            authorize_url: "https://auth.openai.com/oauth/authorize".into(),
            token_url: "https://auth.openai.com/oauth/token".into(),
            device_url: Some("https://auth.openai.com/oauth/device/code".into()),
            scopes: vec!["openid".into(), "profile".into(), "email".into()],
            use_dpop: false,
        }),
        "google" => Some(OAuthConfig {
            flow: OAuthFlow::PkceLoopback,
            client_id: "681255809395-oo8ft2oprdrnp9e3aqf6av3hmdib135j.apps.googleusercontent.com"
                .into(),
            authorize_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
            device_url: None,
            scopes: vec![
                "https://www.googleapis.com/auth/cloud-platform".into(),
                "https://www.googleapis.com/auth/userinfo.email".into(),
                "openid".into(),
            ],
            use_dpop: true,
        }),
        "openrouter" => Some(OAuthConfig {
            flow: OAuthFlow::OpenRouterPkce,
            client_id: String::new(),
            authorize_url: "https://openrouter.ai/auth".into(),
            token_url: "https://openrouter.ai/api/v1/auth/keys".into(),
            device_url: None,
            scopes: vec![],
            use_dpop: false,
        }),
        "minimax" => Some(OAuthConfig {
            flow: OAuthFlow::DeviceCodeMinimax,
            client_id: "minimax-desktop".into(),
            authorize_url: "https://api.minimax.io/v1/oauth/device/code".into(),
            token_url: "https://api.minimax.io/v1/oauth/token".into(),
            device_url: Some("https://api.minimax.io/v1/oauth/device/code".into()),
            scopes: vec!["openid".into(), "profile".into()],
            use_dpop: false,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_covers_every_required_provider() {
        let ids: Vec<&str> = CATALOG.iter().map(|p| p.id).collect();
        for required in [
            "anthropic",
            "openai",
            "google",
            "openrouter",
            "opencode",
            "xai",
            "deepseek",
            "moonshot",
            "zai",
            "minimax",
            "subq",
            "ollama",
            "lmstudio",
        ] {
            assert!(ids.contains(&required), "missing builtin {required}");
        }
        assert!(CATALOG.len() >= 12);
        for provider in CATALOG {
            let url = validate_provider_url(provider.base_url).unwrap();
            assert_eq!(is_loopback_base(&url), provider.local_only_safe);
        }
    }

    #[test]
    fn url_security_validator_accepts_https_and_loopback_http_only() {
        assert!(validate_provider_url("https://api.example.com/v1").is_ok());
        assert!(validate_provider_url("http://localhost:11434/v1").is_ok());
        assert!(validate_provider_url("http://127.0.0.1:1234/v1").is_ok());
        assert!(validate_provider_url("http://[::1]:8080/v1").is_ok());

        for bad in [
            "http://api.example.com/v1",
            "http://10.0.0.5/v1",
            "http://192.168.1.2/v1",
            "ftp://api.example.com",
            "file:///etc/passwd",
            "https://user:pass@api.example.com/v1",
            "http://user:pass@localhost:1234/v1",
            "https://api.example.com/v1?key=1",
            "not a url",
            "",
        ] {
            let err = validate_provider_url(bad).unwrap_err();
            assert_eq!(err.code(), "input.invalid", "url {bad:?} must be rejected");
        }
    }

    #[test]
    fn protocols_round_trip() {
        for protocol in [
            ProviderProtocol::OpenAiChat,
            ProviderProtocol::OpenAiResponses,
            ProviderProtocol::AnthropicMessages,
            ProviderProtocol::GeminiInteractions,
        ] {
            assert_eq!(
                protocol.as_str().parse::<ProviderProtocol>().unwrap(),
                protocol
            );
        }
        assert!("soap".parse::<ProviderProtocol>().is_err());
    }
}
