use std::sync::Arc;

use rusqlite::params;

use super::*;
use crate::actor::Actor;
use crate::clock::FakeClock;
use crate::db::Db;
use crate::ids::{ProjectId, StageId, TaskId, WorkspaceId};
use crate::plan::{self, PlanDraft};
use crate::security::{MemoryStore, Secret};
use crate::state::{EventInput, TaskEvent, TaskState};
use crate::tier::Tier;

fn test_hub() -> Hub {
    let db = Db::open_in_memory(&Secret::new([12u8; 32])).unwrap();
    db.migrate(0).unwrap();
    Hub::new(
        db,
        Arc::new(FakeClock::new(1_000)),
        Box::new(MemoryStore::new()),
        std::env::temp_dir(),
    )
}

struct Seeded {
    hub: Hub,
    project: ProjectId,
    task: TaskId,
    stage: StageId,
}

fn seed() -> Seeded {
    let hub = test_hub();
    let workspace_id = WorkspaceId::new();
    let project_id = ProjectId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO workspaces (id, name, status, created_at, updated_at) VALUES (?1, 'ws', 'active', 0, 0)",
                [workspace_id.to_string()],
            )?;
            tx.execute(
                "INSERT INTO projects (id, workspace_id, name, slug, status, created_at, updated_at)
                 VALUES (?1, ?2, 'proj', 'proj', 'active', 0, 0)",
                params![project_id.to_string(), workspace_id.to_string()],
            )?;
            Ok(())
        })
        .unwrap();

    let draft: PlanDraft =
        serde_json::from_str(include_str!("../../../fixtures/plan-v1.json")).unwrap();
    let imported = plan::import(&hub, project_id, draft).unwrap();
    plan::lock(&hub, imported.plan_version_id, "owner").unwrap();

    let (task, stage): (String, String) = hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT t.id, ph.stage_id FROM tasks t JOIN phases ph ON ph.id = t.phase_id
                 ORDER BY t.created_at LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .unwrap();

    Seeded {
        hub,
        project: project_id,
        task: task.parse().unwrap(),
        stage: stage.parse().unwrap(),
    }
}

fn usage(seeded: &Seeded, cost: i64) -> UsageInput {
    UsageInput {
        project_id: seeded.project,
        task_id: Some(seeded.task),
        stage_id: Some(seeded.stage),
        agent_id: None,
        provider: "test".into(),
        model: "test-model".into(),
        input_tokens: 0,
        output_tokens: 0,
        cached_tokens: 0,
        cost_micro_usd: Some(cost),
        source: "test".into(),
    }
}

fn budget(
    scope: BudgetScope,
    scope_id: String,
    cost_limit: i64,
    action: OverLimitAction,
) -> Budget {
    Budget {
        id: crate::ids::BudgetId::new().to_string(),
        scope,
        scope_id,
        token_limit: None,
        cost_limit_micro_usd: Some(cost_limit),
        warn_threshold_pct: 80,
        over_limit_action: action,
    }
}

#[test]
fn seeded_price_table_is_queryable_and_updatable() {
    let hub = test_hub();
    hub.db()
        .read(|conn| {
            let rows = super::super::prices::price_table_list(conn)?;
            assert!(!rows.is_empty());
            let price = super::super::prices::price_for(conn, "anthropic", "claude-sonnet-4", 0)?;
            assert_eq!(price.unwrap().input_micro_usd_per_mtok, 3_000_000);
            Ok(())
        })
        .unwrap();

    super::super::prices::price_table_set(
        &hub,
        super::super::prices::PriceRow {
            provider: "custom".into(),
            model: "local".into(),
            input_micro_usd_per_mtok: 1,
            output_micro_usd_per_mtok: 2,
            cached_input_micro_usd_per_mtok: None,
            effective_from: 0,
        },
    )
    .unwrap();
    let price = hub
        .db()
        .read(|conn| super::super::prices::price_for(conn, "custom", "local", 1_000))
        .unwrap()
        .unwrap();
    assert_eq!(price.output_micro_usd_per_mtok, 2);
}

