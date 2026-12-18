//! Declarative hook engine (Phase 3, decisions D12/D14/D15).
//!
//! Hooks are built-in rule definitions at lifecycle boundaries. They are
//! created by the plan (immutable once locked) or by the human (versioned,
//! disabled but never deleted). Every evaluation is recorded in `hook_runs`.

pub mod engine;
pub mod rules;
pub mod secrets;

use std::str::FromStr;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::{HookId, HookRunId, PolicyExceptionId, TaskId};

pub use engine::{EvaluationInput, EvaluationReport, evaluate_hooks};
pub use rules::{CompiledRule, RuleType};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookBoundary {
    BeforeClaim,
    BeforeComplete,
    BeforeReview,
    AfterComplete,
}

impl HookBoundary {
    pub const ALL: [HookBoundary; 4] = [
        HookBoundary::BeforeClaim,
        HookBoundary::BeforeComplete,
        HookBoundary::BeforeReview,
        HookBoundary::AfterComplete,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            HookBoundary::BeforeClaim => "before_claim",
            HookBoundary::BeforeComplete => "before_complete",
            HookBoundary::BeforeReview => "before_review",
            HookBoundary::AfterComplete => "after_complete",
        }
    }
}

impl FromStr for HookBoundary {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "before_claim" => Ok(HookBoundary::BeforeClaim),
            "before_complete" => Ok(HookBoundary::BeforeComplete),
            "before_review" => Ok(HookBoundary::BeforeReview),
            "after_complete" => Ok(HookBoundary::AfterComplete),
            other => Err(format!("unknown hook boundary '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookAction {
    Block,
    Warn,
    Notify,
    RequireEvidence,
}

impl HookAction {
    pub fn as_str(self) -> &'static str {
        match self {
            HookAction::Block => "block",
            HookAction::Warn => "warn",
            HookAction::Notify => "notify",
            HookAction::RequireEvidence => "require_evidence",
        }
    }

    pub fn is_blocking(self) -> bool {
        matches!(self, HookAction::Block | HookAction::RequireEvidence)
    }
}

impl FromStr for HookAction {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "block" => Ok(HookAction::Block),
            "warn" => Ok(HookAction::Warn),
            "notify" => Ok(HookAction::Notify),
            "require_evidence" => Ok(HookAction::RequireEvidence),
            other => Err(format!("unknown hook action '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookSeverity {
    Info,
    Warning,
    Critical,
}

impl HookSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            HookSeverity::Info => "info",
            HookSeverity::Warning => "warning",
            HookSeverity::Critical => "critical",
        }
    }
}

