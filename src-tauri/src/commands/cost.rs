//! Cost guard commands: budgets, price table, usage reporting, cost meters.

use hierarchy_hub::Hub;
use hierarchy_hub::cost::{
    self, Budget, BudgetAlert, BudgetEnforcementError, BudgetScope, BudgetUsage, OverLimitAction,
    PriceRow, UsageInput, UsageOutcome,
};
use hierarchy_hub::error::HubError;
use hierarchy_hub::ids::{ProjectId, StageId, TaskId};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::State;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BudgetDto {
    pub id: String,
    pub scope: String,
    pub scope_id: String,
    pub token_limit: Option<i64>,
    pub cost_limit_micro_usd: Option<i64>,
    pub warn_threshold_pct: i64,
    pub over_limit_action: String,
}

impl From<Budget> for BudgetDto {
    fn from(budget: Budget) -> Self {
        Self {
            id: budget.id,
            scope: budget.scope.as_str().to_string(),
            scope_id: budget.scope_id,
            token_limit: budget.token_limit,
            cost_limit_micro_usd: budget.cost_limit_micro_usd,
            warn_threshold_pct: budget.warn_threshold_pct,
            over_limit_action: budget.over_limit_action.as_str().to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BudgetInputDto {
    pub id: Option<String>,
    pub scope: String,
    pub scope_id: String,
    pub token_limit: Option<i64>,
    pub cost_limit_micro_usd: Option<i64>,
    pub warn_threshold_pct: Option<i64>,
    pub over_limit_action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct PriceRowDto {
    pub provider: String,
    pub model: String,
    pub input_micro_usd_per_mtok: i64,
    pub output_micro_usd_per_mtok: i64,
    pub cached_input_micro_usd_per_mtok: Option<i64>,
    pub effective_from: i64,
}

impl From<PriceRow> for PriceRowDto {
    fn from(row: PriceRow) -> Self {
        Self {
            provider: row.provider,
            model: row.model,
            input_micro_usd_per_mtok: row.input_micro_usd_per_mtok,
            output_micro_usd_per_mtok: row.output_micro_usd_per_mtok,
            cached_input_micro_usd_per_mtok: row.cached_input_micro_usd_per_mtok,
            effective_from: row.effective_from,
        }
    }
}

impl From<PriceRowDto> for PriceRow {
    fn from(row: PriceRowDto) -> Self {
        Self {
            provider: row.provider,
            model: row.model,
            input_micro_usd_per_mtok: row.input_micro_usd_per_mtok,
            output_micro_usd_per_mtok: row.output_micro_usd_per_mtok,
            cached_input_micro_usd_per_mtok: row.cached_input_micro_usd_per_mtok,
            effective_from: row.effective_from,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct UsageInputDto {
    pub project_id: String,
    pub task_id: Option<String>,
    pub stage_id: Option<String>,
    pub agent_id: Option<String>,
    pub provider: String,
    pub model: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cached_tokens: Option<i64>,
    pub cost_micro_usd: Option<i64>,
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BudgetAlertDto {
    pub budget_id: String,
    pub scope: String,
    pub scope_id: String,
    pub threshold_pct: i64,
    pub used_cost_micro_usd: i64,
    pub cost_limit_micro_usd: Option<i64>,
    pub action: String,
}

impl From<BudgetAlert> for BudgetAlertDto {
    fn from(alert: BudgetAlert) -> Self {
        Self {
            budget_id: alert.budget_id,
            scope: alert.scope,
            scope_id: alert.scope_id,
            threshold_pct: alert.threshold_pct,
            used_cost_micro_usd: alert.used_cost_micro_usd,
            cost_limit_micro_usd: alert.cost_limit_micro_usd,
            action: alert.action.as_str().to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BudgetEnforcementErrorDto {
    pub budget_id: String,
    pub scope: String,
    pub scope_id: String,
    pub action: String,
    pub error: String,
}

impl From<BudgetEnforcementError> for BudgetEnforcementErrorDto {
    fn from(err: BudgetEnforcementError) -> Self {
        Self {
            budget_id: err.budget_id,
            scope: err.scope,
            scope_id: err.scope_id,
            action: err.action.as_str().to_string(),
            error: err.error,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct UsageOutcomeDto {
    pub usage_id: String,
    pub cost_micro_usd: i64,
    pub warnings: Vec<BudgetAlertDto>,
    pub breaches: Vec<BudgetAlertDto>,
    pub enforcement_errors: Vec<BudgetEnforcementErrorDto>,
}

impl From<UsageOutcome> for UsageOutcomeDto {
    fn from(outcome: UsageOutcome) -> Self {
        Self {
            usage_id: outcome.usage_id,
            cost_micro_usd: outcome.cost_micro_usd,
            warnings: outcome.warnings.into_iter().map(Into::into).collect(),
            breaches: outcome.breaches.into_iter().map(Into::into).collect(),
            enforcement_errors: outcome
                .enforcement_errors
                .into_iter()
                .map(Into::into)
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BudgetUsageDto {
    pub budget: BudgetDto,
    pub used_tokens: i64,
    pub used_cost_micro_usd: i64,
}

impl From<BudgetUsage> for BudgetUsageDto {
    fn from(usage: BudgetUsage) -> Self {
        Self {
            budget: usage.budget.into(),
            used_tokens: usage.used_tokens,
            used_cost_micro_usd: usage.used_cost_micro_usd,
        }
    }
}

#[tauri::command]
pub async fn budget_list(state: State<'_, Arc<Hub>>) -> Result<Vec<BudgetDto>, HubError> {
    super::hub_blocking(&state, |hub| {
        Ok(cost::budget_list(hub)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

/// Human-only: create or update a budget (upsert by scope + scopeId).
#[tauri::command]
pub async fn budget_set(
    state: State<'_, Arc<Hub>>,
    input: BudgetInputDto,
) -> Result<BudgetDto, HubError> {
    let scope: BudgetScope = input.scope.parse().map_err(|_| HubError::InvalidInput {
        field: Some("scope".into()),
        message: "scope must be task, stage or project".into(),
    })?;
    let action: OverLimitAction =
        input
            .over_limit_action
            .parse()
            .map_err(|_| HubError::InvalidInput {
                field: Some("over_limit_action".into()),
                message: "over_limit_action must be pause_task, pause_project or notify".into(),
            })?;
    let id = input
        .id
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(|| format!("budget-{}-{}", scope.as_str(), input.scope_id));
    super::hub_blocking(&state, move |hub| {
        let saved = cost::budget_set(
            hub,
            Budget {
                id,
                scope,
                scope_id: input.scope_id,
                token_limit: input.token_limit,
                cost_limit_micro_usd: input.cost_limit_micro_usd,
                warn_threshold_pct: input.warn_threshold_pct.unwrap_or(80),
                over_limit_action: action,
            },
        )?;
        Ok(saved.into())
    })
    .await
}

#[tauri::command]
pub async fn price_table_list(state: State<'_, Arc<Hub>>) -> Result<Vec<PriceRowDto>, HubError> {
    super::hub_blocking(&state, |hub| {
        Ok(cost::price_table_rows(hub)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

/// Human-only: add or replace a price row (estimates; editable from the UI).
#[tauri::command]
pub async fn price_table_set(state: State<'_, Arc<Hub>>, row: PriceRowDto) -> Result<(), HubError> {
    super::hub_blocking(&state, move |hub| cost::price_table_set(hub, row.into())).await
}

/// Report usage and evaluate all applicable budgets. `report_usage` is a
/// deliberate Phase 2 addition so the cost guard is exercisable before real
/// telemetry exists.
#[tauri::command]
pub async fn report_usage(
    state: State<'_, Arc<Hub>>,
    input: UsageInputDto,
) -> Result<UsageOutcomeDto, HubError> {
    let project_id: ProjectId = input
        .project_id
        .parse()
        .map_err(|_| HubError::InvalidInput {
            field: Some("projectId".into()),
            message: "not a valid project id".into(),
        })?;
    let task_id: Option<TaskId> = match input.task_id {
        Some(raw) => Some(raw.parse().map_err(|_| HubError::InvalidInput {
            field: Some("taskId".into()),
            message: "not a valid task id".into(),
        })?),
        None => None,
    };
    let stage_id: Option<StageId> = match input.stage_id {
        Some(raw) => Some(raw.parse().map_err(|_| HubError::InvalidInput {
            field: Some("stageId".into()),
            message: "not a valid stage id".into(),
        })?),
        None => None,
    };
    super::hub_blocking(&state, move |hub| {
        let outcome = cost::report_usage(
            hub,
            UsageInput {
                project_id,
                task_id,
                stage_id,
                agent_id: input.agent_id,
                provider: input.provider,
                model: input.model,
                input_tokens: input.input_tokens,
                output_tokens: input.output_tokens,
                cached_tokens: input.cached_tokens.unwrap_or(0),
                cost_micro_usd: input.cost_micro_usd,
                source: input.source.unwrap_or_else(|| "manual".into()),
            },
        )?;
        Ok(outcome.into())
    })
    .await
}

/// Budgets with current usage, for the cost meters.
#[tauri::command]
pub async fn cost_meters(state: State<'_, Arc<Hub>>) -> Result<Vec<BudgetUsageDto>, HubError> {
    super::hub_blocking(&state, |hub| {
        Ok(cost::budget_usage_list(hub)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}
