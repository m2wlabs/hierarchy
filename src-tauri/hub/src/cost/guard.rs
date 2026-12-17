//! Budget evaluation and circuit breakers.
//!
//! Accounting and evaluation happen inside the caller's transaction. A breach
//! records an alert and returns the action; the state change itself is applied
//! afterwards through `apply_event`, so task state still has one writer.

use std::str::FromStr;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::json;

use crate::Hub;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::ids::{ProjectId, StageId, TaskId};
use crate::settings::{self, Scope as SettingScope};
use crate::state::{EventInput, TaskEvent};
use crate::task::repo as task_repo;

pub const DEFAULT_TASK_COST_KEY: &str = "budgets.default_task_cost_micro_usd";
pub const DEFAULT_STAGE_COST_KEY: &str = "budgets.default_stage_cost_micro_usd";
pub const DEFAULT_PROJECT_COST_KEY: &str = "budgets.default_project_cost_micro_usd";
pub const DEFAULT_WARN_PCT_KEY: &str = "budgets.default_warn_threshold_pct";
pub const DEFAULT_ACTION_KEY: &str = "budgets.default_over_limit_action";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetScope {
    Task,
    Stage,
    Project,
}

impl BudgetScope {
    pub fn as_str(self) -> &'static str {
        match self {
            BudgetScope::Task => "task",
            BudgetScope::Stage => "stage",
            BudgetScope::Project => "project",
        }
    }
}

