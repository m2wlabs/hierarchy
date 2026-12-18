use std::sync::Arc;

use rusqlite::params;

use super::*;
use crate::actor::Actor;
use crate::clock::{Clock, FakeClock};
use crate::db::Db;
use crate::evidence::EvidenceKind;
use crate::evidence::store as evidence_store;
use crate::ids::{AgentId, ProjectId, TaskId, WorkspaceId};
use crate::plan::model::{
    Criterion, EvidenceRequirement, PhaseDraft, PlanDraft, StageDraft, TaskDraft,
};
use crate::security::{MemoryStore, Secret};
use crate::state::{EventInput, TaskEvent, TaskState};
use crate::tier::Tier;

struct Fixture {
    hub: Hub,
    clock: Arc<FakeClock>,
    _data: tempfile::TempDir,
    worker: Actor,
    leader: Actor,
    task: TaskId,
}

fn register(hub: &Hub, tier: Tier) -> Actor {
    let id = AgentId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO agents (id, name, provider, model, tier, declared_capabilities_json, created_at)
                 VALUES (?1, ?1, 'test', 'test', ?2, '[]', 0)",
                params![id.to_string(), tier.as_str()],
            )?;
            Ok(())
        })
        .unwrap();
    Actor::agent(id.to_string(), tier)
}

fn setup(with_leader: bool) -> Fixture {
    let data = tempfile::tempdir().unwrap();
    let db = Db::open_in_memory(&Secret::new([41u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let clock = Arc::new(FakeClock::new(1_000));
    let hub = Hub::new(
        db,
        clock.clone(),
        Box::new(MemoryStore::new()),
        data.path().to_path_buf(),
    );
    let ws = WorkspaceId::new();
    let project = ProjectId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO workspaces (id, name, status, created_at, updated_at) VALUES (?1, 'ws', 'active', 0, 0)",
                [ws.to_string()],
            )?;
            tx.execute(
                "INSERT INTO projects (id, workspace_id, name, slug, status, created_at, updated_at)
                 VALUES (?1, ?2, 'proj', 'proj', 'active', 0, 0)",
                params![project.to_string(), ws.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    let draft = PlanDraft {
        schema_version: 1,
        spec_hash: None,
        blueprint_hash: None,
        hooks: vec![],
        stages: vec![StageDraft {
            name: "Stage".into(),
            description: None,
            entry_criteria: vec![Criterion::Text("go".into())],
            exit_criteria: vec![Criterion::Text("done".into())],
            phases: vec![PhaseDraft {
                name: "Phase".into(),
                description: None,
                tasks: vec![TaskDraft {
                    key: "a".into(),
                    title: "Task a".into(),
                    description: None,
                    min_tier: Tier::Worker,
                    required_capabilities: vec![],
                    required_evidence: vec![EvidenceRequirement {
                        kind: EvidenceKind::Assertion,
                        description: None,
                        command: None,
                        pattern: None,
                        min_count: None,
                        min_width: None,
                        min_height: None,
                    }],
                    lock_keys: vec![],
                    touches_paths: vec![],
                    depends_on: vec![],
                }],
            }],
        }],
    };
    crate::plan::import(&hub, project, draft).unwrap();
    let task: TaskId = hub
        .db()
        .read(|conn| {
            let raw: String =
                conn.query_row("SELECT id FROM tasks WHERE title = 'Task a'", [], |row| {
                    row.get(0)
                })?;
            Ok(raw.parse().unwrap())
        })
        .unwrap();
    let worker = register(&hub, Tier::Worker);
    let leader = if with_leader {
        register(&hub, Tier::Leader)
    } else {
        Actor::agent(AgentId::new().to_string(), Tier::Leader)
    };
    // Put the task in review so `open_escalation` blocks it with a resume state.
    let lease = hub
        .apply_event(task, TaskEvent::Claim, &worker, EventInput::default())
        .unwrap()
        .lease
        .unwrap();
    hub.apply_event(
        task,
        TaskEvent::Start,
        &worker,
        EventInput {
            fencing_token: Some(lease.fencing_token),
            ..Default::default()
        },
    )
    .unwrap();
    evidence_store::post_evidence(
        &hub,
        task,
        &worker,
        lease.fencing_token,
        EvidenceKind::Assertion,
        serde_json::json!({ "text": "proof" }),
    )
    .unwrap();
    Fixture {
        hub,
        clock,
        _data: data,
        worker,
        leader,
        task,
    }
}

fn escalation(fx: &Fixture, id: EscalationId) -> Escalation {
    fx.hub.db().read(|conn| get(conn, id)).unwrap().unwrap()
}

fn audit_count(fx: &Fixture, action: &str) -> i64 {
    fx.hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM audit_log WHERE action = ?1",
                [action],
                |row| row.get(0),
            )?)
        })
        .unwrap()
}

