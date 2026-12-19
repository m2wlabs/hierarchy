//! Hook evaluation engine: resolves the effective hook set for a task, applies
//! waivers, enforces a wall-clock budget and records `hook_runs`.

use std::collections::HashSet;
use std::time::Instant;

use rusqlite::Connection;
use serde_json::json;

use super::rules::{self, RuleContext};
use super::{Hook, HookBoundary, HookFinding, HookRun, HookRunId};
use crate::Hub;
use crate::error::HubResult;
use crate::events::{EntityRef, HubEvent};
use crate::evidence::diff::TaskDiffData;
use crate::evidence::store::Evidence;
use crate::ids::TaskId;
use crate::task::Task;

pub const DEFAULT_HOOK_BUDGET_MS: u64 = 500;

pub struct EvaluationInput<'a> {
    pub task: &'a Task,
    pub attempt_id: Option<&'a str>,
    pub boundary: HookBoundary,
    pub diff: Option<&'a TaskDiffData>,
    pub evidence: &'a [Evidence],
}

#[derive(Debug, Clone, Default)]
pub struct EvaluationReport {
    pub findings: Vec<HookFinding>,
    pub blocked: bool,
    pub runs: Vec<HookRun>,
}

struct TaskScopes {
    project: Option<String>,
    plan: Option<String>,
    stage: Option<String>,
    phase: Option<String>,
    task: String,
}