impl FromStr for BudgetScope {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "task" => Ok(BudgetScope::Task),
            "stage" => Ok(BudgetScope::Stage),
            "project" => Ok(BudgetScope::Project),
            other => Err(format!("unknown budget scope '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverLimitAction {
    PauseTask,
    PauseProject,
    Notify,
}

impl OverLimitAction {
    pub fn as_str(self) -> &'static str {
        match self {
            OverLimitAction::PauseTask => "pause_task",
            OverLimitAction::PauseProject => "pause_project",
            OverLimitAction::Notify => "notify",
        }
    }
}

impl FromStr for OverLimitAction {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "pause_task" => Ok(OverLimitAction::PauseTask),
            "pause_project" => Ok(OverLimitAction::PauseProject),
            "notify" => Ok(OverLimitAction::Notify),
            other => Err(format!("unknown over-limit action '{other}'")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Budget {
    pub id: String,
    pub scope: BudgetScope,
    pub scope_id: String,
    pub token_limit: Option<i64>,
    pub cost_limit_micro_usd: Option<i64>,
    pub warn_threshold_pct: i64,
    pub over_limit_action: OverLimitAction,
}

#[derive(Debug, Clone)]
pub struct UsageInput {
    pub project_id: ProjectId,
    pub task_id: Option<TaskId>,
    pub stage_id: Option<StageId>,
    pub agent_id: Option<String>,
    pub provider: String,
    pub model: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cached_tokens: i64,
    /// Provider-reported cost; otherwise computed from the price table.
    pub cost_micro_usd: Option<i64>,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetAlert {
    pub budget_id: String,
    pub scope: String,
    pub scope_id: String,
    pub threshold_pct: i64,
    pub used_cost_micro_usd: i64,
    pub cost_limit_micro_usd: Option<i64>,
    pub action: OverLimitAction,
}

#[derive(Debug, Clone)]
pub struct UsageOutcome {
    pub usage_id: String,
    pub cost_micro_usd: i64,
    /// Threshold alerts that fired for the first time.
    pub warnings: Vec<BudgetAlert>,
    /// 100% breaches that fired for the first time.
    pub breaches: Vec<BudgetAlert>,
}

/// Store a usage event and evaluate all applicable budgets, all in one
/// transaction. Does not change task/project state (see [`report_usage`]).
pub fn record_usage(hub: &Hub, input: UsageInput) -> HubResult<UsageOutcome> {
    if input.input_tokens < 0 || input.output_tokens < 0 || input.cached_tokens < 0 {
        return Err(HubError::InvalidInput {
            field: Some("tokens".into()),
            message: "token counts must not be negative".into(),
        });
    }
    let now = hub.clock().now_ms();

    let outcome = hub.db().write(|tx| record_usage_in_tx(tx, &input, now))?;

    for alert in &outcome.warnings {
        hub.events().publish(crate::events::HubEvent::new(
            now,
            "budget.warning",
            crate::events::EntityRef::new(alert.scope.clone(), alert.scope_id.clone()),
            json!({ "budget_id": alert.budget_id, "threshold_pct": alert.threshold_pct }),
        ));
    }
    Ok(outcome)
}

/// Record usage and apply any 100% breach actions (pause task/project/notify).
pub fn report_usage(hub: &Hub, input: UsageInput) -> HubResult<UsageOutcome> {
    let task_id = input.task_id;
    let project_id = input.project_id;
    let outcome = record_usage(hub, input)?;

    for breach in &outcome.breaches {
        match breach.action {
            OverLimitAction::PauseTask => {
                if let Some(task_id) = task_id {
                    let _ = hub.apply_event(
                        task_id,
                        TaskEvent::BudgetPause,
                        &crate::actor::Actor::system(),
                        EventInput {
                            reason: Some("budget".into()),
                            ..Default::default()
                        },
                    );
                }
            }
            OverLimitAction::PauseProject => {
                let now = hub.clock().now_ms();
                hub.db().write(|tx| {
                    tx.execute(
                        "UPDATE projects SET status = 'paused', paused_reason = 'budget' WHERE id = ?1 AND status = 'active'",
                        [project_id.to_string()],
                    )?;
                    audit::append(
                        tx,
                        AuditEntry::new(now, ActorType::System, "project.paused", "project")
                            .entity_id(project_id.to_string())
                            .project(project_id)
                            .payload(json!({ "reason": "budget", "budget_id": breach.budget_id })),
                    )?;
                    Ok(())
                })?;

                let tasks = hub.db().read(|conn| {
                    let mut stmt = conn.prepare(
                        "SELECT t.id FROM tasks t
                         JOIN phases ph ON ph.id = t.phase_id
                         JOIN stages s ON s.id = ph.stage_id
                         JOIN plan_versions pv ON pv.id = s.plan_version_id
                         WHERE pv.project_id = ?1 AND t.state NOT IN ('approved', 'blocked')",
                    )?;
                    let rows = stmt
                        .query_map([project_id.to_string()], |row| row.get::<_, String>(0))?
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(rows)
                })?;
                for raw in tasks {
                    if let Ok(task_id) = raw.parse::<TaskId>() {
                        let _ = hub.apply_event(
                            task_id,
                            TaskEvent::ProjectPause,
                            &crate::actor::Actor::system(),
                            EventInput {
                                reason: Some("project_paused".into()),
                                ..Default::default()
                            },
                        );
                    }
                }
                hub.events().publish(crate::events::HubEvent::new(
                    now,
                    "budget.paused",
                    crate::events::EntityRef::new("project", project_id.to_string()),
                    json!({ "budget_id": breach.budget_id }),
                ));
            }
            OverLimitAction::Notify => {}
        }
    }
    Ok(outcome)
}

/// Refuse a claim when the project is paused or a budget is exhausted.
pub fn ensure_can_claim(conn: &Connection, task: &crate::task::Task) -> HubResult<()> {
    let Some((project_id, status)) = task_repo::project_of_task(conn, task.id)? else {
        return Ok(());
    };
    if status == "paused" {
        return Err(HubError::ProjectPaused {
            project_id: project_id.to_string(),
        });
    }
    if status != "active" {
        return Ok(()); // the general project guard reports this
    }

    let stage_id: Option<String> = conn
        .query_row(
            "SELECT ph.stage_id FROM tasks t JOIN phases ph ON ph.id = t.phase_id WHERE t.id = ?1",
            [task.id.to_string()],
            |row| row.get(0),
        )
        .optional()?;

    let mut scopes = vec![(BudgetScope::Task, task.id.to_string())];
    if let Some(stage_id) = stage_id {
        scopes.push((BudgetScope::Stage, stage_id));
    }
    scopes.push((BudgetScope::Project, project_id.to_string()));

    for (scope, scope_id) in scopes {
        if let Some(budget) = budget_for(conn, scope, &scope_id)? {
            let (used_cost, used_tokens) = usage_totals(conn, scope, &scope_id)?;
            let over_cost = budget
                .cost_limit_micro_usd
                .is_some_and(|limit| used_cost >= limit);
            let over_tokens = budget.token_limit.is_some_and(|limit| used_tokens >= limit);
            if over_cost || over_tokens {
                return Err(HubError::BudgetExhausted {
                    scope: scope.as_str().to_string(),
                    scope_id,
                });
            }
        }
    }
    Ok(())
}

fn record_usage_in_tx(
    tx: &Transaction<'_>,
    input: &UsageInput,
    now: i64,
) -> HubResult<UsageOutcome> {
    let project_exists: i64 = tx.query_row(
        "SELECT count(*) FROM projects WHERE id = ?1",
        [input.project_id.to_string()],
        |row| row.get(0),
    )?;
    if project_exists == 0 {
        return Err(HubError::ProjectNotFound {
            id: input.project_id.to_string(),
        });
    }
    if let Some(task_id) = input.task_id
        && task_repo::get(tx, task_id)?.is_none()
    {
        return Err(HubError::TaskNotFound {
            id: task_id.to_string(),
        });
    }

    // Cost: explicit override wins, otherwise the price table.
    let cost = match input.cost_micro_usd {
        Some(cost) => {
            if cost < 0 {
                return Err(HubError::InvalidInput {
                    field: Some("cost_micro_usd".into()),
                    message: "cost must not be negative".into(),
                });
            }
            cost
        }
        None => {
            let price = super::prices::price_for(tx, &input.provider, &input.model, now)?
                .ok_or_else(|| HubError::PriceMissing {
                    provider: input.provider.clone(),
                    model: input.model.clone(),
                })?;
            super::prices::compute_cost(
                &price,
                input.input_tokens,
                input.output_tokens,
                input.cached_tokens,
            )
        }
    };

    let usage_id = crate::ids::UsageEventId::new().to_string();
    tx.execute(
        "INSERT INTO usage_events
            (id, project_id, stage_id, task_id, agent_id, provider, model, input_tokens,
             output_tokens, cached_tokens, cost_micro_usd, source, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            usage_id,
            input.project_id.to_string(),
            input.stage_id.map(|id| id.to_string()),
            input.task_id.map(|id| id.to_string()),
            input.agent_id,
            input.provider,
            input.model,
            input.input_tokens,
            input.output_tokens,
            input.cached_tokens,
            cost,
            input.source,
            now
        ],
    )?;
    audit::append(
        tx,
        AuditEntry::new(now, ActorType::Agent, "usage.recorded", "project")
            .entity_id(input.project_id.to_string())
            .project(input.project_id)
            .payload(json!({
                "taskId": input.task_id.map(|id| id.to_string()),
                "model": input.model,
                "costMicroUsd": cost,
            })),
    )?;

    let mut warnings = Vec::new();
    let mut breaches = Vec::new();

    let mut budgets = Vec::new();
    if let Some(task_id) = input.task_id
        && let Some(budget) = budget_for(tx, BudgetScope::Task, &task_id.to_string())?
    {
        budgets.push(budget);
    }
    if let Some(stage_id) = input.stage_id
        && let Some(budget) = budget_for(tx, BudgetScope::Stage, &stage_id.to_string())?
    {
        budgets.push(budget);
    }
    if let Some(budget) = budget_for(tx, BudgetScope::Project, &input.project_id.to_string())? {
        budgets.push(budget);
    }

    for budget in budgets {
        let (used_cost, used_tokens) = usage_totals(tx, budget.scope, &budget.scope_id)?;
        let pct = max_hit_pct(&budget, used_cost, used_tokens);

        if let Some(pct) = pct {
            if pct >= budget.warn_threshold_pct
                && fire_alert(
                    tx,
                    &budget,
                    budget.warn_threshold_pct,
                    now,
                    "budget.warning",
                )?
            {
                warnings.push(alert(&budget, budget.warn_threshold_pct, used_cost));
            }
            if pct >= 100 && fire_alert(tx, &budget, 100, now, "budget.exceeded")? {
                breaches.push(alert(&budget, 100, used_cost));
            }
        }
    }

    Ok(UsageOutcome {
        usage_id,
        cost_micro_usd: cost,
        warnings,
        breaches,
    })
}

fn alert(budget: &Budget, threshold: i64, used_cost: i64) -> BudgetAlert {
    BudgetAlert {
        budget_id: budget.id.clone(),
        scope: budget.scope.as_str().to_string(),
        scope_id: budget.scope_id.clone(),
        threshold_pct: threshold,
        used_cost_micro_usd: used_cost,
        cost_limit_micro_usd: budget.cost_limit_micro_usd,
        action: budget.over_limit_action,
    }
}

fn max_hit_pct(budget: &Budget, used_cost: i64, used_tokens: i64) -> Option<i64> {
    let cost = hit_pct(used_cost, budget.cost_limit_micro_usd);
    let tokens = hit_pct(used_tokens, budget.token_limit);
    match (cost, tokens) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

fn hit_pct(used: i64, limit: Option<i64>) -> Option<i64> {
    limit
        .filter(|limit| *limit > 0)
        .map(|limit| (i128::from(used) * 100 / i128::from(limit)) as i64)
}

fn fire_alert(
    tx: &Transaction<'_>,
    budget: &Budget,
    threshold: i64,
    now: i64,
    action: &str,
) -> HubResult<bool> {
    let inserted = tx.execute(
        "INSERT OR IGNORE INTO budget_alerts (budget_id, threshold_pct, fired_at)
         VALUES (?1, ?2, ?3)",
        params![budget.id, threshold, now],
    )?;
    if inserted == 1 {
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::System, action, "budget")
                .entity_id(budget.id.clone())
                .payload(json!({
                    "scope": budget.scope.as_str(),
                    "scopeId": budget.scope_id,
                    "thresholdPct": threshold,
                })),
        )?;
    }
    Ok(inserted == 1)
}

fn budget_for(conn: &Connection, scope: BudgetScope, scope_id: &str) -> HubResult<Option<Budget>> {
    Ok(conn
        .query_row(
            "SELECT id, scope, scope_id, token_limit, cost_limit_micro_usd,
                    warn_threshold_pct, over_limit_action
             FROM budgets WHERE scope = ?1 AND scope_id = ?2",
            params![scope.as_str(), scope_id],
            budget_from_row,
        )
        .optional()?)
}

fn usage_totals(conn: &Connection, scope: BudgetScope, scope_id: &str) -> HubResult<(i64, i64)> {
    let sql = match scope {
        BudgetScope::Task => {
            "SELECT coalesce(sum(cost_micro_usd), 0), coalesce(sum(input_tokens + output_tokens + cached_tokens), 0) FROM usage_events WHERE task_id = ?1"
        }
        BudgetScope::Stage => {
            "SELECT coalesce(sum(cost_micro_usd), 0), coalesce(sum(input_tokens + output_tokens + cached_tokens), 0) FROM usage_events WHERE stage_id = ?1"
        }
        BudgetScope::Project => {
            "SELECT coalesce(sum(cost_micro_usd), 0), coalesce(sum(input_tokens + output_tokens + cached_tokens), 0) FROM usage_events WHERE project_id = ?1"
        }
    };
    Ok(conn.query_row(sql, [scope_id], |row| Ok((row.get(0)?, row.get(1)?)))?)
}

fn budget_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Budget> {
    let scope_raw: String = row.get(1)?;
    let action_raw: String = row.get(6)?;
    Ok(Budget {
        id: row.get(0)?,
        scope: scope_raw.parse().map_err(|err: String| {
            rusqlite::Error::FromSqlConversionFailure(
                1,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
            )
        })?,
        scope_id: row.get(2)?,
        token_limit: row.get(3)?,
        cost_limit_micro_usd: row.get(4)?,
        warn_threshold_pct: row.get(5)?,
        over_limit_action: action_raw.parse().map_err(|err: String| {
            rusqlite::Error::FromSqlConversionFailure(
                6,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
            )
        })?,
    })
}

/// Un-pause a project after a budget breach (human action) and resume tasks
/// blocked by the pause.
pub fn project_resume(
    hub: &Hub,
    project_id: ProjectId,
    actor: &crate::actor::Actor,
) -> HubResult<()> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "resume project".into(),
            actor: actor.kind.as_str().into(),
        });
    }
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        let changed = tx.execute(
            "UPDATE projects SET status = 'active', paused_reason = NULL
             WHERE id = ?1 AND status = 'paused'",
            [project_id.to_string()],
        )?;
        if changed == 0 {
            return Err(HubError::InvalidInput {
                field: Some("project_id".into()),
                message: "project is not paused".into(),
            });
        }
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "project.resumed", "project")
                .entity_id(project_id.to_string())
                .project(project_id),
        )?;
        Ok(())
    })?;

    let blocked: Vec<String> = hub.db().read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT t.id FROM tasks t
             JOIN phases ph ON ph.id = t.phase_id
             JOIN stages s ON s.id = ph.stage_id
             JOIN plan_versions pv ON pv.id = s.plan_version_id
             WHERE pv.project_id = ?1 AND t.state = 'blocked'
               AND t.block_reason = 'project_paused'",
        )?;
        let rows = stmt
            .query_map([project_id.to_string()], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })?;
    for raw in blocked {
        if let Ok(task_id) = raw.parse::<TaskId>() {
            let _ = hub.apply_event(task_id, TaskEvent::Resume, actor, EventInput::default());
        }
    }
    Ok(())
}

