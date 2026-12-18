//! Phase 4 provider commands: account sign-in, API keys, custom endpoints,
//! model discovery, connection tests and tier routes.

use hierarchy_hub::Hub;
use hierarchy_hub::error::HubError;
use hierarchy_hub::ids::WorkspaceId;
use hierarchy_hub::providers::auth::CliHint;
use hierarchy_hub::providers::repo::TierRouteRow;
use hierarchy_hub::providers::service::{
    self, CustomProviderInput, ManualModelInput, ProviderModelInfo, ProviderPreset,
    ProviderSummary, RefreshOutcome, TestConnectionResult, TierRouteEntry,
};
use hierarchy_hub::providers::{RouteScope, TierRole};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tauri::State;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ProviderPresetDto {
    pub preset_id: String,
    pub base_url: String,
}

impl From<ProviderPreset> for ProviderPresetDto {
    fn from(preset: ProviderPreset) -> Self {
        Self {
            preset_id: preset.preset_id,
            base_url: preset.base_url,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ProviderModelDto {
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

impl From<ProviderModelInfo> for ProviderModelDto {
    fn from(model: ProviderModelInfo) -> Self {
        Self {
            provider_id: model.provider_id,
            model_id: model.model_id,
            label: model.label,
            protocol_override: model.protocol_override,
            api_base_url_override: model.api_base_url_override,
            context_window: model.context_window,
            max_output_tokens: model.max_output_tokens,
            supports_vision: model.supports_vision,
            supports_reasoning: model.supports_reasoning,
            reasoning_efforts: model.reasoning_efforts,
            supports_prompt_cache: model.supports_prompt_cache,
            source: model.source,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ProviderSummaryDto {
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
    pub presets: Vec<ProviderPresetDto>,
    pub last_health_at: Option<i64>,
    pub last_health_ok: Option<bool>,
    pub last_health_msg: Option<String>,
    pub models: Vec<ProviderModelDto>,
}

impl From<ProviderSummary> for ProviderSummaryDto {
    fn from(summary: ProviderSummary) -> Self {
        Self {
            id: summary.id,
            display_name: summary.display_name,
            kind: summary.kind,
            protocol: summary.protocol,
            base_url: summary.base_url,
            auth_kinds: summary.auth_kinds,
            connected: summary.connected,
            status: summary.status,
            credential_kind: summary.credential_kind,
            key_preview: summary.key_preview,
            account_label: summary.account_label,
            enabled: summary.enabled,
            local_only_safe: summary.local_only_safe,
            model_count: summary.model_count,
            preset_id: summary.preset_id,
            presets: summary.presets.into_iter().map(Into::into).collect(),
            last_health_at: summary.last_health_at,
            last_health_ok: summary.last_health_ok,
            last_health_msg: summary.last_health_msg,
            models: summary.models.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct OAuthStartDto {
    pub session_id: String,
    pub authorize_url: String,
    pub user_code: Option<String>,
    pub verification_uri: Option<String>,
    pub flow_kind: String,
}

impl From<hierarchy_hub::providers::auth::OAuthStartResult> for OAuthStartDto {
    fn from(result: hierarchy_hub::providers::auth::OAuthStartResult) -> Self {
        Self {
            session_id: result.session_id,
            authorize_url: result.authorize_url,
            user_code: result.user_code,
            verification_uri: result.verification_uri,
            flow_kind: result.flow_kind,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct CliHintDto {
    pub provider_id: String,
    pub kind: String,
    pub path: String,
    pub available: bool,
}

impl From<CliHint> for CliHintDto {
    fn from(hint: CliHint) -> Self {
        Self {
            provider_id: hint.provider_id,
            kind: hint.kind,
            path: hint.path,
            available: hint.available,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ManualModelInputDto {
    pub model_id: String,
    pub label: Option<String>,
    pub context_window: Option<i64>,
    pub max_output_tokens: Option<i64>,
    pub supports_vision: Option<bool>,
    pub supports_reasoning: Option<bool>,
    pub supports_prompt_cache: Option<bool>,
    pub reasoning_efforts: Option<Vec<String>>,
    pub input_price_micro_usd_per_mtok: Option<i64>,
    pub output_price_micro_usd_per_mtok: Option<i64>,
    pub cached_price_micro_usd_per_mtok: Option<i64>,
}

impl From<ManualModelInputDto> for ManualModelInput {
    fn from(input: ManualModelInputDto) -> Self {
        Self {
            model_id: input.model_id,
            label: input.label,
            context_window: input.context_window,
            max_output_tokens: input.max_output_tokens,
            supports_vision: input.supports_vision,
            supports_reasoning: input.supports_reasoning,
            supports_prompt_cache: input.supports_prompt_cache,
            reasoning_efforts: input.reasoning_efforts,
            input_price_micro_usd_per_mtok: input.input_price_micro_usd_per_mtok,
            output_price_micro_usd_per_mtok: input.output_price_micro_usd_per_mtok,
            cached_price_micro_usd_per_mtok: input.cached_price_micro_usd_per_mtok,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct CustomProviderInputDto {
    pub id: Option<String>,
    pub display_name: String,
    pub protocol: String,
    pub base_url: String,
    pub requires_key: bool,
    pub api_key: Option<String>,
    pub headers: BTreeMap<String, String>,
    pub models: Vec<ManualModelInputDto>,
}

impl From<CustomProviderInputDto> for CustomProviderInput {
    fn from(input: CustomProviderInputDto) -> Self {
        Self {
            id: input.id,
            display_name: input.display_name,
            protocol: input.protocol,
            base_url: input.base_url,
            requires_key: input.requires_key,
            api_key: input.api_key,
            headers: input.headers,
            models: input.models.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct TestConnectionDto {
    pub ok: bool,
    pub latency_ms: i64,
    pub message: String,
}

impl From<TestConnectionResult> for TestConnectionDto {
    fn from(result: TestConnectionResult) -> Self {
        Self {
            ok: result.ok,
            latency_ms: result.latency_ms,
            message: result.message,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct RefreshModelsDto {
    pub added: usize,
    pub updated: usize,
    pub total: usize,
}

impl From<RefreshOutcome> for RefreshModelsDto {
    fn from(outcome: RefreshOutcome) -> Self {
        Self {
            added: outcome.added,
            updated: outcome.updated,
            total: outcome.total,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct TierRouteDto {
    pub id: String,
    pub scope: String,
    pub scope_ref: String,
    pub role: String,
    pub priority: i64,
    pub provider_id: String,
    pub model_id: String,
    pub reasoning_effort: Option<String>,
    pub context_override: Option<i64>,
    pub allow_cross_provider: bool,
    pub updated_at: i64,
}

impl From<TierRouteRow> for TierRouteDto {
    fn from(row: TierRouteRow) -> Self {
        Self {
            id: row.id,
            scope: row.scope,
            scope_ref: row.scope_ref,
            role: row.role,
            priority: row.priority,
            provider_id: row.provider_id,
            model_id: row.model_id,
            reasoning_effort: row.reasoning_effort,
            context_override: row.context_override,
            allow_cross_provider: row.allow_cross_provider,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct TierRouteEntryDto {
    pub provider_id: String,
    pub model_id: String,
    pub reasoning_effort: Option<String>,
    pub context_override: Option<i64>,
    pub allow_cross_provider: Option<bool>,
}

impl From<TierRouteEntryDto> for TierRouteEntry {
    fn from(entry: TierRouteEntryDto) -> Self {
        Self {
            provider_id: entry.provider_id,
            model_id: entry.model_id,
            reasoning_effort: entry.reasoning_effort,
            context_override: entry.context_override,
            allow_cross_provider: entry.allow_cross_provider.unwrap_or(true),
        }
    }
}

fn parse_workspace_id(raw: &str) -> Result<WorkspaceId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("workspace_id".into()),
        message: "not a valid workspace id".into(),
    })
}

fn parse_scope(raw: &str) -> Result<RouteScope, HubError> {
    raw.parse().map_err(|err: String| HubError::InvalidInput {
        field: Some("scope".into()),
        message: err,
    })
}

fn parse_role(raw: &str) -> Result<TierRole, HubError> {
    raw.parse().map_err(|err: String| HubError::InvalidInput {
        field: Some("role".into()),
        message: err,
    })
}

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

#[tauri::command]
pub async fn provider_list(
    state: State<'_, Arc<Hub>>,
    workspace_id: String,
) -> Result<Vec<ProviderSummaryDto>, HubError> {
    let workspace_id = parse_workspace_id(&workspace_id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(service::provider_list(hub, workspace_id)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn provider_set_api_key(
    state: State<'_, Arc<Hub>>,
    workspace_id: String,
    provider_id: String,
    api_key: String,
    label: Option<String>,
) -> Result<ProviderSummaryDto, HubError> {
    let workspace_id = parse_workspace_id(&workspace_id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(service::set_api_key(hub, workspace_id, &provider_id, &api_key, label)?.into())
    })
    .await
}

#[tauri::command]
pub async fn provider_oauth_start(
    state: State<'_, Arc<Hub>>,
    workspace_id: String,
    provider_id: String,
) -> Result<OAuthStartDto, HubError> {
    let workspace_id = parse_workspace_id(&workspace_id)?;
    let hub = state.inner().clone();
    let client = http_client();
    Ok(
        service::oauth_start(hub, &client, workspace_id, &provider_id)
            .await?
            .into(),
    )
}

#[tauri::command]
pub async fn provider_oauth_complete(
    state: State<'_, Arc<Hub>>,
    session_id: String,
    manual_code: Option<String>,
) -> Result<ProviderSummaryDto, HubError> {
    let hub = state.inner().clone();
    let client = http_client();
    Ok(
        service::oauth_complete(hub, &client, &session_id, manual_code)
            .await?
            .into(),
    )
}

#[tauri::command]
pub async fn provider_oauth_cancel(
    state: State<'_, Arc<Hub>>,
    session_id: String,
) -> Result<(), HubError> {
    super::hub_blocking(&state, move |hub| service::oauth_cancel(hub, &session_id)).await
}

#[tauri::command]
pub async fn provider_cli_detect(state: State<'_, Arc<Hub>>) -> Result<Vec<CliHintDto>, HubError> {
    super::hub_blocking(&state, |hub| {
        Ok(service::cli_detect(hub)
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn provider_cli_import(
    state: State<'_, Arc<Hub>>,
    workspace_id: String,
    provider_id: String,
) -> Result<ProviderSummaryDto, HubError> {
    let workspace_id = parse_workspace_id(&workspace_id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(service::cli_import(hub, workspace_id, &provider_id)?.into())
    })
    .await
}

#[tauri::command]
pub async fn provider_disconnect(
    state: State<'_, Arc<Hub>>,
    workspace_id: String,
    provider_id: String,
) -> Result<ProviderSummaryDto, HubError> {
    let workspace_id = parse_workspace_id(&workspace_id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(service::disconnect(hub, workspace_id, &provider_id)?.into())
    })
    .await
}

#[tauri::command]
pub async fn provider_custom_upsert(
    state: State<'_, Arc<Hub>>,
    workspace_id: String,
    input: CustomProviderInputDto,
) -> Result<ProviderSummaryDto, HubError> {
    let workspace_id = parse_workspace_id(&workspace_id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(service::custom_upsert(hub, workspace_id, input.into())?.into())
    })
    .await
}

#[tauri::command]
pub async fn provider_custom_delete(
    state: State<'_, Arc<Hub>>,
    workspace_id: String,
    provider_id: String,
) -> Result<(), HubError> {
    let workspace_id = parse_workspace_id(&workspace_id)?;
    super::hub_blocking(&state, move |hub| {
        service::custom_delete(hub, workspace_id, &provider_id)
    })
    .await
}

#[tauri::command]
pub async fn provider_test_connection(
    state: State<'_, Arc<Hub>>,
    workspace_id: String,
    provider_id: String,
) -> Result<TestConnectionDto, HubError> {
    let workspace_id = parse_workspace_id(&workspace_id)?;
    let hub = state.inner().clone();
    let client = http_client();
    Ok(
        service::test_connection(hub, &client, workspace_id, &provider_id)
            .await?
            .into(),
    )
}

#[tauri::command]
pub async fn provider_refresh_models(
    state: State<'_, Arc<Hub>>,
    workspace_id: String,
    provider_id: String,
) -> Result<RefreshModelsDto, HubError> {
    let workspace_id = parse_workspace_id(&workspace_id)?;
    let hub = state.inner().clone();
    let client = http_client();
    Ok(
        service::refresh_models(hub, &client, workspace_id, &provider_id)
            .await?
            .into(),
    )
}

#[tauri::command]
pub async fn tier_route_list(
    state: State<'_, Arc<Hub>>,
    scope: String,
    scope_ref: String,
) -> Result<Vec<TierRouteDto>, HubError> {
    let scope = parse_scope(&scope)?;
    super::hub_blocking(&state, move |hub| {
        Ok(service::tier_route_list(hub, scope, &scope_ref)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn tier_route_set(
    state: State<'_, Arc<Hub>>,
    scope: String,
    scope_ref: String,
    role: String,
    chain: Vec<TierRouteEntryDto>,
) -> Result<Vec<TierRouteDto>, HubError> {
    let scope = parse_scope(&scope)?;
    let role = parse_role(&role)?;
    let entries: Vec<TierRouteEntry> = chain.into_iter().map(Into::into).collect();
    super::hub_blocking(&state, move |hub| {
        Ok(
            service::tier_route_set(hub, scope, &scope_ref, role, entries)?
                .into_iter()
                .map(Into::into)
                .collect(),
        )
    })
    .await
}