#[test]
fn leader_guidance_then_repeat_goes_to_human_and_resets_counter() {
    let fx = setup(true);
    // Confirm the task has a worker lease and is in review.
    let state: TaskState = fx
        .hub
        .db()
        .read(|conn| {
            Ok(conn
                .query_row(
                    "SELECT state FROM tasks WHERE id = ?1",
                    [fx.task.to_string()],
                    |row| row.get::<_, String>(0),
                )?
                .parse()
                .unwrap())
        })
        .unwrap();
    assert_eq!(state, TaskState::InReview);
    fx.hub
        .db()
        .write(|tx| {
            tx.execute(
                "UPDATE tasks SET rejection_count = 3 WHERE id = ?1",
                [fx.task.to_string()],
            )?;
            Ok(())
        })
        .unwrap();

    let opened = open_escalation(&fx.hub, fx.task, "validation_failure_loop", None).unwrap();
    assert_eq!(opened.level, "leader");
    assert_eq!(
        opened.leader_agent_id.as_deref(),
        Some(fx.leader.id_str().unwrap())
    );
    assert_eq!(opened.deadline_at, Some(fx.clock.now_ms() + 60 * 60_000));
    assert!(
        list_for_actor(&fx.hub, &fx.leader, false)
            .unwrap()
            .iter()
            .any(|e| e.id == opened.id)
    );
    assert!(
        list_for_actor(&fx.hub, &fx.worker, false)
            .unwrap()
            .is_empty()
    );

    // Leader sends back with guidance; the rejection counter resets and the
    // guidance is visible to the worker.
    let resumed = resolve_escalation(
        &fx.hub,
        opened.id,
        "send_back_with_guidance",
        Some("add a regression test"),
        &fx.leader,
    )
    .unwrap();
    assert_eq!(resumed.rejection_count, 0);
    assert_ne!(resumed.state, TaskState::Blocked);
    let guidance = fx
        .hub
        .db()
        .read(|conn| guidance_for_task(conn, fx.task))
        .unwrap();
    assert_eq!(guidance.len(), 1);
    assert_eq!(guidance[0]["guidance"], "add a regression test");
    assert_eq!(audit_count(&fx, "escalation.resolved"), 1);

    // A second full failure threshold skips the leader and goes to a human.
    let repeat = open_escalation(&fx.hub, fx.task, "validation_failure_loop", None).unwrap();
    assert_eq!(repeat.level, "human");
    assert_eq!(repeat.leader_agent_id, None);
    assert_eq!(repeat.deadline_at, None);
    // The leader cannot resolve a human-level escalation, nor waive anything.
    let err =
        resolve_escalation(&fx.hub, repeat.id, "reset_counter", None, &fx.leader).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_FORBIDDEN);
    let done =
        resolve_escalation(&fx.hub, repeat.id, "reset_counter", None, &Actor::human()).unwrap();
    assert_ne!(done.state, TaskState::Blocked);
    assert_eq!(escalation(&fx, repeat.id).status, "resolved");
}

#[test]
fn leader_timeout_moves_to_human() {
    let fx = setup(true);
    let opened = open_escalation(&fx.hub, fx.task, "validation_failure_loop", None).unwrap();
    assert_eq!(opened.level, "leader");
    let deadline = opened.deadline_at.unwrap();
    assert_eq!(sweep_escalations(&fx.hub, deadline - 1).unwrap(), 0);
    assert_eq!(sweep_escalations(&fx.hub, deadline).unwrap(), 1);
    let moved = escalation(&fx, opened.id);
    assert_eq!(moved.level, "human");
    assert_eq!(moved.leader_agent_id, None);
    assert_eq!(moved.deadline_at, None);
    assert_eq!(moved.status, "open");
    assert!(audit_count(&fx, "escalation.level_changed") >= 1);
    // Now only a human can resolve it.
    let err =
        resolve_escalation(&fx.hub, opened.id, "reset_counter", None, &fx.leader).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_FORBIDDEN);
    resolve_escalation(&fx.hub, opened.id, "reset_counter", None, &Actor::human()).unwrap();
}

#[test]
fn leader_request_human_hands_off_without_closing() {
    let fx = setup(true);
    let opened = open_escalation(&fx.hub, fx.task, "validation_failure_loop", None).unwrap();
    let task = resolve_escalation(&fx.hub, opened.id, "request_human", None, &fx.leader).unwrap();
    assert_eq!(task.state, TaskState::Blocked);
    let handed = escalation(&fx, opened.id);
    assert_eq!(handed.level, "human");
    assert_eq!(handed.status, "open");
    assert!(audit_count(&fx, "escalation.level_changed") >= 1);
    // Human-level escalation is visible to humans and resolvable by them.
    assert!(
        list_for_actor(&fx.hub, &Actor::human(), false)
            .unwrap()
            .iter()
            .any(|e| e.id == opened.id)
    );
    resolve_escalation(&fx.hub, opened.id, "reset_counter", None, &Actor::human()).unwrap();
}

#[test]
fn no_eligible_reviewer_or_leader_goes_straight_to_human() {
    // No leader exists: validation_failure_loop goes to a human.
    let fx = setup(false);
    let opened = open_escalation(&fx.hub, fx.task, "validation_failure_loop", None).unwrap();
    assert_eq!(opened.level, "human");
    assert_eq!(opened.leader_agent_id, None);

    // With a leader present, a review with no eligible reviewer still goes
    // straight to a human (never to the leader ladder).
    let opened = open_escalation(&fx.hub, fx.task, "no_eligible_reviewer", None).unwrap();
    assert_eq!(opened.level, "human");
    assert_eq!(opened.leader_agent_id, None);
    let opened = open_escalation(&fx.hub, fx.task, "review_lease_abandoned", None).unwrap();
    assert_eq!(opened.level, "human");
}

#[test]
fn leader_cannot_use_human_only_actions_and_needs_guidance() {
    let fx = setup(true);
    let opened = open_escalation(&fx.hub, fx.task, "validation_failure_loop", None).unwrap();
    let err = resolve_escalation(
        &fx.hub,
        opened.id,
        "send_back_with_guidance",
        Some("  "),
        &fx.leader,
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::INVALID_INPUT);
    let err =
        resolve_escalation(&fx.hub, opened.id, "reset_counter", None, &fx.leader).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_FORBIDDEN);
    let err = resolve_escalation(&fx.hub, opened.id, "cancel_hold", None, &fx.leader).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_FORBIDDEN);
    // Escalation stays open after failed attempts.
    assert_eq!(escalation(&fx, opened.id).status, "open");
}