/// Create or update a budget (human action).
pub fn budget_set(hub: &Hub, budget: Budget) -> HubResult<Budget> {
    if budget.warn_threshold_pct < 1 || budget.warn_threshold_pct > 100 {
        return Err(HubError::InvalidInput {
            field: Some("warn_threshold_pct".into()),
            message: "warn threshold must be 1-100".into(),
        });
    }
    let now = hub.clock().now_ms();
    let saved = hub.db().write(|tx| {
        tx.execute(
            "INSERT INTO budgets
                (id, scope, scope_id, token_limit, cost_limit_micro_usd, warn_threshold_pct,
                 over_limit_action)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(scope, scope_id) DO UPDATE SET
                token_limit = excluded.token_limit,
                cost_limit_micro_usd = excluded.cost_limit_micro_usd,
                warn_threshold_pct = excluded.warn_threshold_pct,
                over_limit_action = excluded.over_limit_action",
            params![
                budget.id,
                budget.scope.as_str(),
                budget.scope_id,
                budget.token_limit,
                budget.cost_limit_micro_usd,
                budget.warn_threshold_pct,
                budget.over_limit_action.as_str()
            ],
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "budget.updated", "budget")
                .entity_id(budget.id.clone())
                .payload(json!({
                    "scope": budget.scope.as_str(),
                    "scopeId": budget.scope_id,
                    "costLimit": budget.cost_limit_micro_usd,
                    "tokenLimit": budget.token_limit,
                })),
        )?;
        budget_for(tx, budget.scope, &budget.scope_id)?
            .ok_or_else(|| HubError::internal("budget disappeared after upsert"))
    })?;
    Ok(saved)
}

