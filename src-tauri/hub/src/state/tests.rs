use std::sync::Arc;

use rusqlite::params;
use serde_json::json;

use super::*;
use crate::Hub;
use crate::actor::Actor;
use crate::clock::FakeClock;
use crate::db::Db;
use crate::ids::{AgentId, PlanVersionId, ProjectId, TaskId, WorkspaceId};
use crate::plan::{self, PlanDraft};
use crate::security::{MemoryStore, Secret};
use crate::tier::Tier;

fn test_hub() -> Hub {
    let db = Db::open_in_memory(&Secret::new([5u8; 32])).unwrap();
    db.migrate(0).unwrap();
    Hub::new(
        db,
        Arc::new(FakeClock::new(10_000)),
        Box::new(MemoryStore::new()),
        std::env::temp_dir(),
    )
}

fn seed_project(hub: &Hub) -> ProjectId {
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
    project_id
}

fn fixture_draft() -> PlanDraft {
    serde_json::from_str(include_str!("../../fixtures/plan-v1.json")).unwrap()
}

/// Import + lock the fixture plan, return the plan id.
fn seed_locked_plan(hub: &Hub) -> PlanVersionId {
    let project_id = seed_project(hub);
    let imported = plan::import(hub, project_id, fixture_draft()).unwrap();
    plan::lock(hub, imported.plan_version_id, "owner").unwrap();
    imported.plan_version_id
}

fn register_agent(hub: &Hub, tier: Tier, capabilities: &[&str]) -> AgentId {
    let id = AgentId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO agents (id, name, provider, model, tier, declared_capabilities_json, created_at)
                 VALUES (?1, ?2, 'test', 'test', ?3, ?4, 0)",
                params![
                    id.to_string(),
                    id.to_string(),
                    tier.as_str(),
                    json!(capabilities).to_string()
                ],
            )?;
            Ok(())
        })
        .unwrap();
    id
}

fn task_id(hub: &Hub, title: &str) -> TaskId {
    hub.db()
        .read(|conn| {
            let raw: String =
                conn.query_row("SELECT id FROM tasks WHERE title = ?1", [title], |row| {
                    row.get(0)
                })?;
            raw.parse::<TaskId>()
                .map_err(|err| crate::error::HubError::internal(err.to_string()))
        })
        .unwrap()
}

fn task_state(hub: &Hub, id: TaskId) -> TaskState {
    hub.db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT state FROM tasks WHERE id = ?1",
                [id.to_string()],
                |row| row.get::<_, String>(0),
            )?)
        })
        .unwrap()
        .parse()
        .unwrap()
}

fn apply(
    hub: &Hub,
    task: TaskId,
    event: TaskEvent,
    actor: &Actor,
    input: EventInput,
) -> crate::HubResult<TaskTransitionResult> {
    hub.apply_event(task, event, actor, input)
}

/// Test-only shortcut: move a task to any state, writing the transition row
/// the database trigger requires.
fn add_evidence(hub: &Hub, task: TaskId) {
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO evidence (id, task_id, kind, payload_json, checksum_sha256, created_at)
                 VALUES (?1, ?2, 'assertion', '{}', 'sum', 0)",
                params![crate::ids::EvidenceId::new().to_string(), task.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
}

fn force_state(hub: &Hub, task: TaskId, state: &str, merge: &str) {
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
                "UPDATE tasks SET state = ?2, merge_status = ?3, version = version + 1 WHERE id = ?1",
                params![task.to_string(), state, merge],
            )?;
            Ok(())
        })
        .unwrap();
}

fn worker(hub: &Hub) -> (Actor, AgentId) {
    let id = register_agent(hub, Tier::Worker, &[]);
    (Actor::agent(id.to_string(), Tier::Worker), id)
}

fn reviewer(hub: &Hub) -> Actor {
    let id = register_agent(hub, Tier::Reviewer, &[]);
    Actor::agent(id.to_string(), Tier::Reviewer)
}

