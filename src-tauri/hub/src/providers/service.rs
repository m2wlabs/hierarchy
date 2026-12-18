//! Provider service layer: the single Hub code path shared by Tauri commands
//! (and future MCP tools) for provider config, credentials, discovery and
//! tier routes. Every mutation writes `audit_log` and emits a typed event.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::auth::{self, CliHint, OAuthStartResult, StoredCredential};
use super::catalog::{self, ProviderProtocol};
use super::models::{self, DiscoveredModel};
use super::repo::{self, NewTierRoute, ProviderConfigRow, ProviderModelRow, TierRouteRow};
use super::{ConnectionContext, ResolvedProvider, RouteScope, TierRole};
use crate::Hub;
use crate::audit::{self, ActorType, AuditEntry};
use crate::cost::prices::{PriceRow, price_table_set};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::{ProjectId, WorkspaceId};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderPreset {
    pub preset_id: String,
    pub base_url: String,
}

#[derive(Debug, Clone)]
pub struct ProviderModelInfo {
    pub provider_id: String,
    pub model_id: String,
    pub label: String,
    pub protocol_override: Option<String>,
    pub api_base_url_override: Option<String>,
    pub context_window: i64,
    pub max_output_tokens: i64,
    pub supports_vision: bool,
    pub supports_reasoning: bool,
    pub reasoning_efforts: Vec<String>,
    pub supports_prompt_cache: bool,
    pub source: String,
}