#[test]
fn warnings_fire_once_and_breaches_at_the_limit() {
    let seeded = seed();
    let hub = &seeded.hub;
    budget_set(
        hub,
        budget(
            BudgetScope::Project,
            seeded.project.to_string(),
            1_000,
            OverLimitAction::Notify,
        ),
    )
    .unwrap();

    let first = record_usage(hub, usage(&seeded, 800)).unwrap();
    assert_eq!(first.warnings.len(), 1);
    assert_eq!(first.warnings[0].threshold_pct, 80);
    assert!(first.breaches.is_empty());

    // Still above 80% but the alert is already recorded.
    let second = record_usage(hub, usage(&seeded, 100)).unwrap();
    assert!(second.warnings.is_empty());

    let third = record_usage(hub, usage(&seeded, 100)).unwrap();
    assert!(third.warnings.is_empty());
    assert_eq!(third.breaches.len(), 1);
    assert_eq!(third.breaches[0].threshold_pct, 100);

    // And only once at 100%.
    let fourth = record_usage(hub, usage(&seeded, 100)).unwrap();
    assert!(fourth.breaches.is_empty());
}

#[test]
fn every_scope_is_evaluated() {
    let seeded = seed();
    let hub = &seeded.hub;
    budget_set(
        hub,
        budget(
            BudgetScope::Task,
            seeded.task.to_string(),
            100,
            OverLimitAction::Notify,
        ),
    )
    .unwrap();
    budget_set(
        hub,
        budget(
            BudgetScope::Stage,
            seeded.stage.to_string(),
            100,
            OverLimitAction::Notify,
        ),
    )
    .unwrap();
    budget_set(
        hub,
        budget(
            BudgetScope::Project,
            seeded.project.to_string(),
            100,
            OverLimitAction::Notify,
        ),
    )
    .unwrap();

    let outcome = record_usage(hub, usage(&seeded, 150)).unwrap();
    let scopes: Vec<&str> = outcome.warnings.iter().map(|a| a.scope.as_str()).collect();
    assert_eq!(
        scopes,
        vec!["task", "stage", "project"],
        "{:?}",
        outcome.warnings
    );
    // 150% of the limit is already a breach (and the warning fires too).
    assert_eq!(outcome.breaches.len(), 3);

    // Every alert is idempotent.
    let outcome = record_usage(hub, usage(&seeded, 150)).unwrap();
    assert!(outcome.warnings.is_empty());
    assert!(outcome.breaches.is_empty());
}

#[test]
fn claim_preflight_refuses_an_exhausted_budget() {
    let seeded = seed();
    let hub = &seeded.hub;
    budget_set(
        hub,
        budget(
            BudgetScope::Task,
            seeded.task.to_string(),
            100,
            OverLimitAction::Notify,
        ),
    )
    .unwrap();
    record_usage(hub, usage(&seeded, 100)).unwrap();

    let agent_id = crate::ids::AgentId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO agents (id, name, provider, model, tier, declared_capabilities_json, created_at)
                 VALUES (?1, ?1, 't', 't', 'worker', '[]', 0)",
                [agent_id.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    let actor = Actor::agent(agent_id.to_string(), Tier::Worker);
    let err = hub
        .apply_event(seeded.task, TaskEvent::Claim, &actor, EventInput::default())
        .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::BUDGET_EXHAUSTED);
}

#[test]
fn project_pause_blocks_claims_until_the_human_resumes() {
    let seeded = seed();
    let hub = &seeded.hub;
    budget_set(
        hub,
        budget(
            BudgetScope::Project,
            seeded.project.to_string(),
            100,
            OverLimitAction::PauseProject,
        ),
    )
    .unwrap();

    let agent_id = crate::ids::AgentId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO agents (id, name, provider, model, tier, declared_capabilities_json, created_at)
                 VALUES (?1, ?1, 't', 't', 'worker', '[]', 0)",
                [agent_id.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    let actor = Actor::agent(agent_id.to_string(), Tier::Worker);

    report_usage(hub, usage(&seeded, 100)).unwrap();
    let status: String = hub
        .db()
        .read(|conn| {
            Ok(conn
                .query_row(
                    "SELECT status FROM projects WHERE id = ?1",
                    [seeded.project.to_string()],
                    |r| r.get(0),
                )
                .unwrap())
        })
        .unwrap();
    assert_eq!(status, "paused");

    let err = hub
        .apply_event(seeded.task, TaskEvent::Claim, &actor, EventInput::default())
        .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::PROJECT_PAUSED);

    // Raising the limit and resuming the project makes claims possible again.
    budget_set(
        hub,
        budget(
            BudgetScope::Project,
            seeded.project.to_string(),
            10_000,
            OverLimitAction::PauseProject,
        ),
    )
    .unwrap();
    crate::cost::guard::project_resume(hub, seeded.project, &Actor::human()).unwrap();

    hub.apply_event(seeded.task, TaskEvent::Claim, &actor, EventInput::default())
        .unwrap();
}