fn task_scopes(conn: &Connection, task: &Task) -> HubResult<TaskScopes> {
    use rusqlite::OptionalExtension;
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT s.id, pv.id FROM phases ph
             JOIN stages s ON s.id = ph.stage_id
             JOIN plan_versions pv ON pv.id = s.plan_version_id
             WHERE ph.id = ?1",
            [task.phase_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let project: Option<String> = conn
        .query_row(
            "SELECT pv.project_id FROM phases ph
             JOIN stages s ON s.id = ph.stage_id
             JOIN plan_versions pv ON pv.id = s.plan_version_id
             WHERE ph.id = ?1",
            [task.phase_id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let (stage, plan) = row.unwrap_or_default();
    Ok(TaskScopes {
        project,
        plan: if plan.is_empty() { None } else { Some(plan) },
        stage: if stage.is_empty() { None } else { Some(stage) },
        phase: Some(task.phase_id.to_string()),
        task: task.id.to_string(),
    })
}

fn effective_hooks(
    conn: &Connection,
    task_id: TaskId,
    boundary: HookBoundary,
) -> HubResult<Vec<Hook>> {
    use super::hook_from_row;
    let task = crate::task::repo::get(conn, task_id)?.ok_or_else(|| {
        crate::error::HubError::TaskNotFound {
            id: task_id.to_string(),
        }
    })?;
    let scopes = task_scopes(conn, &task)?;
    let sql = "SELECT id, scope, scope_ref, boundary, rule_type, params_json, action, severity,
                      source, enabled, version, created_by, created_at, updated_at
               FROM hooks
               WHERE enabled = 1 AND boundary = ?1 AND (
                   (scope = 'global' AND scope_ref IS NULL)
                   OR (scope = 'project' AND scope_ref = ?2)
                   OR (scope = 'plan' AND scope_ref = ?3)
                   OR (scope = 'stage' AND scope_ref = ?4)
                   OR (scope = 'phase' AND scope_ref = ?5)
                   OR (scope = 'task' AND scope_ref = ?6)
               )
               ORDER BY CASE scope
                   WHEN 'task' THEN 0 WHEN 'phase' THEN 1 WHEN 'stage' THEN 2
                   WHEN 'project' THEN 3 WHEN 'plan' THEN 4 ELSE 5 END, id";
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt
        .query_map(
            rusqlite::params![
                boundary.as_str(),
                scopes.project,
                scopes.plan,
                scopes.stage,
                scopes.phase,
                scopes.task
            ],
            hook_from_row,
        )?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn waived_hooks(conn: &Connection, task_id: TaskId) -> HubResult<HashSet<String>> {
    let mut stmt =
        conn.prepare("SELECT hook_id, task_id, scope, scope_ref FROM policy_exceptions")?;
    let mut stmt2 = conn.prepare("SELECT scope, scope_ref FROM hooks WHERE id = ?1")?;
    let task = crate::task::repo::get(conn, task_id)?;
    let mut waived = HashSet::new();
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (hook_id, waiver_task, scope, scope_ref) in rows {
        if waiver_task.as_deref() == Some(task_id.to_string().as_str()) {
            waived.insert(hook_id);
            continue;
        }
        if let Some(scope) = scope {
            let hook_scope: Option<(String, Option<String>)> = stmt2
                .query_row([&hook_id], |row| Ok((row.get(0)?, row.get(1)?)))
                .ok();
            if let Some((hook_scope, hook_ref)) = hook_scope
                && hook_scope == scope
                && (scope_ref.is_none() || scope_ref == hook_ref)
            {
                waived.insert(hook_id);
            }
        }
    }
    let _ = task;
    Ok(waived)
}

fn hook_budget_ms(conn: &Connection) -> u64 {
    match crate::settings::get_in_conn(
        conn,
        crate::settings::Scope::Computer,
        None,
        "hooks.evaluation_budget_ms",
    ) {
        Ok(Some(serde_json::Value::Number(n))) => n
            .as_u64()
            .unwrap_or(DEFAULT_HOOK_BUDGET_MS)
            .clamp(1, 60_000),
        _ => DEFAULT_HOOK_BUDGET_MS,
    }
}

pub fn evaluate_hooks(
    hub: &Hub,
    input: &EvaluationInput<'_>,
    dry_run: bool,
) -> HubResult<EvaluationReport> {
    let now = hub.clock().now_ms();
    let (hooks, waived, budget_ms, browser_health) = hub.db().read(|conn| {
        let (fact_count, console_errors, failed_requests) =
            crate::browser::host_facts::task_browser_health_in_conn(conn, input.task.id)?;
        Ok((
            effective_hooks(conn, input.task.id, input.boundary)?,
            waived_hooks(conn, input.task.id)?,
            hook_budget_ms(conn),
            rules::BrowserHealthContext {
                fact_count,
                console_errors,
                failed_requests,
            },
        ))
    })?;

    let mut report = EvaluationReport::default();
    for hook in hooks {
        // after_complete hooks are non-blocking kinds only.
        if input.boundary == HookBoundary::AfterComplete && hook.action.is_blocking() {
            continue;
        }
        let run_id = HookRunId::new();
        if waived.contains(&hook.id.to_string()) {
            let run = HookRun {
                id: run_id,
                hook_id: hook.id.to_string(),
                hook_version: hook.version,
                task_id: input.task.id,
                attempt_id: input.attempt_id.map(str::to_string),
                boundary: input.boundary,
                outcome: "waived".into(),
                findings_json: "[]".into(),
                created_at: now,
            };
            if !dry_run {
                insert_run(hub, &run)?;
            }
            report.runs.push(run);
            continue;
        }

        let started = Instant::now();
        let parsed_params: serde_json::Value =
            serde_json::from_str(&hook.params_json).unwrap_or(serde_json::Value::Null);
        let rule = match rules::parse_rule(hook.rule_type, &parsed_params) {
            Ok(rule) => rule,
            Err(err) => {
                let finding = HookFinding {
                    hook_id: hook.id.to_string(),
                    hook_version: hook.version,
                    rule_type: hook.rule_type.as_str().to_string(),
                    action: hook.action.as_str().to_string(),
                    severity: hook.severity.as_str().to_string(),
                    message: format!("hook definition is invalid: {err}"),
                    paths: vec![],
                };
                let run = HookRun {
                    id: run_id,
                    hook_id: hook.id.to_string(),
                    hook_version: hook.version,
                    task_id: input.task.id,
                    attempt_id: input.attempt_id.map(str::to_string),
                    boundary: input.boundary,
                    outcome: "error".into(),
                    findings_json: json!([finding]).to_string(),
                    created_at: now,
                };
                report.findings.push(finding);
                report.blocked = true;
                if !dry_run {
                    insert_run(hub, &run)?;
                }
                report.runs.push(run);
                continue;
            }
        };

        let context = RuleContext {
            boundary: input.boundary,
            diff: input.diff,
            evidence: input.evidence,
            browser_health,
        };
        let violations = rule.evaluate(&context);
        let elapsed_ms = started.elapsed().as_millis() as u64;

        let (outcome, findings): (&str, Vec<HookFinding>) = if elapsed_ms > budget_ms {
            (
                "block",
                vec![HookFinding {
                    hook_id: hook.id.to_string(),
                    hook_version: hook.version,
                    rule_type: hook.rule_type.as_str().to_string(),
                    action: hook.action.as_str().to_string(),
                    severity: "critical".into(),
                    message: format!(
                        "hook evaluation exceeded its {budget_ms} ms budget and was blocked (hook.timeout)"
                    ),
                    paths: vec![],
                }],
            )
        } else if violations.is_empty() {
            ("pass", vec![])
        } else if hook.action.is_blocking() {
            (
                "block",
                violations
                    .into_iter()
                    .map(|violation| HookFinding {
                        hook_id: hook.id.to_string(),
                        hook_version: hook.version,
                        rule_type: hook.rule_type.as_str().to_string(),
                        action: hook.action.as_str().to_string(),
                        severity: hook.severity.as_str().to_string(),
                        message: violation.message,
                        paths: violation.paths,
                    })
                    .collect(),
            )
        } else {
            (
                "warn",
                violations
                    .into_iter()
                    .map(|violation| HookFinding {
                        hook_id: hook.id.to_string(),
                        hook_version: hook.version,
                        rule_type: hook.rule_type.as_str().to_string(),
                        action: hook.action.as_str().to_string(),
                        severity: hook.severity.as_str().to_string(),
                        message: violation.message,
                        paths: violation.paths,
                    })
                    .collect(),
            )
        };

        let run = HookRun {
            id: run_id,
            hook_id: hook.id.to_string(),
            hook_version: hook.version,
            task_id: input.task.id,
            attempt_id: input.attempt_id.map(str::to_string),
            boundary: input.boundary,
            outcome: outcome.to_string(),
            findings_json: json!(findings).to_string(),
            created_at: now,
        };
        if !dry_run {
            insert_run(hub, &run)?;
            if outcome == "block" || outcome == "error" {
                hub.events().publish(HubEvent::new(
                    now,
                    "hook.blocked",
                    EntityRef::new("hook", hook.id.to_string()),
                    json!({
                        "taskId": input.task.id.to_string(),
                        "boundary": input.boundary.as_str(),
                        "ruleType": hook.rule_type.as_str(),
                        "findings": findings,
                    }),
                ));
            } else if outcome == "warn" {
                hub.events().publish(HubEvent::new(
                    now,
                    "hook.fired",
                    EntityRef::new("hook", hook.id.to_string()),
                    json!({
                        "taskId": input.task.id.to_string(),
                        "boundary": input.boundary.as_str(),
                        "action": hook.action.as_str(),
                        "findings": findings,
                    }),
                ));
            }
        }
        if outcome == "block" || outcome == "error" {
            report.blocked = true;
        }
        report.findings.extend(findings);
        report.runs.push(run);
    }
    Ok(report)
}

fn insert_run(hub: &Hub, run: &HookRun) -> HubResult<()> {
    hub.db().write(|tx| {
        tx.execute(
            "INSERT INTO hook_runs
                (id, hook_id, hook_version, task_id, attempt_id, boundary, outcome,
                 findings_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            rusqlite::params![
                run.id.to_string(),
                run.hook_id,
                run.hook_version,
                run.task_id.to_string(),
                run.attempt_id,
                run.boundary.as_str(),
                run.outcome,
                run.findings_json,
                run.created_at
            ],
        )?;
        Ok(())
    })
}

/// Evaluate `before_claim` hooks for a task (used by the claim transition).
pub fn check_before_claim(
    hub: &Hub,
    task: &Task,
    diff: Option<&TaskDiffData>,
) -> HubResult<EvaluationReport> {
    evaluate_hooks(
        hub,
        &EvaluationInput {
            task,
            attempt_id: None,
            boundary: HookBoundary::BeforeClaim,
            diff,
            evidence: &[],
        },
        false,
    )
}

/// `HookAction` helpers for after_complete evaluations.
pub fn run_after_complete(hub: &Hub, task_id: crate::ids::TaskId) -> HubResult<EvaluationReport> {
    let task = hub
        .db()
        .read(|conn| crate::task::repo::get(conn, task_id))?
        .ok_or_else(|| crate::error::HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    let evidence = hub
        .db()
        .read(|conn| crate::evidence::store::latest_for_task(conn, task_id))?;
    let diff = crate::evidence::diff::task_diff_data(hub, &task)?;
    evaluate_hooks(
        hub,
        &EvaluationInput {
            task: &task,
            attempt_id: None,
            boundary: HookBoundary::AfterComplete,
            diff: diff.as_ref(),
            evidence: &evidence,
        },
        false,
    )
}