#[derive(Debug, Clone)]
pub struct ProviderSummary {
    pub id: String,
    pub display_name: String,
    pub kind: String,
    pub protocol: String,
    pub base_url: String,
    pub auth_kinds: Vec<String>,
    pub connected: bool,
    pub status: String,
    pub credential_kind: Option<String>,
    pub key_preview: Option<String>,
    pub account_label: Option<String>,
    pub enabled: bool,
    pub local_only_safe: bool,
    pub model_count: usize,
    pub preset_id: Option<String>,
    pub presets: Vec<ProviderPreset>,
    pub last_health_at: Option<i64>,
    pub last_health_ok: Option<bool>,
    pub last_health_msg: Option<String>,
    pub models: Vec<ProviderModelInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManualModelInput {
    pub model_id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub context_window: Option<i64>,
    #[serde(default)]
    pub max_output_tokens: Option<i64>,
    #[serde(default)]
    pub supports_vision: Option<bool>,
    #[serde(default)]
    pub supports_reasoning: Option<bool>,
    #[serde(default)]
    pub supports_prompt_cache: Option<bool>,
    #[serde(default)]
    pub reasoning_efforts: Option<Vec<String>>,
    #[serde(default)]
    pub input_price_micro_usd_per_mtok: Option<i64>,
    #[serde(default)]
    pub output_price_micro_usd_per_mtok: Option<i64>,
    #[serde(default)]
    pub cached_price_micro_usd_per_mtok: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomProviderInput {
    #[serde(default)]
    pub id: Option<String>,
    pub display_name: String,
    pub protocol: String,
    pub base_url: String,
    pub requires_key: bool,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub models: Vec<ManualModelInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierRouteEntry {
    pub provider_id: String,
    pub model_id: String,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub context_override: Option<i64>,
    #[serde(default = "default_true")]
    pub allow_cross_provider: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestConnectionResult {
    pub ok: bool,
    pub latency_ms: i64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshOutcome {
    pub added: usize,
    pub updated: usize,
    pub total: usize,
}

fn ensure_workspace(hub: &Hub, workspace_id: WorkspaceId) -> HubResult<()> {
    let exists = hub.db().read(|conn| {
        let count: i64 = conn.query_row(
            "SELECT count(*) FROM workspaces WHERE id = ?1",
            [workspace_id.to_string()],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    })?;
    if exists {
        Ok(())
    } else {
        Err(HubError::WorkspaceNotFound {
            id: workspace_id.to_string(),
        })
    }
}

fn conn_workspace_exists(conn: &Connection, workspace_id: WorkspaceId) -> HubResult<bool> {
    let exists: i64 = conn.query_row(
        "SELECT count(*) FROM workspaces WHERE id = ?1",
        [workspace_id.to_string()],
        |row| row.get(0),
    )?;
    Ok(exists > 0)
}

/// Check a provider exists for a workspace: built-in catalog or custom/local
/// configured in this workspace.
fn conn_provider_exists(
    conn: &Connection,
    workspace_id: WorkspaceId,
    provider_id: &str,
) -> HubResult<bool> {
    if catalog::lookup_builtin(provider_id).is_some() {
        return Ok(true);
    }
    let row = repo::get_config(conn, provider_id)?;
    Ok(row.is_some_and(|row| {
        row.workspace_id == workspace_id.to_string()
            && (row.kind == "custom" || row.kind == "local")
    }))
}

fn ensure_provider(
    hub: &Hub,
    workspace_id: WorkspaceId,
    provider_id: &str,
) -> HubResult<ResolvedProvider> {
    ensure_workspace(hub, workspace_id)?;
    super::router::resolve_provider(hub, workspace_id, provider_id)
}

fn parse_efforts(raw: &str) -> Vec<String> {
    serde_json::from_str(raw).unwrap_or_default()
}

fn build_summary(
    hub: &Hub,
    workspace_id: WorkspaceId,
    provider_id: &str,
) -> HubResult<ProviderSummary> {
    let resolved = super::router::resolve_provider(hub, workspace_id, provider_id)?;
    let config = hub.db().read(|conn| repo::get_config(conn, provider_id))?;
    let db_models = hub.db().read(|conn| repo::list_models(conn, provider_id))?;

    let mut models: Vec<ProviderModelInfo> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    if resolved.is_builtin
        && let Some(builtin) = catalog::lookup_builtin(provider_id)
    {
        for model in builtin.models {
            seen.insert(model.id.to_string());
            models.push(ProviderModelInfo {
                provider_id: provider_id.to_string(),
                model_id: model.id.to_string(),
                label: model.label.to_string(),
                protocol_override: None,
                api_base_url_override: None,
                context_window: model.context_window,
                max_output_tokens: model.max_output_tokens,
                supports_vision: model.vision,
                supports_reasoning: model.reasoning,
                reasoning_efforts: model
                    .reasoning_efforts
                    .iter()
                    .map(|effort| effort.to_string())
                    .collect(),
                supports_prompt_cache: model.prompt_cache,
                source: "builtin".into(),
            });
        }
    }
    for row in db_models {
        let info = ProviderModelInfo {
            provider_id: row.provider_id.clone(),
            model_id: row.model_id.clone(),
            label: row.label.clone(),
            protocol_override: row.protocol_override.clone(),
            api_base_url_override: row.api_base_url_override.clone(),
            context_window: row.context_window,
            max_output_tokens: row.max_output_tokens,
            supports_vision: row.supports_vision,
            supports_reasoning: row.supports_reasoning,
            reasoning_efforts: parse_efforts(&row.reasoning_efforts_json),
            supports_prompt_cache: row.supports_prompt_cache,
            source: row.source.clone(),
        };
        if seen.insert(row.model_id.clone()) {
            models.push(info);
        } else if let Some(existing) = models.iter_mut().find(|m| m.model_id == row.model_id) {
            *existing = info;
        }
    }
    models.sort_by(|a, b| a.model_id.cmp(&b.model_id));

    let credential = auth::credential_summary(hub.secrets(), provider_id)?;
    let (connected, status, credential_kind, key_preview, account_label) = match credential {
        Some(summary) => {
            let status = if summary.kind == "api_key" {
                "key_set"
            } else {
                "signed_in"
            };
            (
                true,
                status.to_string(),
                Some(summary.kind),
                summary.preview,
                summary.account_label,
            )
        }
        None => {
            if !resolved.requires_key {
                (true, "local".to_string(), None, None, None)
            } else {
                (false, "disconnected".to_string(), None, None, None)
            }
        }
    };

    let kind = match resolved.kind.as_str() {
        "custom" => "custom",
        "local" => "local",
        _ => "builtin",
    }
    .to_string();

    let presets = if resolved.is_builtin {
        catalog::lookup_builtin(provider_id)
            .map(|builtin| {
                builtin
                    .presets
                    .iter()
                    .map(|(preset_id, base_url)| ProviderPreset {
                        preset_id: preset_id.to_string(),
                        base_url: base_url.to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let model_count = models.len();
    Ok(ProviderSummary {
        id: resolved.id.clone(),
        display_name: resolved.display_name.clone(),
        kind,
        protocol: resolved.protocol.as_str().to_string(),
        base_url: resolved.base_url.clone(),
        auth_kinds: if resolved.is_builtin {
            resolved.auth_kinds.clone()
        } else if resolved.requires_key {
            vec!["api_key".into()]
        } else {
            vec!["local".into()]
        },
        connected,
        status,
        credential_kind,
        key_preview,
        account_label,
        enabled: resolved.enabled,
        local_only_safe: resolved.local_only_safe,
        model_count,
        preset_id: config
            .as_ref()
            .and_then(|row| row.preset_id.clone())
            .or(resolved.preset_id),
        presets,
        last_health_at: config.as_ref().and_then(|row| row.last_health_at),
        last_health_ok: config.as_ref().and_then(|row| row.last_health_ok),
        last_health_msg: config.as_ref().and_then(|row| row.last_health_msg.clone()),
        models,
    })
}

/// List every built-in, custom and local provider for a workspace with
/// secret-free connection summaries.
pub fn provider_list(hub: &Hub, workspace_id: WorkspaceId) -> HubResult<Vec<ProviderSummary>> {
    ensure_workspace(hub, workspace_id)?;
    let configs = hub
        .db()
        .read(|conn| repo::list_configs_for_workspace(conn, &workspace_id.to_string()))?;
    let mut ids: Vec<String> = catalog::CATALOG.iter().map(|p| p.id.to_string()).collect();
    for config in configs {
        if (config.kind == "custom" || config.kind == "local")
            && !ids.iter().any(|id| id == &config.id)
            && catalog::lookup_builtin(&config.id).is_none()
        {
            ids.push(config.id);
        }
    }
    let mut summaries = Vec::with_capacity(ids.len());
    for id in ids {
        summaries.push(build_summary(hub, workspace_id, &id)?);
    }
    // Custom/local endpoints first? Keep a stable order: built-ins in catalog
    // order, then custom/local sorted by display name.
    let builtin_count = catalog::CATALOG.len();
    if summaries.len() > builtin_count {
        summaries[builtin_count..].sort_by(|a, b| a.display_name.cmp(&b.display_name));
    }
    Ok(summaries)
}

pub fn provider_summary(
    hub: &Hub,
    workspace_id: WorkspaceId,
    provider_id: &str,
) -> HubResult<ProviderSummary> {
    ensure_workspace(hub, workspace_id)?;
    build_summary(hub, workspace_id, provider_id).map_err(|err| match err {
        HubError::ProviderNotFound { .. } => HubError::ProviderNotFound {
            id: provider_id.to_string(),
        },
        other => other,
    })
}

/// Store a BYOK API key in the OS Keychain (chunked) and return the masked
/// summary.
pub fn set_api_key(
    hub: &Hub,
    workspace_id: WorkspaceId,
    provider_id: &str,
    api_key: &str,
    label: Option<String>,
) -> HubResult<ProviderSummary> {
    ensure_provider(hub, workspace_id, provider_id)?;
    let api_key = api_key.trim();
    if api_key.is_empty()
        || api_key.len() > 4096
        || api_key
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(HubError::InvalidInput {
            field: Some("api_key".into()),
            message: "API key must be a non-empty single-line value up to 4096 characters".into(),
        });
    }
    let now = hub.clock().now_ms();
    let credential = StoredCredential {
        kind: "api_key".into(),
        api_key: Some(api_key.to_string()),
        account_label: label.filter(|value| !value.trim().is_empty()),
        updated_at: now,
        ..Default::default()
    };
    auth::store_credential(
        hub,
        workspace_id,
        provider_id,
        &credential,
        "provider.credential_set",
    )?;
    build_summary(hub, workspace_id, provider_id)
}

pub async fn oauth_start(
    hub: Arc<Hub>,
    client: &reqwest::Client,
    workspace_id: WorkspaceId,
    provider_id: &str,
) -> HubResult<OAuthStartResult> {
    let provider_id_owned = provider_id.to_string();
    let config = {
        let provider_id_owned = provider_id_owned.clone();
        crate::blocking(hub.clone(), move |hub| {
            let resolved = ensure_provider(hub, workspace_id, &provider_id_owned)?;
            let config = catalog::oauth_config_for(&provider_id_owned).ok_or_else(|| {
                HubError::ProviderOAuthFailed {
                    message: "provider does not support OAuth sign-in".into(),
                }
            })?;
            if !resolved.enabled {
                return Err(HubError::ProviderOAuthFailed {
                    message: "provider is disabled".into(),
                });
            }
            Ok(config)
        })
        .await?
    };
    auth::oauth_start(
        hub.as_ref(),
        workspace_id,
        &provider_id_owned,
        config,
        client,
    )
    .await
}

pub async fn oauth_complete(
    hub: Arc<Hub>,
    client: &reqwest::Client,
    session_id: &str,
    manual_code: Option<String>,
) -> HubResult<ProviderSummary> {
    let completion =
        auth::oauth_complete_exchange(hub.as_ref(), client, session_id, manual_code.as_deref())
            .await?;
    crate::blocking(hub.clone(), move |hub| {
        auth::store_credential(
            hub,
            completion.workspace_id,
            &completion.provider_id,
            &completion.credential,
            "provider.oauth_connected",
        )?;
        build_summary(hub, completion.workspace_id, &completion.provider_id)
    })
    .await
}

pub fn oauth_cancel(hub: &Hub, session_id: &str) -> HubResult<()> {
    auth::oauth_cancel(hub, session_id)
}

/// Metadata-only detection of local CLI auth files.
pub fn cli_detect(_hub: &Hub) -> Vec<CliHint> {
    auth::cli_hints(None)
}

pub fn cli_import(
    hub: &Hub,
    workspace_id: WorkspaceId,
    provider_id: &str,
) -> HubResult<ProviderSummary> {
    ensure_provider(hub, workspace_id, provider_id)?;
    auth::cli_import(hub, workspace_id, provider_id, None)?;
    build_summary(hub, workspace_id, provider_id)
}

pub fn disconnect(
    hub: &Hub,
    workspace_id: WorkspaceId,
    provider_id: &str,
) -> HubResult<ProviderSummary> {
    ensure_provider(hub, workspace_id, provider_id)?;
    auth::disconnect_credential(hub, workspace_id, provider_id)?;
    build_summary(hub, workspace_id, provider_id)
}

fn is_secret_header_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "authorization",
        "api-key",
        "apikey",
        "x-api-key",
        "token",
        "secret",
        "cookie",
        "password",
        "credential",
        "key",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn validate_headers(headers: &BTreeMap<String, String>) -> HubResult<String> {
    if headers.len() > 32 {
        return Err(HubError::InvalidInput {
            field: Some("headers".into()),
            message: "at most 32 custom headers are allowed".into(),
        });
    }
    for (name, value) in headers {
        let trimmed = name.trim();
        if trimmed.is_empty()
            || trimmed.len() > 128
            || !trimmed
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
        {
            return Err(HubError::InvalidInput {
                field: Some("headers".into()),
                message: format!("invalid header name '{name}'"),
            });
        }
        if is_secret_header_name(trimmed) {
            return Err(HubError::InvalidInput {
                field: Some("headers".into()),
                message: format!(
                    "header '{trimmed}' may carry a secret; store credentials through the API key field instead"
                ),
            });
        }
        if value.len() > 2048 || value.chars().any(|ch| ch == '\r' || ch == '\n') {
            return Err(HubError::InvalidInput {
                field: Some("headers".into()),
                message: format!("invalid value for header '{trimmed}'"),
            });
        }
    }
    serde_json::to_string(headers).map_err(|err| HubError::internal(err.to_string()))
}

pub fn custom_upsert(
    hub: &Hub,
    workspace_id: WorkspaceId,
    input: CustomProviderInput,
) -> HubResult<ProviderSummary> {
    ensure_workspace(hub, workspace_id)?;
    let display_name = input.display_name.trim().to_string();
    if display_name.is_empty() || display_name.chars().count() > 80 {
        return Err(HubError::InvalidInput {
            field: Some("display_name".into()),
            message: "display name must be 1-80 characters".into(),
        });
    }
    let protocol: ProviderProtocol =
        input
            .protocol
            .parse()
            .map_err(|message: String| HubError::InvalidInput {
                field: Some("protocol".into()),
                message,
            })?;
    let base_url = catalog::validate_provider_url(&input.base_url)?;
    let headers_json = validate_headers(&input.headers)?;
    let local_only_safe = catalog::is_loopback_base(&base_url);
    let kind = if input.requires_key {
        "custom"
    } else {
        "local"
    };

    let provider_id = match input
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(existing) => {
            if catalog::lookup_builtin(existing).is_some() {
                return Err(HubError::InvalidInput {
                    field: Some("id".into()),
                    message: "built-in providers cannot be overwritten".into(),
                });
            }
            let row = hub.db().read(|conn| repo::get_config(conn, existing))?;
            let Some(row) = row else {
                return Err(HubError::ProviderNotFound {
                    id: existing.to_string(),
                });
            };
            if row.workspace_id != workspace_id.to_string() || row.kind == "builtin_override" {
                return Err(HubError::ProviderNotFound {
                    id: existing.to_string(),
                });
            }
            existing.to_string()
        }
        None => format!("custom_{}", uuid::Uuid::now_v7().simple()),
    };

    let now = hub.clock().now_ms();
    let mut model_rows: Vec<ProviderModelRow> = Vec::new();
    let mut seen_models: HashSet<String> = HashSet::new();
    let mut prices: Vec<(String, i64, i64, Option<i64>)> = Vec::new();
    for model in &input.models {
        let model_id = model.model_id.trim();
        if model_id.is_empty() || !seen_models.insert(model_id.to_string()) {
            continue;
        }
        let has_input_price = model.input_price_micro_usd_per_mtok.is_some();
        let has_output_price = model.output_price_micro_usd_per_mtok.is_some();
        if has_input_price != has_output_price {
            return Err(HubError::InvalidInput {
                field: Some("models".into()),
                message: "provide both input and output prices, or neither".into(),
            });
        }
        if let (Some(input_price), Some(output_price)) = (
            model.input_price_micro_usd_per_mtok,
            model.output_price_micro_usd_per_mtok,
        ) {
            if input_price < 0
                || output_price < 0
                || model.cached_price_micro_usd_per_mtok.is_some_and(|p| p < 0)
            {
                return Err(HubError::InvalidInput {
                    field: Some("models".into()),
                    message: "prices must not be negative".into(),
                });
            }
            prices.push((
                model_id.to_string(),
                input_price,
                output_price,
                model.cached_price_micro_usd_per_mtok,
            ));
        }
        let reasoning = model.supports_reasoning.unwrap_or(false);
        let efforts = model.reasoning_efforts.clone().unwrap_or_else(|| {
            if reasoning {
                vec!["low".into(), "medium".into(), "high".into()]
            } else {
                Vec::new()
            }
        });
        model_rows.push(ProviderModelRow {
            provider_id: provider_id.clone(),
            model_id: model_id.to_string(),
            label: model
                .label
                .clone()
                .filter(|label| !label.trim().is_empty())
                .unwrap_or_else(|| model_id.to_string()),
            protocol_override: None,
            api_base_url_override: None,
            context_window: model.context_window.filter(|v| *v > 0).unwrap_or(128_000),
            max_output_tokens: model.max_output_tokens.filter(|v| *v > 0).unwrap_or(8_192),
            supports_vision: model.supports_vision.unwrap_or(false),
            supports_reasoning: reasoning,
            reasoning_efforts_json: serde_json::to_string(&efforts)
                .map_err(|err| HubError::internal(err.to_string()))?,
            supports_prompt_cache: model.supports_prompt_cache.unwrap_or(false),
            source: "manual".into(),
            discovered_at: now,
        });
    }

    let preset_id = input.id.as_deref().map(|_| "custom".to_string());
    {
        let provider_id = provider_id.clone();
        let display_name = display_name.clone();
        let base_url = base_url.clone();
        let headers_json = headers_json.clone();
        let kind = kind.to_string();
        let protocol = protocol.as_str().to_string();
        let provider_id_for_tx = provider_id.clone();
        let price_model_count = model_rows.len();
        hub.db().write(|tx| {
            if !conn_workspace_exists(tx, workspace_id)? {
                return Err(HubError::WorkspaceNotFound {
                    id: workspace_id.to_string(),
                });
            }
            let existing = repo::get_config(tx, &provider_id)?;
            if let Some(existing) = &existing
                && (existing.workspace_id != workspace_id.to_string()
                    || existing.kind == "builtin_override")
            {
                return Err(HubError::ProviderNotFound {
                    id: provider_id.clone(),
                });
            }
            let row = ProviderConfigRow {
                id: provider_id.clone(),
                workspace_id: workspace_id.to_string(),
                kind: kind.clone(),
                display_name: display_name.clone(),
                protocol: protocol.clone(),
                base_url: base_url.clone(),
                preset_id: preset_id.clone(),
                headers_json: headers_json.clone(),
                enabled: true,
                local_only_safe,
                last_health_at: existing.as_ref().and_then(|r| r.last_health_at),
                last_health_ok: existing.as_ref().and_then(|r| r.last_health_ok),
                last_health_msg: existing.as_ref().and_then(|r| r.last_health_msg.clone()),
                created_at: existing.as_ref().map(|r| r.created_at).unwrap_or(now),
                updated_at: now,
            };
            repo::upsert_config(tx, &row)?;
            repo::replace_models_by_source(tx, &provider_id_for_tx, "manual", &model_rows)?;
            audit::append(
                tx,
                AuditEntry::new(
                    now,
                    ActorType::Human,
                    "provider.custom_upserted",
                    "provider",
                )
                .entity_id(&provider_id)
                .workspace(workspace_id)
                .payload(json!({
                    "provider_id": provider_id,
                    "kind": kind,
                    "protocol": protocol,
                    "base_url": base_url,
                    "model_count": price_model_count,
                })),
            )?;
            Ok(())
        })?;
    }

    for (model_id, input_price, output_price, cached_price) in prices {
        price_table_set(
            hub,
            PriceRow {
                provider: provider_id.clone(),
                model: model_id,
                input_micro_usd_per_mtok: input_price,
                output_micro_usd_per_mtok: output_price,
                cached_input_micro_usd_per_mtok: cached_price,
                effective_from: now,
            },
        )?;
    }

    if let Some(api_key) = input.api_key.filter(|key| !key.trim().is_empty()) {
        set_api_key(hub, workspace_id, &provider_id, &api_key, None)?;
    } else {
        hub.events().publish(
            HubEvent::new(
                now,
                "provider.connected",
                EntityRef::new("provider", &provider_id),
                json!({ "provider_id": provider_id, "kind": kind }),
            )
            .workspace(workspace_id.to_string()),
        );
    }

    build_summary(hub, workspace_id, &provider_id)
}

pub fn custom_delete(hub: &Hub, workspace_id: WorkspaceId, provider_id: &str) -> HubResult<()> {
    ensure_workspace(hub, workspace_id)?;
    if catalog::lookup_builtin(provider_id).is_some() {
        return Err(HubError::InvalidInput {
            field: Some("provider_id".into()),
            message: "built-in providers cannot be deleted".into(),
        });
    }
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        let Some(row) = repo::get_config(tx, provider_id)? else {
            return Err(HubError::ProviderNotFound {
                id: provider_id.to_string(),
            });
        };
        if row.workspace_id != workspace_id.to_string() || row.kind == "builtin_override" {
            return Err(HubError::ProviderNotFound {
                id: provider_id.to_string(),
            });
        }
        repo::delete_routes_for_provider(tx, provider_id)?;
        repo::delete_models(tx, provider_id)?;
        repo::delete_config(tx, provider_id)?;
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "provider.custom_deleted", "provider")
                .entity_id(provider_id)
                .workspace(workspace_id)
                .payload(json!({ "provider_id": provider_id })),
        )?;
        Ok(())
    })?;
    auth::delete_credential(hub.secrets(), provider_id)?;
    hub.events().publish(
        HubEvent::new(
            now,
            "provider.disconnected",
            EntityRef::new("provider", provider_id),
            json!({ "provider_id": provider_id }),
        )
        .workspace(workspace_id.to_string()),
    );
    Ok(())
}

pub fn connection_context(
    hub: &Hub,
    workspace_id: WorkspaceId,
    provider_id: &str,
) -> HubResult<ConnectionContext> {
    let resolved = ensure_provider(hub, workspace_id, provider_id)?;
    Ok(ConnectionContext {
        workspace_id,
        provider_id: resolved.id.clone(),
        provider_name: resolved.display_name.clone(),
        protocol: resolved.protocol,
        base_url: resolved.base_url.clone(),
        headers: resolved.headers.clone(),
        requires_key: resolved.requires_key,
    })
}

pub async fn test_connection(
    hub: Arc<Hub>,
    client: &reqwest::Client,
    workspace_id: WorkspaceId,
    provider_id: &str,
) -> HubResult<TestConnectionResult> {
    let provider_id_owned = provider_id.to_string();
    let ctx = {
        let provider_id_owned = provider_id_owned.clone();
        crate::blocking(hub.clone(), move |hub| {
            connection_context(hub, workspace_id, &provider_id_owned)
        })
        .await?
    };
    let auth = auth::resolve_auth(hub.clone(), client, &ctx.provider_id, ctx.requires_key).await?;
    let probe = models::probe_http(client, &ctx, &auth).await;
    let result = TestConnectionResult {
        ok: probe.ok,
        latency_ms: probe.latency_ms,
        message: probe.message.clone(),
    };
    let result_for_record = result.clone();
    let provider_id_for_record = provider_id_owned.clone();
    crate::blocking(hub.clone(), move |hub| {
        let now = hub.clock().now_ms();
        hub.db().write(|tx| {
            repo::update_health(
                tx,
                &workspace_id.to_string(),
                &provider_id_for_record,
                result_for_record.ok,
                Some(&result_for_record.message),
                now,
            )?;
            audit::append(
                tx,
                AuditEntry::new(now, ActorType::Human, "provider.health_changed", "provider")
                    .entity_id(&provider_id_for_record)
                    .workspace(workspace_id)
                    .payload(json!({
                        "provider_id": provider_id_for_record,
                        "ok": result_for_record.ok,
                        "latency_ms": result_for_record.latency_ms,
                    })),
            )?;
            Ok(())
        })?;
        hub.events().publish(
            HubEvent::new(
                now,
                "provider.health_changed",
                EntityRef::new("provider", &provider_id_for_record),
                json!({
                    "provider_id": provider_id_for_record,
                    "ok": result_for_record.ok,
                    "latency_ms": result_for_record.latency_ms,
                    "message": result_for_record.message,
                }),
            )
            .workspace(workspace_id.to_string()),
        );
        Ok(())
    })
    .await?;
    Ok(result)
}

fn save_discovered_models(
    hub: &Hub,
    workspace_id: WorkspaceId,
    provider_id: &str,
    discovered: Vec<DiscoveredModel>,
) -> HubResult<RefreshOutcome> {
    let now = hub.clock().now_ms();
    let rows: Vec<ProviderModelRow> = discovered
        .iter()
        .map(|model| ProviderModelRow {
            provider_id: provider_id.to_string(),
            model_id: model.model_id.clone(),
            label: model.label.clone(),
            protocol_override: model.protocol_override.clone(),
            api_base_url_override: model.api_base_url_override.clone(),
            context_window: model.context_window,
            max_output_tokens: model.max_output_tokens,
            supports_vision: model.supports_vision,
            supports_reasoning: model.supports_reasoning,
            reasoning_efforts_json: serde_json::to_string(&model.reasoning_efforts)
                .unwrap_or_else(|_| "[]".into()),
            supports_prompt_cache: model.supports_prompt_cache,
            source: "discovered".into(),
            discovered_at: now,
        })
        .collect();
    let prices: Vec<(String, i64, i64, Option<i64>)> = discovered
        .iter()
        .filter_map(|model| {
            Some((
                model.model_id.clone(),
                model.input_price_micro_usd_per_mtok?,
                model.output_price_micro_usd_per_mtok?,
                model.cached_price_micro_usd_per_mtok,
            ))
        })
        .collect();

    let (added, updated, total) = hub.db().write(|tx| {
        let (added, updated, total) =
            repo::replace_models_by_source(tx, provider_id, "discovered", &rows)?;
        audit::append(
            tx,
            AuditEntry::new(
                now,
                ActorType::Human,
                "provider.models_refreshed",
                "provider",
            )
            .entity_id(provider_id)
            .workspace(workspace_id)
            .payload(json!({
                "provider_id": provider_id,
                "added": added,
                "updated": updated,
                "total": total,
            })),
        )?;
        Ok((added, updated, total))
    })?;

    for (model_id, input_price, output_price, cached_price) in prices {
        price_table_set(
            hub,
            PriceRow {
                provider: provider_id.to_string(),
                model: model_id,
                input_micro_usd_per_mtok: input_price,
                output_micro_usd_per_mtok: output_price,
                cached_input_micro_usd_per_mtok: cached_price,
                effective_from: now,
            },
        )?;
    }

    hub.events().publish(
        HubEvent::new(
            now,
            "provider.models_refreshed",
            EntityRef::new("provider", provider_id),
            json!({
                "provider_id": provider_id,
                "added": added,
                "updated": updated,
                "total": total,
            }),
        )
        .workspace(workspace_id.to_string()),
    );
    Ok(RefreshOutcome {
        added,
        updated,
        total,
    })
}

pub async fn refresh_models(
    hub: Arc<Hub>,
    client: &reqwest::Client,
    workspace_id: WorkspaceId,
    provider_id: &str,
) -> HubResult<RefreshOutcome> {
    let provider_id_owned = provider_id.to_string();
    let ctx = {
        let provider_id_owned = provider_id_owned.clone();
        crate::blocking(hub.clone(), move |hub| {
            connection_context(hub, workspace_id, &provider_id_owned)
        })
        .await?
    };
    let auth = auth::resolve_auth(hub.clone(), client, &ctx.provider_id, ctx.requires_key).await?;
    let discovered = models::fetch_models_http(client, &ctx, &auth).await?;
    crate::blocking(hub.clone(), move |hub| {
        save_discovered_models(hub, workspace_id, &provider_id_owned, discovered)
    })
    .await
}

fn validate_scope_ref(hub: &Hub, scope: RouteScope, scope_ref: &str) -> HubResult<WorkspaceId> {
    match scope {
        RouteScope::Workspace => {
            let id: WorkspaceId = scope_ref.parse().map_err(|_| HubError::InvalidInput {
                field: Some("scope_ref".into()),
                message: "not a valid workspace id".into(),
            })?;
            ensure_workspace(hub, id)?;
            Ok(id)
        }
        RouteScope::Project => {
            let id: ProjectId = scope_ref.parse().map_err(|_| HubError::InvalidInput {
                field: Some("scope_ref".into()),
                message: "not a valid project id".into(),
            })?;
            let row = hub.db().read(|conn| {
                let workspace_id: Option<String> = conn
                    .query_row(
                        "SELECT workspace_id FROM projects WHERE id = ?1",
                        [id.to_string()],
                        |row| row.get(0),
                    )
                    .ok();
                Ok(workspace_id)
            })?;
            let Some(workspace_id) = row else {
                return Err(HubError::ProjectNotFound { id: id.to_string() });
            };
            workspace_id
                .parse::<WorkspaceId>()
                .map_err(|_| HubError::internal("project workspace id is invalid"))
        }
    }
}

pub fn tier_route_list(
    hub: &Hub,
    scope: RouteScope,
    scope_ref: &str,
) -> HubResult<Vec<TierRouteRow>> {
    validate_scope_ref(hub, scope, scope_ref)?;
    hub.db()
        .read(|conn| repo::list_routes(conn, scope.as_str(), scope_ref))
}

type RouteEntryTuple = (String, String, Option<String>, Option<i64>, bool);

pub fn tier_route_set(
    hub: &Hub,
    scope: RouteScope,
    scope_ref: &str,
    role: TierRole,
    chain: Vec<TierRouteEntry>,
) -> HubResult<Vec<TierRouteRow>> {
    let workspace_id = validate_scope_ref(hub, scope, scope_ref)?;
    if chain.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("chain".into()),
            message: "a tier route needs at least one provider/model entry".into(),
        });
    }
    if chain.len() > 10 {
        return Err(HubError::InvalidInput {
            field: Some("chain".into()),
            message: "at most 10 fallback entries are allowed".into(),
        });
    }
    let mut entries: Vec<RouteEntryTuple> = Vec::new();
    for entry in &chain {
        let provider_id = entry.provider_id.trim();
        let model_id = entry.model_id.trim();
        if provider_id.is_empty() {
            return Err(HubError::InvalidInput {
                field: Some("provider_id".into()),
                message: "provider id is required".into(),
            });
        }
        if model_id.is_empty() {
            return Err(HubError::InvalidInput {
                field: Some("model_id".into()),
                message: "model id is required".into(),
            });
        }
        let effort = match entry.reasoning_effort.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(effort @ ("minimal" | "low" | "medium" | "high" | "max")) => {
                Some(effort.to_string())
            }
            Some(other) => {
                return Err(HubError::InvalidInput {
                    field: Some("reasoning_effort".into()),
                    message: format!("unknown reasoning effort '{other}'"),
                });
            }
        };
        if entry.context_override.is_some_and(|value| value <= 0) {
            return Err(HubError::InvalidInput {
                field: Some("context_override".into()),
                message: "context override must be a positive token count".into(),
            });
        }
        entries.push((
            provider_id.to_string(),
            model_id.to_string(),
            effort,
            entry.context_override,
            entry.allow_cross_provider,
        ));
    }

    let now = hub.clock().now_ms();
    let rows = hub.db().write(|tx| {
        for (provider_id, _, _, _, _) in &entries {
            if !conn_provider_exists(tx, workspace_id, provider_id)? {
                return Err(HubError::InvalidInput {
                    field: Some("provider_id".into()),
                    message: format!("unknown provider '{provider_id}'"),
                });
            }
        }
        let new_routes: Vec<NewTierRoute<'_>> = entries
            .iter()
            .map(
                |(provider_id, model_id, effort, context_override, allow)| NewTierRoute {
                    provider_id,
                    model_id,
                    reasoning_effort: effort.as_deref(),
                    context_override: *context_override,
                    allow_cross_provider: *allow,
                },
            )
            .collect();
        let rows = repo::replace_role_routes(
            tx,
            scope.as_str(),
            scope_ref,
            role.as_str(),
            &new_routes,
            now,
        )?;
        audit::append(
            tx,
            AuditEntry::new(
                now,
                ActorType::Human,
                "provider.route_changed",
                "tier_route",
            )
            .entity_id(format!(
                "{}:{}:{}",
                scope.as_str(),
                scope_ref,
                role.as_str()
            ))
            .workspace(workspace_id)
            .payload(json!({
                "scope": scope.as_str(),
                "scope_ref": scope_ref,
                "role": role.as_str(),
                "chain_length": rows.len(),
            })),
        )?;
        Ok(rows)
    })?;
    hub.events().publish(
        HubEvent::new(
            now,
            "provider.route_changed",
            EntityRef::new(
                "tier_route",
                format!("{}:{}:{}", scope.as_str(), scope_ref, role.as_str()),
            ),
            json!({
                "scope": scope.as_str(),
                "scope_ref": scope_ref,
                "role": role.as_str(),
                "count": rows.len(),
            }),
        )
        .workspace(workspace_id.to_string()),
    );
    Ok(rows)
}

/// Validate a provider base URL for the custom endpoint form.
pub fn validate_custom_url(raw: &str) -> HubResult<String> {
    catalog::validate_provider_url(raw)
}

/// Human-readable provider metadata for a workspace (used by tests/CLI).
pub fn provider_kind_for(provider_id: &str) -> Option<&'static str> {
    catalog::lookup_builtin(provider_id).map(|provider| {
        if provider.local_only_safe {
            "local"
        } else {
            "builtin"
        }
    })
}