#[test]
fn default_budgets_are_applied_when_a_plan_is_locked() {
    let hub = test_hub();
    crate::settings::set(
        &hub,
        crate::settings::Scope::Computer,
        None,
        DEFAULT_TASK_COST_KEY,
        serde_json::json!(500),
    )
    .unwrap();
    crate::settings::set(
        &hub,
        crate::settings::Scope::Computer,
        None,
        DEFAULT_PROJECT_COST_KEY,
        serde_json::json!(5_000),
    )
    .unwrap();

    let workspace_id = WorkspaceId::new();
    let project_id = ProjectId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO workspaces (id, name, status, created_at, updated_at) VALUES (?1, 'ws', 'active', 0, 0)",
                [workspace_id.to_string()],
            )?;
            tx.execute(
                "INSERT INTO projects (id, workspace_id, name, slug, status, created_at, updated_at)
                 VALUES (?1, ?2, 'proj', 'proj', 'active', 0, 0)",
                params![project_id.to_string(), workspace_id.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    let draft: PlanDraft =
        serde_json::from_str(include_str!("../../../fixtures/plan-v1.json")).unwrap();
    let imported = plan::import(&hub, project_id, draft).unwrap();
    plan::lock(&hub, imported.plan_version_id, "owner").unwrap();

    let budgets = budget_list(&hub).unwrap();
    assert!(budgets.iter().any(|b| b.scope == BudgetScope::Project));
    assert_eq!(
        budgets
            .iter()
            .filter(|b| b.scope == BudgetScope::Task)
            .count(),
        5
    );
    assert!(budgets.iter().all(|b| b.warn_threshold_pct == 80));
}

#[test]
fn unknown_model_without_override_is_an_error() {
    let seeded = seed();
    let mut input = usage(&seeded, 0);
    input.cost_micro_usd = None;
    input.provider = "nobody".into();
    let err = record_usage(&seeded.hub, input).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::PRICE_MISSING);
}

#[test]
fn state_is_untouched_by_record_usage() {
    let seeded = seed();
    let hub = &seeded.hub;
    budget_set(
        hub,
        budget(
            BudgetScope::Task,
            seeded.task.to_string(),
            100,
            OverLimitAction::PauseTask,
        ),
    )
    .unwrap();
    record_usage(hub, usage(&seeded, 100)).unwrap();

    let state: String = hub
        .db()
        .read(|conn| {
            Ok(conn
                .query_row(
                    "SELECT state FROM tasks WHERE id = ?1",
                    [seeded.task.to_string()],
                    |r| r.get(0),
                )
                .unwrap())
        })
        .unwrap();
    assert_eq!(state.parse::<TaskState>().unwrap(), TaskState::Pending);
}

fn force_state(hub: &Hub, task: TaskId, state: &str) {
    hub.db()
        .write(|tx| {
            let from: String = tx.query_row(
                "SELECT state FROM tasks WHERE id = ?1",
                [task.to_string()],
                |row| row.get(0),
            )?;
            tx.execute(
                "INSERT INTO task_transitions (task_id, from_state, to_state, event, actor_type, ts)
                 VALUES (?1, ?2, ?3, 'test_force', 'system', 0)",
                params![task.to_string(), from, state],
            )?;
            tx.execute(
                "UPDATE tasks SET state = ?2, version = version + 1 WHERE id = ?1",
                params![task.to_string(), state],
            )?;
            Ok(())
        })
        .unwrap();
}

fn task_state(hub: &Hub, task: TaskId) -> TaskState {
    hub.db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT state FROM tasks WHERE id = ?1",
                [task.to_string()],
                |row| row.get::<_, String>(0),
            )?)
        })
        .unwrap()
        .parse()
        .unwrap()
}