impl FromStr for HookSeverity {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "info" => Ok(HookSeverity::Info),
            "warning" => Ok(HookSeverity::Warning),
            "critical" => Ok(HookSeverity::Critical),
            other => Err(format!("unknown hook severity '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookScope {
    Global,
    Plan,
    Project,
    Stage,
    Phase,
    Task,
}

impl HookScope {
    pub const ALL: [HookScope; 6] = [
        HookScope::Global,
        HookScope::Plan,
        HookScope::Project,
        HookScope::Stage,
        HookScope::Phase,
        HookScope::Task,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            HookScope::Global => "global",
            HookScope::Plan => "plan",
            HookScope::Project => "project",
            HookScope::Stage => "stage",
            HookScope::Phase => "phase",
            HookScope::Task => "task",
        }
    }
}

impl FromStr for HookScope {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "global" => Ok(HookScope::Global),
            "plan" => Ok(HookScope::Plan),
            "project" => Ok(HookScope::Project),
            "stage" => Ok(HookScope::Stage),
            "phase" => Ok(HookScope::Phase),
            "task" => Ok(HookScope::Task),
            other => Err(format!("unknown hook scope '{other}'")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hook {
    pub id: HookId,
    pub scope: HookScope,
    pub scope_ref: Option<String>,
    pub boundary: HookBoundary,
    pub rule_type: RuleType,
    pub params_json: String,
    pub action: HookAction,
    pub severity: HookSeverity,
    pub source: String,
    pub enabled: bool,
    pub version: i64,
    pub created_by: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookInput {
    pub scope: HookScope,
    pub scope_ref: Option<String>,
    pub boundary: HookBoundary,
    pub rule_type: RuleType,
    pub params: serde_json::Value,
    pub action: HookAction,
    #[serde(default = "default_severity")]
    pub severity: HookSeverity,
}

fn default_severity() -> HookSeverity {
    HookSeverity::Warning
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookFinding {
    pub hook_id: String,
    pub hook_version: i64,
    pub rule_type: String,
    pub action: String,
    pub severity: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookRun {
    pub id: HookRunId,
    pub hook_id: String,
    pub hook_version: i64,
    pub task_id: TaskId,
    pub attempt_id: Option<String>,
    pub boundary: HookBoundary,
    pub outcome: String,
    pub findings_json: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyException {
    pub id: PolicyExceptionId,
    pub hook_id: String,
    pub task_id: Option<String>,
    pub scope: Option<String>,
    pub scope_ref: Option<String>,
    pub reason: String,
    pub created_by: String,
    pub created_at: i64,
}

const HOOK_COLUMNS: &str = "id, scope, scope_ref, boundary, rule_type, params_json, action, \
     severity, source, enabled, version, created_by, created_at, updated_at";

fn parse_text<T: FromStr<Err = String>>(raw: String, col: usize) -> rusqlite::Result<T> {
    raw.parse().map_err(|err: String| {
        rusqlite::Error::FromSqlConversionFailure(
            col,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
        )
    })
}

pub(crate) fn hook_from_row(row: &Row<'_>) -> rusqlite::Result<Hook> {
    Ok(Hook {
        id: row.get::<_, String>(0)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?,
        scope: parse_text(row.get(1)?, 1)?,
        scope_ref: row.get(2)?,
        boundary: parse_text(row.get(3)?, 3)?,
        rule_type: parse_text(row.get(4)?, 4)?,
        params_json: row.get(5)?,
        action: parse_text(row.get(6)?, 6)?,
        severity: parse_text(row.get(7)?, 7)?,
        source: row.get(8)?,
        enabled: row.get::<_, i64>(9)? != 0,
        version: row.get(10)?,
        created_by: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

pub fn get_hook(conn: &Connection, id: HookId) -> HubResult<Option<Hook>> {
    let sql = format!("SELECT {HOOK_COLUMNS} FROM hooks WHERE id = ?1");
    Ok(conn
        .query_row(&sql, [id.to_string()], hook_from_row)
        .optional()?)
}

pub fn list_hooks(hub: &Hub) -> HubResult<Vec<Hook>> {
    hub.db().read(list_hooks_in_conn)
}

pub fn list_hooks_in_conn(conn: &Connection) -> HubResult<Vec<Hook>> {
    let sql = format!("SELECT {HOOK_COLUMNS} FROM hooks ORDER BY created_at, id");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([], hook_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn hook_runs(hub: &Hub, task_id: TaskId) -> HubResult<Vec<HookRun>> {
    hub.db().read(|conn| hook_runs_in_conn(conn, task_id))
}

pub fn hook_runs_in_conn(conn: &Connection, task_id: TaskId) -> HubResult<Vec<HookRun>> {
    let mut stmt = conn.prepare(
        "SELECT id, hook_id, hook_version, task_id, attempt_id, boundary, outcome,
                findings_json, created_at
         FROM hook_runs WHERE task_id = ?1 ORDER BY created_at, id",
    )?;
    let rows = stmt
        .query_map([task_id.to_string()], |row| {
            Ok(HookRun {
                id: row.get::<_, String>(0)?.parse().map_err(|err| {
                    rusqlite::Error::FromSqlConversionFailure(
                        0,
                        rusqlite::types::Type::Text,
                        Box::new(err),
                    )
                })?,
                hook_id: row.get(1)?,
                hook_version: row.get(2)?,
                task_id: row.get::<_, String>(3)?.parse().map_err(|err| {
                    rusqlite::Error::FromSqlConversionFailure(
                        3,
                        rusqlite::types::Type::Text,
                        Box::new(err),
                    )
                })?,
                attempt_id: row.get(4)?,
                boundary: {
                    let raw: String = row.get(5)?;
                    raw.parse().map_err(|err: String| {
                        rusqlite::Error::FromSqlConversionFailure(
                            5,
                            rusqlite::types::Type::Text,
                            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
                        )
                    })?
                },
                outcome: row.get(6)?,
                findings_json: row.get(7)?,
                created_at: row.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn validate_scope_ref(
    conn: &Connection,
    scope: HookScope,
    scope_ref: Option<&str>,
) -> HubResult<()> {
    let required = scope != HookScope::Global;
    match (required, scope_ref) {
        (false, Some(_)) => Err(HubError::invalid_input(
            "global hooks must not have a scope_ref",
        )),
        (true, None) | (true, Some("")) => Err(HubError::invalid_input(format!(
            "{} hooks require a scope_ref",
            scope.as_str()
        ))),
        (false, None) => Ok(()),
        (true, Some(id)) => {
            let (table, col): (&str, &str) = match scope {
                HookScope::Plan => ("plan_versions", "id"),
                HookScope::Project => ("projects", "id"),
                HookScope::Stage => ("stages", "id"),
                HookScope::Phase => ("phases", "id"),
                HookScope::Task => ("tasks", "id"),
                HookScope::Global => unreachable!(),
            };
            let sql = format!("SELECT count(*) FROM {table} WHERE {col} = ?1");
            let exists: i64 = conn.query_row(&sql, [id], |row| row.get(0))?;
            if exists == 0 {
                return Err(HubError::invalid_input(format!(
                    "hook scope_ref '{id}' does not exist"
                )));
            }
            Ok(())
        }
    }
}

fn validate_input(conn: &Connection, input: &HookInput) -> HubResult<String> {
    validate_scope_ref(conn, input.scope, input.scope_ref.as_deref())?;
    rules::parse_rule(input.rule_type, &input.params)?;
    serde_json::to_string(&input.params).map_err(|err| HubError::invalid_input(err.to_string()))
}

fn require_human(actor: &Actor, action: &str) -> HubResult<()> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: action.to_string(),
            actor: actor.kind.as_str().to_string(),
        });
    }
    Ok(())
}

pub fn create_hook(hub: &Hub, input: HookInput, actor: &Actor) -> HubResult<Hook> {
    require_human(actor, "create hook")?;
    let now = hub.clock().now_ms();
    let hook = hub.db().write(|tx| {
        let params_json = validate_input(tx, &input)?;
        let hook = Hook {
            id: HookId::new(),
            scope: input.scope,
            scope_ref: input.scope_ref.clone(),
            boundary: input.boundary,
            rule_type: input.rule_type,
            params_json: params_json.clone(),
            action: input.action,
            severity: input.severity,
            source: "human".to_string(),
            enabled: true,
            version: 1,
            created_by: actor.id_str().map(str::to_string),
            created_at: now,
            updated_at: now,
        };
        tx.execute(
            "INSERT INTO hooks
                (id, scope, scope_ref, boundary, rule_type, params_json, action, severity,
                 source, enabled, version, created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'human', 1, 1, ?9, ?10, ?10)",
            params![
                hook.id.to_string(),
                hook.scope.as_str(),
                hook.scope_ref,
                hook.boundary.as_str(),
                hook.rule_type.as_str(),
                params_json,
                hook.action.as_str(),
                hook.severity.as_str(),
                hook.created_by,
                now
            ],
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, actor.kind.audit_type(), "hook.created", "hook")
                .entity_id(hook.id.to_string())
                .payload(json!({
                    "scope": hook.scope.as_str(),
                    "scopeRef": hook.scope_ref,
                    "boundary": hook.boundary.as_str(),
                    "ruleType": hook.rule_type.as_str(),
                    "action": hook.action.as_str(),
                })),
        )?;
        Ok(hook)
    })?;
    Ok(hook)
}

fn snapshot_json(hook: &Hook) -> String {
    json!({
        "id": hook.id.to_string(),
        "scope": hook.scope.as_str(),
        "scope_ref": hook.scope_ref,
        "boundary": hook.boundary.as_str(),
        "rule_type": hook.rule_type.as_str(),
        "params_json": hook.params_json,
        "action": hook.action.as_str(),
        "severity": hook.severity.as_str(),
        "source": hook.source,
        "enabled": hook.enabled,
        "version": hook.version,
    })
    .to_string()
}

pub fn update_hook(hub: &Hub, id: HookId, input: HookInput, actor: &Actor) -> HubResult<Hook> {
    require_human(actor, "update hook")?;
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        let current = get_hook(tx, id)?.ok_or_else(|| HubError::InvalidInput {
            field: Some("id".into()),
            message: format!("hook not found: {id}"),
        })?;
        if current.source != "human" {
            return Err(HubError::Forbidden {
                action: "edit a plan-sourced hook".into(),
                actor: "plan".into(),
            });
        }
        let params_json = validate_input(tx, &input)?;
        let history_id = crate::ids::HookRunId::new();
        tx.execute(
            "INSERT INTO hook_history (id, hook_id, version, snapshot_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                history_id.to_string(),
                id.to_string(),
                current.version,
                snapshot_json(&current),
                now
            ],
        )?;
        tx.execute(
            "UPDATE hooks SET scope = ?2, scope_ref = ?3, boundary = ?4, rule_type = ?5,
                params_json = ?6, action = ?7, severity = ?8, version = ?9, updated_at = ?10
             WHERE id = ?1",
            params![
                id.to_string(),
                input.scope.as_str(),
                input.scope_ref,
                input.boundary.as_str(),
                input.rule_type.as_str(),
                params_json,
                input.action.as_str(),
                input.severity.as_str(),
                current.version + 1,
                now
            ],
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, actor.kind.audit_type(), "hook.updated", "hook")
                .entity_id(id.to_string())
                .payload(json!({ "version": current.version + 1 })),
        )?;
        get_hook(tx, id)?.ok_or_else(|| HubError::internal("hook disappeared after update"))
    })
}

pub fn set_hook_enabled(hub: &Hub, id: HookId, enabled: bool, actor: &Actor) -> HubResult<Hook> {
    require_human(actor, "toggle hook")?;
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        let current = get_hook(tx, id)?.ok_or_else(|| HubError::InvalidInput {
            field: Some("id".into()),
            message: format!("hook not found: {id}"),
        })?;
        if current.source != "human" {
            return Err(HubError::Forbidden {
                action: "disable a plan-sourced hook".into(),
                actor: "plan".into(),
            });
        }
        tx.execute(
            "INSERT INTO hook_history (id, hook_id, version, snapshot_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                HookRunId::new().to_string(),
                id.to_string(),
                current.version,
                snapshot_json(&current),
                now
            ],
        )?;
        tx.execute(
            "UPDATE hooks SET enabled = ?2, version = ?3, updated_at = ?4 WHERE id = ?1",
            params![
                id.to_string(),
                if enabled { 1 } else { 0 },
                current.version + 1,
                now
            ],
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, actor.kind.audit_type(), "hook.toggled", "hook")
                .entity_id(id.to_string())
                .payload(json!({ "enabled": enabled, "version": current.version + 1 })),
        )?;
        get_hook(tx, id)?.ok_or_else(|| HubError::internal("hook disappeared after toggle"))
    })
}

/// Human-only waiver: inserts a `policy_exceptions` row and audits it.
/// Leaders and agents can never waive hooks (decision D15).
pub fn waive_hook(
    hub: &Hub,
    hook_id: HookId,
    task_id: Option<TaskId>,
    scope: Option<&str>,
    scope_ref: Option<&str>,
    reason: &str,
    actor: &Actor,
) -> HubResult<PolicyException> {
    require_human(actor, "waive hook")?;
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("reason".into()),
            message: "a waiver requires a non-empty reason".into(),
        });
    }
    if task_id.is_none() && scope.is_none() {
        return Err(HubError::InvalidInput {
            field: Some("task_id".into()),
            message: "a waiver needs a task_id or a scope".into(),
        });
    }
    let now = hub.clock().now_ms();
    let exception = hub.db().write(|tx| {
        let hook = get_hook(tx, hook_id)?.ok_or_else(|| HubError::InvalidInput {
            field: Some("hook_id".into()),
            message: format!("hook not found: {hook_id}"),
        })?;
        if let Some(task_id) = task_id {
            let exists: i64 = tx.query_row(
                "SELECT count(*) FROM tasks WHERE id = ?1",
                [task_id.to_string()],
                |row| row.get(0),
            )?;
            if exists == 0 {
                return Err(HubError::TaskNotFound {
                    id: task_id.to_string(),
                });
            }
        }
        if let Some(scope) = scope {
            HookScope::from_str(scope).map_err(|_| HubError::InvalidInput {
                field: Some("scope".into()),
                message: format!("unknown hook scope '{scope}'"),
            })?;
        }
        let exception = PolicyException {
            id: PolicyExceptionId::new(),
            hook_id: hook_id.to_string(),
            task_id: task_id.map(|id| id.to_string()),
            scope: scope.map(str::to_string),
            scope_ref: scope_ref.map(str::to_string),
            reason: reason.to_string(),
            created_by: actor.id_str().unwrap_or("human").to_string(),
            created_at: now,
        };
        tx.execute(
            "INSERT INTO policy_exceptions
                (id, hook_id, task_id, scope, scope_ref, reason, created_by, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                exception.id.to_string(),
                exception.hook_id,
                exception.task_id,
                exception.scope,
                exception.scope_ref,
                exception.reason,
                exception.created_by,
                now
            ],
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, actor.kind.audit_type(), "hook.waived", "hook")
                .entity_id(hook_id.to_string())
                .payload(json!({
                    "ruleType": hook.rule_type.as_str(),
                    "taskId": task_id.map(|id| id.to_string()),
                    "scope": scope,
                    "scopeRef": scope_ref,
                    "reason": reason,
                })),
        )?;
        Ok(exception)
    })?;
    let mut event = HubEvent::new(
        now,
        "hook.waived",
        EntityRef::new("hook", hook_id.to_string()),
        json!({
            "taskId": task_id.map(|id| id.to_string()),
            "scope": scope,
            "reason": reason,
        }),
    );
    if let Some(task_id) = task_id {
        event = event.entity_project(task_id, hub);
    }
    hub.events().publish(event);
    Ok(exception)
}

