use std::sync::Arc;

use rusqlite::params;
use serde_json::json;

use super::*;
use crate::Hub;
use crate::actor::Actor;
use crate::clock::{Clock, FakeClock};
use crate::db::Db;
use crate::ids::{AgentId, PlanVersionId, ProjectId, TaskId, WorkspaceId};
use crate::plan::{self, PlanDraft};
use crate::security::{MemoryStore, Secret};
use crate::tier::Tier;

fn test_hub_with_clock() -> (Hub, Arc<FakeClock>) {
    let db = Db::open_in_memory(&Secret::new([5u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let clock = Arc::new(FakeClock::new(10_000));
    let hub = Hub::new(
        db,
        clock.clone(),
        Box::new(MemoryStore::new()),
        std::env::temp_dir(),
    );
    (hub, clock)
}

fn test_hub() -> Hub {
    test_hub_with_clock().0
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

fn claim(hub: &Hub, task: TaskId, actor: &Actor) -> i64 {
    apply(hub, task, TaskEvent::Claim, actor, EventInput::default())
        .unwrap()
        .lease
        .expect("claim grants a lease")
        .fencing_token
}

fn with_token(token: i64) -> EventInput {
    EventInput {
        fencing_token: Some(token),
        ..Default::default()
    }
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

    let token = claim(&hub, repo_init, &worker_actor);
    assert_eq!(task_state(&hub, repo_init), TaskState::Claimed);
    apply(
        &hub,
        repo_init,
        TaskEvent::Start,
        &worker_actor,
        with_token(token),
    )
    .unwrap();
    assert_eq!(task_state(&hub, repo_init), TaskState::InProgress);
    apply(
        &hub,
        repo_init,
        TaskEvent::PostEvidence,
        &worker_actor,
        with_token(token),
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

    let token = claim(&hub, task, &holder);
    let err = apply(&hub, task, TaskEvent::Start, &other, EventInput::default()).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LEASE_NOT_HELD);
    apply(&hub, task, TaskEvent::Start, &holder, with_token(token)).unwrap();
}

#[test]
fn self_review_is_rejected() {
    let hub = test_hub();
    seed_locked_plan(&hub);
    let author = register_agent(&hub, Tier::Leader, &[]);
    let author_actor = Actor::agent(author.to_string(), Tier::Leader);
    let task = task_id(&hub, "Initialise repository");

    let token = claim(&hub, task, &author_actor);
    for event in [TaskEvent::Start, TaskEvent::PostEvidence] {
        apply(&hub, task, event, &author_actor, with_token(token)).unwrap();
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
    assert_eq!(task_state(&hub, task), TaskState::Approved);
}

#[test]
fn optimistic_concurrency_rejects_stale_versions() {
    let hub = test_hub();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");

    let token = claim(&hub, task, &worker_actor);
    let err = apply(
        &hub,
        task,
        TaskEvent::Start,
        &worker_actor,
        EventInput {
            expected_version: Some(0),
            fencing_token: Some(token),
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
            fencing_token: Some(token),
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

    let token = claim(&hub, task, &worker_actor);
    apply(
        &hub,
        task,
        TaskEvent::Start,
        &worker_actor,
        with_token(token),
    )
    .unwrap();

    // Guards pass (lease held), but the table forbids a second start.
    let err = apply(
        &hub,
        task,
        TaskEvent::Start,
        &worker_actor,
        with_token(token),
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

#[test]
fn zombie_agent_cannot_write_after_reclaim() {
    let (hub, clock) = test_hub_with_clock();
    seed_locked_plan(&hub);
    let (a, _) = worker(&hub);
    let (b, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");

    let token_a = claim(&hub, task, &a);

    // Lease expires and is swept; B re-claims.
    clock.advance(31 * 60_000);
    let expired = crate::lease::sweep(&hub, clock.now_ms()).unwrap();
    assert_eq!(expired, vec![task]);
    assert_eq!(task_state(&hub, task), TaskState::Pending);

    let token_b = claim(&hub, task, &b);
    assert_ne!(token_a, token_b);

    // A is a zombie: its old fencing token must be rejected.
    let err = apply(&hub, task, TaskEvent::Start, &a, with_token(token_a)).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LEASE_STALE);
    let err = apply(&hub, task, TaskEvent::PostEvidence, &a, with_token(token_a)).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LEASE_STALE);

    // B can proceed.
    apply(&hub, task, TaskEvent::Start, &b, with_token(token_b)).unwrap();
}

#[test]
fn renewal_is_bounded_and_fenced() {
    let (hub, clock) = test_hub_with_clock();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");
    crate::settings::set(
        &hub,
        crate::settings::Scope::Computer,
        None,
        crate::lease::LEASE_MAX_RENEWALS_KEY,
        json!(2),
    )
    .unwrap();

    let token = claim(&hub, task, &worker_actor);
    let first = crate::lease::renew(&hub, task, token, &worker_actor).unwrap();
    assert_eq!(first.renewals, 1);
    clock.advance(1_000);
    let second = crate::lease::renew(&hub, task, token, &worker_actor).unwrap();
    assert_eq!(second.renewals, 2);
    let renew_audits: i64 = hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM audit_log WHERE action = 'task.lease_renewed'",
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(renew_audits, 2, "every renewal appends an audit row");

    let err = crate::lease::renew(&hub, task, token, &worker_actor).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LEASE_RENEWAL_LIMIT);

    // Wrong fencing token is stale.
    let err = crate::lease::renew(&hub, task, token + 99, &worker_actor).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LEASE_STALE);
}

#[test]
fn expiry_closes_the_attempt_with_diagnostics() {
    let (hub, clock) = test_hub_with_clock();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");
    claim(&hub, task, &worker_actor);

    clock.advance(31 * 60_000);
    crate::lease::sweep(&hub, clock.now_ms()).unwrap();

    hub.db()
        .read(|conn| {
            let (attempt_no, ended, reason, diagnostic): (
                i64,
                Option<i64>,
                Option<String>,
                String,
            ) = conn.query_row(
                "SELECT attempt_no, ended_at, end_reason, diagnostic_json FROM task_attempts
                     WHERE task_id = ?1 ORDER BY attempt_no DESC LIMIT 1",
                [task.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?;
            assert_eq!(attempt_no, 1);
            assert!(ended.is_some());
            assert_eq!(reason.as_deref(), Some("lease_expired"));
            assert!(diagnostic.contains("attemptNo"));
            Ok(())
        })
        .unwrap();

    // The next claimant continues from a fresh attempt.
    claim(&hub, task, &worker_actor);
    hub.db()
        .read(|conn| {
            let max: i64 = conn.query_row(
                "SELECT max(attempt_no) FROM task_attempts WHERE task_id = ?1",
                [task.to_string()],
                |row| row.get(0),
            )?;
            assert_eq!(max, 2);
            Ok(())
        })
        .unwrap();
}

#[test]
fn recovery_reports_a_clean_state() {
    let (hub, _clock) = test_hub_with_clock();
    seed_locked_plan(&hub);
    let report = crate::lease::recover(&hub).unwrap();
    assert_eq!(report, crate::lease::RecoveryReport::default());
}

#[test]
fn expired_but_unswept_lease_is_stale_everywhere() {
    let (hub, clock) = test_hub_with_clock();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");

    // Claimed, never started: the lease expires but no sweep runs.
    let token = claim(&hub, task, &worker_actor);
    clock.advance(31 * 60_000);
    let err = apply(
        &hub,
        task,
        TaskEvent::Start,
        &worker_actor,
        with_token(token),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LEASE_STALE);

    // The sweeper reclaims it; a fresh claim starts work.
    crate::lease::sweep(&hub, clock.now_ms()).unwrap();
    let token = claim(&hub, task, &worker_actor);
    apply(
        &hub,
        task,
        TaskEvent::Start,
        &worker_actor,
        with_token(token),
    )
    .unwrap();

    // Expire again without sweeping: every agent mutation is stale.
    clock.advance(31 * 60_000);
    let err = crate::lease::renew(&hub, task, token, &worker_actor).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LEASE_STALE);
    let err = apply(
        &hub,
        task,
        TaskEvent::PostEvidence,
        &worker_actor,
        with_token(token),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LEASE_STALE);
    let err = apply(
        &hub,
        task,
        TaskEvent::Release,
        &worker_actor,
        with_token(token),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LEASE_STALE);
    let err = crate::evidence::store::post_evidence(
        &hub,
        task,
        &worker_actor,
        token,
        crate::evidence::EvidenceKind::CommandResult,
        json!({ "output": "ok" }),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LEASE_STALE);

    // The zombie wrote nothing: still in progress, no evidence, no renewal.
    assert_eq!(task_state(&hub, task), TaskState::InProgress);
    let (evidence_count, renewals): (i64, i64) = hub
        .db()
        .read(|conn| {
            let evidence: i64 = conn.query_row(
                "SELECT count(*) FROM evidence WHERE task_id = ?1",
                [task.to_string()],
                |row| row.get(0),
            )?;
            let renewals: i64 = conn.query_row(
                "SELECT renewals FROM leases WHERE task_id = ?1 ORDER BY fencing_token DESC LIMIT 1",
                [task.to_string()],
                |row| row.get(0),
            )?;
            Ok((evidence, renewals))
        })
        .unwrap();
    assert_eq!(evidence_count, 0);
    assert_eq!(renewals, 0);
}

fn open_lease_count(hub: &Hub, task: TaskId) -> i64 {
    hub.db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM leases WHERE task_id = ?1 AND released_at IS NULL",
                [task.to_string()],
                |row| row.get(0),
            )?)
        })
        .unwrap()
}

fn latest_attempt(hub: &Hub, task: TaskId) -> (i64, Option<i64>, Option<String>, String) {
    hub.db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT attempt_no, ended_at, end_reason, diagnostic_json FROM task_attempts
                 WHERE task_id = ?1 ORDER BY attempt_no DESC LIMIT 1",
                [task.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?)
        })
        .unwrap()
}

#[test]
fn pausing_a_leased_task_releases_lease_locks_and_attempt() {
    let (hub, clock) = test_hub_with_clock();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");
    let token = claim(&hub, task, &worker_actor);
    apply(
        &hub,
        task,
        TaskEvent::Start,
        &worker_actor,
        with_token(token),
    )
    .unwrap();

    apply(
        &hub,
        task,
        TaskEvent::Hold,
        &Actor::human(),
        EventInput {
            reason: Some("manual_hold".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(task_state(&hub, task), TaskState::Blocked);
    let row = hub
        .db()
        .read(|conn| crate::task::repo::get(conn, task))
        .unwrap()
        .unwrap();
    assert_eq!(row.block_reason.as_deref(), Some("manual_hold"));
    assert_eq!(row.resume_to, Some(TaskState::Pending));
    assert_eq!(row.assigned_agent_id, None);
    assert_eq!(open_lease_count(&hub, task), 0);
    assert!(
        hub.db()
            .read(|conn| crate::locks::held_by(conn, task))
            .unwrap()
            .is_empty()
    );
    let (attempt_no, ended, reason, diagnostic) = latest_attempt(&hub, task);
    assert_eq!(attempt_no, 1);
    assert!(ended.is_some());
    assert_eq!(reason.as_deref(), Some("paused"));
    assert!(diagnostic.contains("attemptNo"));

    // Sweeping past the old lease expiry finds nothing to expire, every time.
    clock.advance(31 * 60_000);
    for _ in 0..3 {
        let swept = crate::lease::sweep(&hub, clock.now_ms()).unwrap();
        assert!(swept.is_empty());
    }
    assert_eq!(open_lease_count(&hub, task), 0);

    // Resume returns to pending; the next claim starts a fresh attempt.
    apply(
        &hub,
        task,
        TaskEvent::Resume,
        &Actor::human(),
        EventInput::default(),
    )
    .unwrap();
    assert_eq!(task_state(&hub, task), TaskState::Pending);
    let new_token = claim(&hub, task, &worker_actor);
    assert!(new_token > token);
    assert_eq!(latest_attempt(&hub, task).0, 2);
}

#[test]
fn budget_pause_of_a_leased_task_releases_its_lease() {
    let (hub, clock) = test_hub_with_clock();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");
    let token = claim(&hub, task, &worker_actor);
    apply(
        &hub,
        task,
        TaskEvent::Start,
        &worker_actor,
        with_token(token),
    )
    .unwrap();

    apply(
        &hub,
        task,
        TaskEvent::BudgetPause,
        &Actor::system(),
        EventInput {
            reason: Some("budget".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let row = hub
        .db()
        .read(|conn| crate::task::repo::get(conn, task))
        .unwrap()
        .unwrap();
    assert_eq!(row.block_reason.as_deref(), Some("budget"));
    assert_eq!(row.resume_to, Some(TaskState::Pending));
    assert_eq!(open_lease_count(&hub, task), 0);
    assert!(
        hub.db()
            .read(|conn| crate::locks::held_by(conn, task))
            .unwrap()
            .is_empty()
    );
    clock.advance(31 * 60_000);
    assert!(
        crate::lease::sweep(&hub, clock.now_ms())
            .unwrap()
            .is_empty()
    );

    apply(
        &hub,
        task,
        TaskEvent::Resume,
        &Actor::human(),
        EventInput::default(),
    )
    .unwrap();
    assert_eq!(task_state(&hub, task), TaskState::Pending);
    claim(&hub, task, &worker_actor);
}

#[test]
fn pausing_a_task_in_review_keeps_its_locks() {
    let (hub, _clock) = test_hub_with_clock();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");
    let token = claim(&hub, task, &worker_actor);
    for event in [TaskEvent::Start, TaskEvent::PostEvidence] {
        apply(&hub, task, event, &worker_actor, with_token(token)).unwrap();
    }
    apply(
        &hub,
        task,
        TaskEvent::ValidationPassed,
        &Actor::system(),
        EventInput::default(),
    )
    .unwrap();

    apply(
        &hub,
        task,
        TaskEvent::Hold,
        &Actor::human(),
        EventInput::default(),
    )
    .unwrap();
    let row = hub
        .db()
        .read(|conn| crate::task::repo::get(conn, task))
        .unwrap()
        .unwrap();
    assert_eq!(row.resume_to, Some(TaskState::InReview));
    assert_eq!(
        hub.db()
            .read(|conn| crate::locks::held_by(conn, task))
            .unwrap()
            .len(),
        2
    );

    apply(
        &hub,
        task,
        TaskEvent::Resume,
        &Actor::human(),
        EventInput::default(),
    )
    .unwrap();
    assert_eq!(task_state(&hub, task), TaskState::InReview);
    assert_eq!(
        hub.db()
            .read(|conn| crate::locks::held_by(conn, task))
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn recovery_reports_inconsistent_tasks_and_publishes_an_event() {
    let (hub, _clock) = test_hub_with_clock();
    seed_locked_plan(&hub);
    let (worker_actor, _) = worker(&hub);
    let task = task_id(&hub, "Initialise repository");
    claim(&hub, task, &worker_actor);

    // Corrupt the latest transition so it no longer matches the stored state.
    hub.db()
        .write(|tx| {
            tx.execute(
                "UPDATE task_transitions SET to_state = 'pending'
                 WHERE task_id = ?1
                   AND id = (SELECT max(id) FROM task_transitions WHERE task_id = ?1)",
                [task.to_string()],
            )?;
            Ok(())
        })
        .unwrap();

    let mut events = hub.events().subscribe();
    let report = crate::lease::recover(&hub).unwrap();
    assert_eq!(report.inconsistent_tasks, vec![task.to_string()]);
    let mut found = None;
    while let Ok(event) = events.try_recv() {
        if event.kind == "recovery.inconsistent_tasks" {
            found = Some(event);
        }
    }
    let event = found.expect("recovery finding must be published as an event");
    assert_eq!(event.data["inconsistentTasks"][0], task.to_string());
}
