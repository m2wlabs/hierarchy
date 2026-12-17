//! Agent registry commands (human-only token issue/revoke).

use hierarchy_hub::Hub;
use hierarchy_hub::agents::{self, Agent, NewAgent};
use hierarchy_hub::error::HubError;
use hierarchy_hub::ids::AgentId;
use hierarchy_hub::tier::Tier;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::State;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct AgentDto {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub model: String,
    pub tier: String,
    pub declared_capabilities: Vec<String>,
    pub trust_state: String,
    pub status: String,
    pub last_seen_at: Option<i64>,
    pub created_at: i64,
}

impl From<Agent> for AgentDto {
    fn from(agent: Agent) -> Self {
        Self {
            id: agent.id.to_string(),
            name: agent.name,
            provider: agent.provider,
            model: agent.model,
            tier: agent.tier.as_str().to_string(),
            declared_capabilities: agent.declared_capabilities,
            trust_state: agent.trust_state.as_str().to_string(),
            status: agent.status.as_str().to_string(),
            last_seen_at: agent.last_seen_at,
            created_at: agent.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct IssuedTokenDto {
    pub agent: AgentDto,
    /// Plaintext bearer token. Returned once; never logged or stored.
    pub token: String,
}

/// Human-only: register an agent and issue its bearer token (shown once).
#[tauri::command]
pub async fn agent_token_issue(
    state: State<'_, Arc<Hub>>,
    name: String,
    provider: String,
    model: String,
    tier: String,
    declared_capabilities: Option<Vec<String>>,
) -> Result<IssuedTokenDto, HubError> {
    let tier: Tier = tier.parse().map_err(|_| HubError::InvalidInput {
        field: Some("tier".into()),
        message: "tier must be worker, specialist, reviewer or leader".into(),
    })?;
    super::hub_blocking(&state, move |hub| {
        let issued = agents::issue_token(
            hub,
            NewAgent {
                name,
                provider,
                model,
                tier,
                declared_capabilities: declared_capabilities.unwrap_or_default(),
            },
        )?;
        Ok(IssuedTokenDto {
            agent: issued.agent.into(),
            token: issued.token.into_inner(),
        })
    })
    .await
}

/// Human-only: revoke an agent token.
#[tauri::command]
pub async fn agent_token_revoke(
    state: State<'_, Arc<Hub>>,
    id: String,
) -> Result<AgentDto, HubError> {
    let id: AgentId = id.parse().map_err(|_| HubError::InvalidInput {
        field: Some("id".into()),
        message: "not a valid agent id".into(),
    })?;
    super::hub_blocking(&state, move |hub| Ok(agents::revoke_token(hub, id)?.into())).await
}

#[tauri::command]
pub async fn agent_list(state: State<'_, Arc<Hub>>) -> Result<Vec<AgentDto>, HubError> {
    super::hub_blocking(&state, |hub| {
        Ok(agents::list(hub)?.into_iter().map(Into::into).collect())
    })
    .await
}