trait EventProjectExt {
    fn entity_project(self, task_id: TaskId, hub: &Hub) -> Self;
}

impl EventProjectExt for HubEvent {
    fn entity_project(mut self, task_id: TaskId, hub: &Hub) -> Self {
        if let Ok(Some((project_id, _))) = hub
            .db()
            .read(|conn| crate::task::repo::project_of_task(conn, task_id))
        {
            self = self.project(project_id.to_string());
        }
        self
    }
}

/// Plan-sourced hooks are inserted inside the plan import transaction.
pub fn insert_plan_hooks_in_tx(
    tx: &Connection,
    plan_version_id: crate::ids::PlanVersionId,
    hooks: &[crate::plan::model::PlanHookDraft],
    task_by_key: &std::collections::HashMap<String, TaskId>,
    now: i64,
) -> HubResult<()> {
    for draft in hooks {
        let boundary: HookBoundary =
            draft
                .boundary
                .parse()
                .map_err(|err: String| HubError::InvalidInput {
                    field: Some("hooks.boundary".into()),
                    message: err,
                })?;
        let rule_type: RuleType =
            draft
                .rule_type
                .parse()
                .map_err(|err: String| HubError::InvalidInput {
                    field: Some("hooks.rule_type".into()),
                    message: err,
                })?;
        let action: HookAction =
            draft
                .action
                .parse()
                .map_err(|err: String| HubError::InvalidInput {
                    field: Some("hooks.action".into()),
                    message: err,
                })?;
        let severity: HookSeverity = match draft.severity.as_deref() {
            Some(raw) => raw.parse().map_err(|err: String| HubError::InvalidInput {
                field: Some("hooks.severity".into()),
                message: err,
            })?,
            None => HookSeverity::Warning,
        };
        rules::parse_rule(rule_type, &draft.params)?;
        let (scope, scope_ref) = match draft.scope.as_str() {
            "plan" => (HookScope::Plan, plan_version_id.to_string()),
            "task" => {
                let key = draft.task_key.as_deref().ok_or_else(|| {
                    HubError::invalid_input("task-scoped plan hooks need a task_key")
                })?;
                let task_id = task_by_key.get(key).ok_or_else(|| {
                    HubError::invalid_input(format!(
                        "plan hook references unknown task key '{key}'"
                    ))
                })?;
                (HookScope::Task, task_id.to_string())
            }
            other => {
                return Err(HubError::invalid_input(format!(
                    "plan hooks only support scope 'plan' or 'task', got '{other}'"
                )));
            }
        };
        let id = HookId::new();
        tx.execute(
            "INSERT INTO hooks
                (id, scope, scope_ref, boundary, rule_type, params_json, action, severity,
                 source, enabled, version, created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'plan', 1, 1, 'plan', ?9, ?9)",
            params![
                id.to_string(),
                scope.as_str(),
                scope_ref,
                boundary.as_str(),
                rule_type.as_str(),
                serde_json::to_string(&draft.params)
                    .map_err(|err| HubError::invalid_input(err.to_string()))?,
                action.as_str(),
                severity.as_str(),
                now
            ],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