fn audit_count(hub: &Hub, action: &str) -> i64 {
    hub.db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM audit_log WHERE action = ?1",
                [action],
                |row| row.get(0),
            )?)
        })
        .unwrap()
}

fn enforced_at(hub: &Hub, budget_id: &str) -> Option<i64> {
    hub.db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT enforced_at FROM budget_alerts WHERE budget_id = ?1 AND threshold_pct = 100",
                [budget_id],
                |row| row.get::<_, Option<i64>>(0),
            )?)
        })
        .unwrap()
}

#[test]
fn failed_enforcement_is_surfaced_audited_and_retried() {
    let seeded = seed();
    let hub = &seeded.hub;
    let budget = budget(
        BudgetScope::Task,
        seeded.task.to_string(),
        100,
        OverLimitAction::PauseTask,
    );
    let budget_id = budget.id.clone();
    budget_set(hub, budget).unwrap();

    // A budget pause is illegal on an approved task, so enforcement fails.
    force_state(hub, seeded.task, "approved");
    let first = report_usage(hub, usage(&seeded, 100)).unwrap();
    assert_eq!(first.breaches.len(), 1);
    assert_eq!(first.enforcement_errors.len(), 1);
    assert_eq!(first.enforcement_errors[0].budget_id, budget_id);
    assert!(
        first.enforcement_errors[0]
            .error
            .contains("illegal transition"),
        "error: {}",
        first.enforcement_errors[0].error
    );
    assert_eq!(audit_count(hub, "budget.enforcement_failed"), 1);
    assert_eq!(audit_count(hub, "budget.enforced"), 0);
    assert_eq!(enforced_at(hub, &budget_id), None);
    assert_eq!(task_state(hub, seeded.task), TaskState::Approved);

    // The breach is still owed, so the next evaluation reports it again.
    let second = report_usage(hub, usage(&seeded, 0)).unwrap();
    assert_eq!(second.breaches.len(), 1);
    assert_eq!(second.enforcement_errors.len(), 1);
    assert_eq!(audit_count(hub, "budget.enforcement_failed"), 2);

    // Once the task can be paused, the retry succeeds and is audited once.
    force_state(hub, seeded.task, "in_progress");
    let third = report_usage(hub, usage(&seeded, 0)).unwrap();
    assert_eq!(third.breaches.len(), 1);
    assert!(third.enforcement_errors.is_empty());
    assert_eq!(task_state(hub, seeded.task), TaskState::Blocked);
    let (reason, resume_to): (Option<String>, Option<String>) = hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT block_reason, resume_to FROM tasks WHERE id = ?1",
                [seeded.task.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .unwrap();
    assert_eq!(reason.as_deref(), Some("budget"));
    assert_eq!(resume_to.as_deref(), Some("pending"));
    assert!(enforced_at(hub, &budget_id).is_some());
    assert_eq!(audit_count(hub, "budget.enforced"), 1);

    // Enforced breaches are not reported or applied again.
    let fourth = report_usage(hub, usage(&seeded, 0)).unwrap();
    assert!(fourth.breaches.is_empty());
    assert!(fourth.enforcement_errors.is_empty());
    assert_eq!(audit_count(hub, "budget.enforced"), 1);
}

#[test]
fn pending_enforcement_can_be_retried_without_new_usage() {
    let seeded = seed();
    let hub = &seeded.hub;
    let budget = budget(
        BudgetScope::Task,
        seeded.task.to_string(),
        100,
        OverLimitAction::PauseTask,
    );
    let budget_id = budget.id.clone();
    budget_set(hub, budget).unwrap();
    force_state(hub, seeded.task, "approved");
    let outcome = report_usage(hub, usage(&seeded, 100)).unwrap();
    assert_eq!(outcome.enforcement_errors.len(), 1);

    force_state(hub, seeded.task, "in_progress");
    let errors = retry_pending_enforcement(hub, seeded.project).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(task_state(hub, seeded.task), TaskState::Blocked);
    assert!(enforced_at(hub, &budget_id).is_some());

    // Nothing left to retry.
    let errors = retry_pending_enforcement(hub, seeded.project).unwrap();
    assert!(errors.is_empty());
    assert_eq!(audit_count(hub, "budget.enforced"), 1);
}
