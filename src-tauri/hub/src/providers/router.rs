//! Tier-aware router, fallback engine, circuit breaker, local-only guard and
//! cost-guard integration.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::json;
use url::Url;

use super::auth::{self, RequestAuth};
use super::catalog::{self, AuthKind, ProviderProtocol};
use super::repo::{self, TierRouteRow};
use super::transport::{self, ModelRequest, ModelStreamEvent, TokenUsage, TransportConfig};
use super::{ResolvedProvider, TierRole};
use crate::Hub;
use crate::cost::{self, guard::UsageInput};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::{ProjectId, TaskId, WorkspaceId};
use crate::settings::{self, Scope as SettingScope};

pub const LOCAL_ONLY_SETTING_KEY: &str = "project.local_only";

#[derive(Debug, Clone)]
pub struct ModelOption {
    pub model_id: String,
    pub known: bool,
    pub supports_vision: bool,
    pub supports_reasoning: bool,
    pub supports_prompt_cache: bool,
    pub protocol_override: Option<ProviderProtocol>,
    pub api_base_url_override: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedRoute {
    pub route: TierRouteRow,
    pub provider: ResolvedProvider,
    pub model: ModelOption,
}

#[derive(Debug, Clone)]
pub struct RouteContext {
    pub workspace_id: WorkspaceId,
    pub project_id: Option<ProjectId>,
    pub task_id: Option<TaskId>,
    pub agent_id: Option<String>,
    pub role: TierRole,
    pub capabilities: Vec<String>,
    pub requires_vision: bool,
    pub requires_reasoning: bool,
    pub local_only: bool,
    /// Optional explicit `(provider_id, model_id)` chosen by the user for one
    /// request (e.g. a Side Question or Group Chat model picker).
    pub route_override: Option<(String, String)>,
}

impl RouteContext {
    pub fn new(workspace_id: WorkspaceId, role: TierRole) -> Self {
        Self {
            workspace_id,
            project_id: None,
            task_id: None,
            agent_id: None,
            role,
            capabilities: Vec::new(),
            requires_vision: false,
            requires_reasoning: false,
            local_only: false,
            route_override: None,
        }
    }

    pub fn for_project(mut self, project_id: ProjectId) -> Self {
        self.project_id = Some(project_id);
        self
    }

    pub fn with_task(mut self, task_id: TaskId) -> Self {
        self.task_id = Some(task_id);
        self
    }

    pub fn with_agent(mut self, agent_id: impl Into<String>) -> Self {
        self.agent_id = Some(agent_id.into());
        self
    }

    pub fn with_capabilities(mut self, capabilities: Vec<String>) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn with_vision(mut self, required: bool) -> Self {
        self.requires_vision = required;
        self
    }

    pub fn with_reasoning(mut self, required: bool) -> Self {
        self.requires_reasoning = required;
        self
    }

    pub fn with_local_only(mut self, local_only: bool) -> Self {
        self.local_only = local_only;
        self
    }