#[test]
fn claim_start_evidence_validation_lifecycle() {
    let hub = test_hub();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let repo_init = task_id(&hub, "Initialise repository");

    apply(
        &hub,
        repo_init,
        TaskEvent::Claim,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap();
    assert_eq!(task_state(&hub, repo_init), TaskState::Claimed);
    apply(
        &hub,
        repo_init,
        TaskEvent::Start,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap();
    assert_eq!(task_state(&hub, repo_init), TaskState::InProgress);
    apply(
        &hub,
        repo_init,
        TaskEvent::PostEvidence,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap();
    assert_eq!(task_state(&hub, repo_init), TaskState::EvidencePosted);
    apply(
        &hub,
        repo_init,
        TaskEvent::ValidationPassed,
        &Actor::system(),
        EventInput::default(),
    )
    .unwrap();
    assert_eq!(task_state(&hub, repo_init), TaskState::InReview);
}

#[test]
fn dependency_must_be_approved_and_merged() {
    let hub = test_hub();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let ci = task_id(&hub, "Add CI pipeline");

    let err = apply(
        &hub,
        ci,
        TaskEvent::Claim,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_DEPS_NOT_READY);

    let repo_init = task_id(&hub, "Initialise repository");
    force_state(&hub, repo_init, "approved", "merged");
    apply(
        &hub,
        ci,
        TaskEvent::Claim,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap();
}

#[test]
fn tier_and_capabilities_are_checked_at_claim() {
    let hub = test_hub();
    seed_locked_plan(&hub);
    let api = task_id(&hub, "Build API");
    for title in ["Initialise repository", "Add CI pipeline"] {
        force_state(&hub, task_id(&hub, title), "approved", "merged");
    }

    let (worker_actor, _) = worker(&hub);
    let err = apply(
        &hub,
        api,
        TaskEvent::Claim,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_TIER_TOO_LOW);

    let weak = register_agent(&hub, Tier::Specialist, &["git"]);
    let weak_actor = Actor::agent(weak.to_string(), Tier::Specialist);
    let err = apply(
        &hub,
        api,
        TaskEvent::Claim,
        &weak_actor,
        EventInput::default(),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_CAPABILITY_MISSING);

    let strong = register_agent(&hub, Tier::Specialist, &["git", "laravel"]);
    let strong_actor = Actor::agent(strong.to_string(), Tier::Specialist);
    apply(
        &hub,
        api,
        TaskEvent::Claim,
        &strong_actor,
        EventInput::default(),
    )
    .unwrap();
}

#[test]
fn only_the_lease_holder_can_start_or_post_evidence() {
    let hub = test_hub();
    seed_locked_plan(&hub);
    let (holder, _) = worker(&hub);
    let (other, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");

    apply(&hub, task, TaskEvent::Claim, &holder, EventInput::default()).unwrap();
    let err = apply(&hub, task, TaskEvent::Start, &other, EventInput::default()).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LEASE_NOT_HELD);
    apply(&hub, task, TaskEvent::Start, &holder, EventInput::default()).unwrap();
}

#[test]
fn self_review_is_rejected() {
    let hub = test_hub();
    seed_locked_plan(&hub);
    let author = register_agent(&hub, Tier::Leader, &[]);
    let author_actor = Actor::agent(author.to_string(), Tier::Leader);
    let task = task_id(&hub, "Initialise repository");

    apply(
        &hub,
        task,
        TaskEvent::Claim,
        &author_actor,
        EventInput::default(),
    )
    .unwrap();
    for event in [TaskEvent::Start, TaskEvent::PostEvidence] {
        apply(&hub, task, event, &author_actor, EventInput::default()).unwrap();
    }
    apply(
        &hub,
        task,
        TaskEvent::ValidationPassed,
        &Actor::system(),
        EventInput::default(),
    )
    .unwrap();

    let err = apply(
        &hub,
        task,
        TaskEvent::Approve,
        &author_actor,
        EventInput::default(),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::REVIEW_SELF);

    let independent = reviewer(&hub);
    apply(
        &hub,
        task,
        TaskEvent::Approve,
        &independent,
        EventInput::default(),
    )
    .unwrap();
}

#[test]
fn optimistic_concurrency_rejects_stale_versions() {
    let hub = test_hub();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");

    apply(
        &hub,
        task,
        TaskEvent::Claim,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap();
    let err = apply(
        &hub,
        task,
        TaskEvent::Start,
        &worker_actor,
        EventInput {
            expected_version: Some(0),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_STATE_CONFLICT);

    apply(
        &hub,
        task,
        TaskEvent::Start,
        &worker_actor,
        EventInput {
            expected_version: Some(1),
            ..Default::default()
        },
    )
    .unwrap();
}

#[test]
fn illegal_transitions_are_typed() {
    let hub = test_hub();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");

    apply(
        &hub,
        task,
        TaskEvent::Claim,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap();
    apply(
        &hub,
        task,
        TaskEvent::Start,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap();

    // Guards pass (lease held), but the table forbids a second start.
    let err = apply(
        &hub,
        task,
        TaskEvent::Start,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_ILLEGAL_TRANSITION);
}

#[test]
fn hold_and_resume_are_human_only() {
    let hub = test_hub();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");
    apply(
        &hub,
        task,
        TaskEvent::Claim,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap();

    let err = apply(
        &hub,
        task,
        TaskEvent::Hold,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_FORBIDDEN);

    apply(
        &hub,
        task,
        TaskEvent::Hold,
        &Actor::human(),
        EventInput::default(),
    )
    .unwrap();
    assert_eq!(task_state(&hub, task), TaskState::Blocked);

    let err = apply(
        &hub,
        task,
        TaskEvent::Resume,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_FORBIDDEN);

    apply(
        &hub,
        task,
        TaskEvent::Resume,
        &Actor::human(),
        EventInput {
            resume_to: Some(TaskState::Claimed),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(task_state(&hub, task), TaskState::Claimed);
}

#[test]
fn transitions_are_recorded_and_audited() {
    let hub = test_hub();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");
    apply(
        &hub,
        task,
        TaskEvent::Claim,
        &worker_actor,
        EventInput::default(),
    )
    .unwrap();

    hub.db()
        .read(|conn| {
            let (from, to, event): (String, String, String) = conn.query_row(
                "SELECT from_state, to_state, event FROM task_transitions ORDER BY id DESC LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            assert_eq!(
                (from.as_str(), to.as_str(), event.as_str()),
                ("pending", "claimed", "claim")
            );
            let action: String = conn.query_row(
                "SELECT action FROM audit_log ORDER BY seq DESC LIMIT 1",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(action, "task.claim");
            Ok(())
        })
        .unwrap();
}

#[test]
fn stage_advances_only_when_rules_and_criteria_pass() {
    let hub = test_hub();
    let plan_id = seed_locked_plan(&hub);
    let repo_init = task_id(&hub, "Initialise repository");
    let ci = task_id(&hub, "Add CI pipeline");

    // One blocked task prevents completion even if both are approved+merged.
    force_state(&hub, repo_init, "approved", "merged");
    force_state(&hub, ci, "blocked", "not_ready");
    let report = advance::advance(&hub, plan_id).unwrap();
    assert!(report.stages_completed.is_empty());

    add_evidence(&hub, repo_init);
    force_state(&hub, ci, "approved", "merged");
    add_evidence(&hub, ci);
    let report = advance::advance(&hub, plan_id).unwrap();
    assert_eq!(report.phases_completed.len(), 1);
    assert_eq!(report.stages_completed.len(), 1);
    // Stage 2 entry criteria is manual_human_signoff, so it stays locked.
    assert!(report.stages_activated.is_empty());

    let stages = hub
        .db()
        .read(|conn| advance::stage_statuses(conn, plan_id))
        .unwrap();
    assert_eq!(stages[0].1, "complete");
    assert_eq!(stages[1].1, "locked");

    let stage_2 = stages[1].0.parse().unwrap();
    let report = advance::sign_off_stage(&hub, stage_2, "owner").unwrap();
    assert_eq!(report.stages_activated.len(), 1);
}

#[test]
fn approved_task_without_evidence_blocks_stage_completion() {
    let hub = test_hub();
    let plan_id = seed_locked_plan(&hub);
    let repo_init = task_id(&hub, "Initialise repository");
    let ci = task_id(&hub, "Add CI pipeline");
    force_state(&hub, repo_init, "approved", "merged");
    force_state(&hub, ci, "approved", "merged");

    let report = advance::advance(&hub, plan_id).unwrap();
    // Stage 1 exit criteria are typed and satisfied, but approved tasks have no
    // evidence records yet, so the stage must not complete.
    assert!(report.stages_completed.is_empty());
}