pub fn budget_list(hub: &Hub) -> HubResult<Vec<Budget>> {
    hub.db().read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, scope, scope_id, token_limit, cost_limit_micro_usd,
                    warn_threshold_pct, over_limit_action
             FROM budgets ORDER BY scope, scope_id",
        )?;
        let rows = stmt
            .query_map([], budget_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
}

/// Apply workspace-level default budgets when a plan is locked.
pub fn apply_default_budgets_in_tx(
    tx: &Transaction<'_>,
    project_id: ProjectId,
    plan: crate::ids::PlanVersionId,
) -> HubResult<()> {
    let read = |key: &str| -> HubResult<Option<serde_json::Value>> {
        settings::get_in_conn(tx, SettingScope::Computer, None, key)
    };
    let number = |key: &str| -> HubResult<Option<i64>> {
        Ok(match read(key)? {
            Some(serde_json::Value::Number(n)) => n.as_i64(),
            _ => None,
        })
    };

    let task_cost = number(DEFAULT_TASK_COST_KEY)?;
    let stage_cost = number(DEFAULT_STAGE_COST_KEY)?;
    let project_cost = number(DEFAULT_PROJECT_COST_KEY)?;
    if task_cost.is_none() && stage_cost.is_none() && project_cost.is_none() {
        return Ok(());
    }
    let warn = number(DEFAULT_WARN_PCT_KEY)?.unwrap_or(80).clamp(1, 100);
    let action = match read(DEFAULT_ACTION_KEY)? {
        Some(serde_json::Value::String(raw)) => raw.parse().unwrap_or(OverLimitAction::PauseTask),
        _ => OverLimitAction::PauseTask,
    };

    let insert = |scope: BudgetScope, scope_id: &str, cost: Option<i64>| -> HubResult<()> {
        if let Some(cost) = cost {
            tx.execute(
                "INSERT INTO budgets
                    (id, scope, scope_id, token_limit, cost_limit_micro_usd, warn_threshold_pct,
                     over_limit_action)
                 VALUES (?1, ?2, ?3, NULL, ?4, ?5, ?6)
                 ON CONFLICT(scope, scope_id) DO NOTHING",
                params![
                    crate::ids::BudgetId::new().to_string(),
                    scope.as_str(),
                    scope_id,
                    cost,
                    warn,
                    action.as_str()
                ],
            )?;
        }
        Ok(())
    };

    insert(BudgetScope::Project, &project_id.to_string(), project_cost)?;
    let stage_ids: Vec<String> = {
        let mut stmt = tx.prepare("SELECT id FROM stages WHERE plan_version_id = ?1")?;
        stmt.query_map([plan.to_string()], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    for stage_id in &stage_ids {
        insert(BudgetScope::Stage, stage_id, stage_cost)?;
    }
    let tasks: Vec<String> = {
        let mut stmt = tx.prepare(
            "SELECT t.id FROM tasks t
             JOIN phases ph ON ph.id = t.phase_id
             JOIN stages s ON s.id = ph.stage_id
             WHERE s.plan_version_id = ?1",
        )?;
        stmt.query_map([plan.to_string()], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    for task_id in &tasks {
        insert(BudgetScope::Task, task_id, task_cost)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