    pub fn with_route_override(
        mut self,
        provider_id: impl Into<String>,
        model_id: impl Into<String>,
    ) -> Self {
        self.route_override = Some((provider_id.into(), model_id.into()));
        self
    }
}

#[derive(Debug, Clone)]
pub struct CompletionOutcome {
    pub provider_id: String,
    pub model_id: String,
    pub usage: TokenUsage,
    pub cost_micro_usd: i64,
}

fn parse_headers(headers_json: &str) -> HubResult<BTreeMap<String, String>> {
    serde_json::from_str(headers_json).map_err(|_| HubError::Internal {
        message: "provider headers are not valid JSON".into(),
    })
}

/// Resolve a provider id against custom configs and the built-in catalog.
pub fn resolve_provider(
    hub: &Hub,
    workspace_id: WorkspaceId,
    provider_id: &str,
) -> HubResult<ResolvedProvider> {
    let config = hub.db().read(|conn| repo::get_config(conn, provider_id))?;
    let builtin = catalog::lookup_builtin(provider_id);

    if let Some(config) = config.as_ref()
        && (config.kind == "custom" || config.kind == "local")
    {
        if config.workspace_id != workspace_id.to_string() {
            return Err(HubError::ProviderNotFound {
                id: provider_id.to_string(),
            });
        }
        let protocol =
            config
                .protocol
                .parse::<ProviderProtocol>()
                .map_err(|_| HubError::Internal {
                    message: format!("provider '{provider_id}' has an invalid protocol"),
                })?;
        let base_url =
            catalog::validate_provider_url(&config.base_url).map_err(|err| HubError::Internal {
                message: format!("provider '{provider_id}' has an invalid base URL: {err}"),
            })?;
        let headers = parse_headers(&config.headers_json)?;
        let requires_key = config.kind == "custom";
        let local_only_safe = catalog::is_loopback_base(&base_url);
        return Ok(ResolvedProvider {
            id: config.id.clone(),
            display_name: config.display_name.clone(),
            kind: config.kind.clone(),
            protocol,
            base_url,
            headers,
            enabled: config.enabled,
            local_only_safe,
            requires_key,
            auth_kinds: vec![if requires_key {
                "api_key".into()
            } else {
                "local".into()
            }],
            preset_id: config.preset_id.clone(),
            is_builtin: false,
        });
    }

    let Some(provider) = builtin else {
        return Err(HubError::ProviderNotFound {
            id: provider_id.to_string(),
        });
    };

    let mut base_url = provider.base_url.to_string();
    let mut protocol = provider.protocol;
    let mut display_name = provider.display_name.to_string();
    let mut headers = BTreeMap::new();
    let mut enabled = true;
    let mut preset_id: Option<String> = None;
    if let Some(config) = config {
        if config.kind == "builtin_override" {
            if config.workspace_id == workspace_id.to_string() {
                base_url = catalog::validate_provider_url(&config.base_url).unwrap_or(base_url);
                if let Ok(parsed) = config.protocol.parse::<ProviderProtocol>() {
                    protocol = parsed;
                }
                display_name = config.display_name;
                headers = parse_headers(&config.headers_json)?;
                enabled = config.enabled;
                preset_id = config.preset_id;
            }
        } else if config.workspace_id == workspace_id.to_string() {
            // A custom/local row sharing a builtin id is not expected; treat as override.
            enabled = config.enabled;
        }
    }
    let requires_key = !provider.auth_kinds.contains(&AuthKind::Local);
    let local_only_safe = catalog::is_loopback_base(&base_url);
    Ok(ResolvedProvider {
        id: provider.id.to_string(),
        display_name,
        kind: if provider.local_only_safe {
            "local".into()
        } else {
            "builtin".into()
        },
        protocol,
        base_url,
        headers,
        enabled,
        local_only_safe,
        requires_key,
        auth_kinds: provider
            .auth_kinds
            .iter()
            .map(|kind| kind.as_str().to_string())
            .collect(),
        preset_id,
        is_builtin: true,
    })
}

pub fn resolve_model(hub: &Hub, provider_id: &str, model_id: &str) -> HubResult<ModelOption> {
    let row = hub
        .db()
        .read(|conn| repo::get_model(conn, provider_id, model_id))?;
    if let Some(row) = row {
        let protocol_override = row
            .protocol_override
            .as_deref()
            .and_then(|raw| raw.parse::<ProviderProtocol>().ok());
        let api_base_url_override = row
            .api_base_url_override
            .as_deref()
            .and_then(|raw| catalog::validate_provider_url(raw).ok());
        return Ok(ModelOption {
            model_id: row.model_id,
            known: true,
            supports_vision: row.supports_vision,
            supports_reasoning: row.supports_reasoning,
            supports_prompt_cache: row.supports_prompt_cache,
            protocol_override,
            api_base_url_override,
        });
    }
    if let Some(builtin) = catalog::lookup_builtin(provider_id)
        && let Some(model) = builtin.models.iter().find(|m| m.id == model_id)
    {
        return Ok(ModelOption {
            model_id: model.id.to_string(),
            known: true,
            supports_vision: model.vision,
            supports_reasoning: model.reasoning,
            supports_prompt_cache: model.prompt_cache,
            protocol_override: None,
            api_base_url_override: None,
        });
    }
    Ok(ModelOption {
        model_id: model_id.to_string(),
        known: false,
        supports_vision: true,
        supports_reasoning: true,
        supports_prompt_cache: true,
        protocol_override: None,
        api_base_url_override: None,
    })
}

pub fn project_local_only(hub: &Hub, project_id: ProjectId) -> HubResult<bool> {
    let value = settings::get(
        hub,
        SettingScope::Project,
        Some(&project_id.to_string()),
        LOCAL_ONLY_SETTING_KEY,
    )?;
    Ok(value.and_then(|v| v.as_bool()).unwrap_or(false))
}

fn role_routes(
    hub: &Hub,
    workspace_id: WorkspaceId,
    project_id: Option<ProjectId>,
    role: TierRole,
) -> HubResult<Vec<TierRouteRow>> {
    if let Some(project_id) = project_id {
        let rows = hub.db().read(|conn| {
            repo::list_role_routes(conn, "project", &project_id.to_string(), role.as_str())
        })?;
        if !rows.is_empty() {
            return Ok(rows);
        }
    }
    hub.db().read(|conn| {
        repo::list_role_routes(conn, "workspace", &workspace_id.to_string(), role.as_str())
    })
}

/// Resolve the ordered `(provider, model)` chain for a role and context.
pub fn resolve_chain(hub: &Hub, ctx: &RouteContext) -> HubResult<Vec<ResolvedRoute>> {
    if let Some((provider_id, model_id)) = &ctx.route_override {
        let provider = resolve_provider(hub, ctx.workspace_id, provider_id)?;
        if !provider.enabled {
            return Err(HubError::ProviderNotConfigured {
                role: ctx.role.as_str().to_string(),
            });
        }
        if ctx.local_only && !provider.local_only_safe {
            return Err(HubError::ProviderLocalOnlyBlocked {
                provider_id: provider.id.clone(),
            });
        }
        let now = hub.clock().now_ms();
        if hub.providers().is_circuit_open(&provider.id, now) {
            return Err(HubError::ProviderNotConfigured {
                role: ctx.role.as_str().to_string(),
            });
        }
        let model = resolve_model(hub, &provider.id, model_id)?;
        let row = TierRouteRow {
            id: "route_override".into(),
            scope: "project".into(),
            scope_ref: ctx
                .project_id
                .map(|id| id.to_string())
                .unwrap_or_else(|| ctx.workspace_id.to_string()),
            role: ctx.role.as_str().to_string(),
            priority: 0,
            provider_id: provider.id.clone(),
            model_id: model_id.clone(),
            reasoning_effort: None,
            context_override: None,
            allow_cross_provider: true,
            updated_at: now,
        };
        return Ok(vec![ResolvedRoute {
            route: row,
            provider,
            model,
        }]);
    }
    let rows = role_routes(hub, ctx.workspace_id, ctx.project_id, ctx.role)?;
    if rows.is_empty() {
        return Err(HubError::ProviderNotConfigured {
            role: ctx.role.as_str().to_string(),
        });
    }
    let mut chain = Vec::new();
    let mut blocked_cloud: Option<String> = None;
    let now = hub.clock().now_ms();
    for row in rows {
        let provider = match resolve_provider(hub, ctx.workspace_id, &row.provider_id) {
            Ok(provider) => provider,
            Err(HubError::ProviderNotFound { .. }) => continue,
            Err(err) => return Err(err),
        };
        if !provider.enabled {
            continue;
        }
        if ctx.local_only && !provider.local_only_safe {
            blocked_cloud.get_or_insert_with(|| provider.id.clone());
            continue;
        }
        if hub.providers().is_circuit_open(&provider.id, now) {
            continue;
        }
        let model = resolve_model(hub, &provider.id, &row.model_id)?;
        let wants_vision =
            ctx.requires_vision || ctx.capabilities.iter().any(|cap| cap == "vision");
        let wants_reasoning =
            ctx.requires_reasoning || ctx.capabilities.iter().any(|cap| cap == "reasoning");
        let wants_cache = ctx
            .capabilities
            .iter()
            .any(|cap| cap == "prompt_cache" || cap == "cache");
        if model.known {
            if wants_vision && !model.supports_vision {
                continue;
            }
            if wants_reasoning && !model.supports_reasoning {
                continue;
            }
            if wants_cache && !model.supports_prompt_cache {
                continue;
            }
        }
        chain.push(ResolvedRoute {
            route: row,
            provider,
            model,
        });
    }
    if chain.is_empty() {
        if ctx.local_only
            && let Some(provider_id) = blocked_cloud
        {
            return Err(HubError::ProviderLocalOnlyBlocked { provider_id });
        }
        return Err(HubError::ProviderNotConfigured {
            role: ctx.role.as_str().to_string(),
        });
    }
    Ok(chain)
}

fn transport_config(route: &ResolvedRoute, auth: RequestAuth) -> TransportConfig {
    let protocol = route
        .model
        .protocol_override
        .unwrap_or(route.provider.protocol);
    let base_url = route
        .model
        .api_base_url_override
        .clone()
        .unwrap_or_else(|| route.provider.base_url.clone());
    TransportConfig {
        provider_id: route.provider.id.clone(),
        protocol,
        base_url,
        auth,
        headers: route.provider.headers.clone(),
    }
}

/// Run one completion through the fallback engine with budget gating and usage
/// accounting.
pub async fn stream_completion(
    hub: Arc<Hub>,
    client: &reqwest::Client,
    ctx: RouteContext,
    request: ModelRequest,
    sink: &mut (dyn FnMut(ModelStreamEvent) + Send),
) -> HubResult<CompletionOutcome> {
    if let Some(project_id) = ctx.project_id {
        let task_id = ctx.task_id;
        crate::blocking(hub.clone(), move |hub| {
            cost::guard::check_budget(hub, project_id, task_id)
        })
        .await?;
    }

    let ctx_clone = ctx.clone();
    let chain = crate::blocking(hub.clone(), move |hub| resolve_chain(hub, &ctx_clone)).await?;

    let mut last_error: Option<HubError> = None;
    for (index, route) in chain.iter().enumerate() {
        let now = hub.clock().now_ms();
        let auth = match auth::resolve_auth(
            hub.clone(),
            client,
            &route.provider.id,
            route.provider.requires_key,
        )
        .await
        {
            Ok(auth) => auth,
            Err(err) => return Err(err),
        };
        let config = transport_config(route, auth);
        match transport::stream_chat(client, &config, &request, sink).await {
            Ok(usage) => {
                hub.providers().record_success(&route.provider.id);
                let mut cost_micro_usd = usage.cost_micro_usd.unwrap_or(0);
                if let Some(project_id) = ctx.project_id {
                    let input = UsageInput {
                        project_id,
                        task_id: ctx.task_id,
                        stage_id: None,
                        agent_id: ctx.agent_id.clone(),
                        provider: route.provider.id.clone(),
                        model: request.model.clone(),
                        input_tokens: usage.input_tokens,
                        output_tokens: usage.output_tokens,
                        cached_tokens: usage.cached_tokens,
                        cost_micro_usd: usage.cost_micro_usd,
                        source: "provider".into(),
                    };
                    let outcome = crate::blocking(hub.clone(), move |hub| {
                        match cost::report_usage(hub, input.clone()) {
                            Ok(outcome) => Ok(outcome),
                            Err(HubError::PriceMissing { .. }) => {
                                // Models without a configured price_table row still record
                                // token usage at 0 micro-USD instead of aborting the reply.
                                let mut fallback = input;
                                fallback.cost_micro_usd = Some(0);
                                cost::report_usage(hub, fallback)
                            }
                            Err(err) => Err(err),
                        }
                    })
                    .await?;
                    cost_micro_usd = outcome.cost_micro_usd;
                }
                return Ok(CompletionOutcome {
                    provider_id: route.provider.id.clone(),
                    model_id: request.model.clone(),
                    usage,
                    cost_micro_usd,
                });
            }
            Err(err) if err.retryable() => {
                hub.providers().record_failure(&route.provider.id, now);
                last_error = Some(err);
                if let Some(next) = chain.get(index + 1) {
                    hub.events().publish(
                        HubEvent::new(
                            now,
                            "provider.fallback_triggered",
                            EntityRef::new("provider", &route.provider.id),
                            json!({
                                "role": ctx.role.as_str(),
                                "from_provider": route.provider.id,
                                "from_model": request.model,
                                "to_provider": next.provider.id,
                                "to_model": next.route.model_id,
                                "reason": last_error.as_ref().map(|e| e.code()).unwrap_or("provider.upstream_failed"),
                            }),
                        )
                        .workspace(ctx.workspace_id.to_string()),
                    );
                }
                continue;
            }
            Err(HubError::ProviderAuthExpired { provider_id }) => {
                let pid = provider_id.clone();
                let _ = crate::blocking(hub.clone(), move |hub| {
                    auth::record_auth_expired(hub, &pid);
                    Ok(())
                })
                .await;
                return Err(HubError::ProviderAuthExpired { provider_id });
            }
            Err(err) => return Err(err),
        }
    }
    Err(
        last_error.unwrap_or_else(|| HubError::ProviderUpstreamFailed {
            message: "all routes failed".into(),
        }),
    )
}

/// Fallback resolution when no explicit `tier_routes` row exists yet: pick the
/// first enabled, connected provider in the workspace (preferring explicitly
/// authenticated API-key / OAuth / CLI providers before loopback-only locals),
/// returning `(provider_id, Option<model_id>)`.
pub fn resolve_connected_fallback(
    hub: &Hub,
    workspace_id: WorkspaceId,
    local_only: bool,
) -> HubResult<Option<(String, Option<String>)>> {
    let summaries = super::service::provider_list(hub, workspace_id)?;
    let now = hub.clock().now_ms();
    let mut candidates: Vec<_> = summaries
        .into_iter()
        .filter(|summary| {
            summary.enabled
                && summary.connected
                && (!local_only || summary.local_only_safe)
                && !hub.providers().is_circuit_open(&summary.id, now)
        })
        .collect();

    // Prefer explicitly credentialed providers (API key / OAuth / CLI import)
    // and providers that already have models over empty local runtimes.
    candidates.sort_by_key(|summary| {
        let has_cred = summary.credential_kind.is_some();
        let has_models = !summary.models.is_empty();
        (std::cmp::Reverse(has_cred), std::cmp::Reverse(has_models))
    });

    for summary in candidates {
        if summary.credential_kind.is_some() || !summary.models.is_empty() {
            let model_id = summary.models.first().map(|m| m.model_id.clone());
            return Ok(Some((summary.id, model_id)));
        }
    }
    Ok(None)
}

/// Validate a provider base URL override (shared with model discovery).
pub fn validate_override(raw: &str) -> Option<String> {
    catalog::validate_provider_url(raw).ok()
}

/// Human-readable endpoint host for diagnostics (never includes credentials).
pub fn endpoint_host(base_url: &str) -> String {
    Url::parse(base_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_default()
}
