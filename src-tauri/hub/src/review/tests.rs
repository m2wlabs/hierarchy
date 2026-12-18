use std::sync::Arc;

use rusqlite::params;

use super::*;
use crate::actor::Actor;
use crate::clock::FakeClock;
use crate::db::Db;
use crate::escalation::{self, EscalationAction};
use crate::evidence::EvidenceKind;
use crate::evidence::store::{self as evidence_store, Evidence};
use crate::ids::{AgentId, EscalationId, ProjectId, TaskId, WorkspaceId};
use crate::plan::model::{
    Criterion, EvidenceRequirement, PhaseDraft, PlanDraft, StageDraft, TaskDraft,
};
use crate::plan::{self};
use crate::security::{MemoryStore, Secret};
use crate::state::{EventInput, TaskEvent, TaskState, TaskTransitionResult};
use crate::tier::Tier;

struct Fixture {
    hub: Hub,
    clock: Arc<FakeClock>,
    _data: tempfile::TempDir,
    worker: Actor,
    reviewer: Actor,
}

fn task_draft(key: &str, kinds: &[EvidenceKind]) -> TaskDraft {
    TaskDraft {
        key: key.into(),
        title: format!("Task {key}"),
        description: None,
        min_tier: Tier::Worker,
        required_capabilities: vec![],
        required_evidence: kinds
            .iter()
            .map(|kind| EvidenceRequirement {
                kind: *kind,
                description: None,
                command: None,
                pattern: None,
                min_count: None,
                min_width: None,
                min_height: None,
            })
            .collect(),
        lock_keys: vec![],
        touches_paths: vec![],
        depends_on: vec![],
    }
}

fn setup(tasks: Vec<TaskDraft>) -> Fixture {
    let data = tempfile::tempdir().unwrap();
    let db = Db::open_in_memory(&Secret::new([11u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let clock = Arc::new(FakeClock::new(1_000));
    let hub = Hub::new(
        db,
        clock.clone(),
        Box::new(MemoryStore::new()),
        data.path().to_path_buf(),
    );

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
                tasks,
            }],
        }],
    };
    let imported = plan::import(&hub, project_id, draft).unwrap();
    plan::lock(&hub, imported.plan_version_id, "owner").unwrap();

    let worker = register_agent(&hub, Tier::Worker);
    let reviewer = register_agent(&hub, Tier::Leader);

    let _ = imported.plan_version_id;
    Fixture {
        hub,
        clock,
        _data: data,
        worker,
        reviewer,
    }
}

fn register_agent(hub: &Hub, tier: Tier) -> Actor {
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

fn task(fx: &Fixture, title: &str) -> TaskId {
    fx.hub
        .db()
        .read(|conn| {
            let raw: String =
                conn.query_row("SELECT id FROM tasks WHERE title = ?1", [title], |row| {
                    row.get(0)
                })?;
            Ok(raw.parse::<TaskId>().unwrap())
        })
        .unwrap()
}

fn claim(fx: &Fixture, task: TaskId) -> TaskTransitionResult {
    fx.hub
        .apply_event(task, TaskEvent::Claim, &fx.worker, EventInput::default())
        .unwrap()
}

fn start(fx: &Fixture, task: TaskId, token: i64) {
    fx.hub
        .apply_event(
            task,
            TaskEvent::Start,
            &fx.worker,
            EventInput {
                fencing_token: Some(token),
                ..Default::default()
            },
        )
        .unwrap();
}

fn post(fx: &Fixture, task: TaskId, token: i64, kind: EvidenceKind) -> HubResult<Evidence> {
    let payload = match kind {
        EvidenceKind::Assertion => serde_json::json!({ "text": "proof" }),
        EvidenceKind::TestOutput => serde_json::json!({
            "command": "cargo test",
            "output": "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
        }),
        EvidenceKind::CommandResult => serde_json::json!({ "command": "true", "exit_code": 0 }),
        EvidenceKind::LogOutput => serde_json::json!({ "output": "line one\nline two" }),
        EvidenceKind::FileDiff => serde_json::json!({ "files": [] }),
        EvidenceKind::Screenshot => serde_json::json!({}),
    };
    evidence_store::post_evidence(&fx.hub, task, &fx.worker, token, kind, payload)
}

fn reviews(fx: &Fixture) -> Vec<(String, Option<String>)> {
    fx.hub
        .db()
        .read(|conn| {
            let mut stmt =
                conn.prepare("SELECT decision, feedback FROM reviews ORDER BY created_at")?;
            let rows = stmt
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .unwrap()
}

fn inspected(fx: &Fixture, task: TaskId) -> Vec<(EvidenceId, String)> {
    fx.hub
        .db()
        .read(|conn| {
            Ok(evidence_store::latest_for_task(conn, task)?
                .into_iter()
                .map(|record| (record.id, record.checksum_sha256))
                .collect())
        })
        .unwrap()
}

#[test]
fn fake_completion_is_rejected() {
    let fx = setup(vec![task_draft("a", &[EvidenceKind::TestOutput])]);
    let a = task(&fx, "Task a");
    let result = claim(&fx, a);
    let token = result.lease.unwrap().fencing_token;
    start(&fx, a, token);

    // Prose claim, no test_output record.
    let err = post(&fx, a, token, EvidenceKind::Assertion).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::EVIDENCE_INVALID);
    assert!(err.to_string().contains("test_output"));

    let state: TaskState = fx
        .hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT state FROM tasks WHERE id = ?1",
                [a.to_string()],
                |row| row.get::<_, String>(0),
            )?)
        })
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(state, TaskState::InProgress);

    // Supplying the required kind advances to review.
    let token = fx
        .hub
        .db()
        .read(|conn| crate::lease::active_for_task(conn, a))
        .unwrap()
        .unwrap()
        .fencing_token;
    post(&fx, a, token, EvidenceKind::TestOutput).unwrap();
}

#[test]
fn post_review_approves_and_records_the_review() {
    let fx = setup(vec![task_draft("a", &[EvidenceKind::Assertion])]);
    let a = task(&fx, "Task a");
    let result = claim(&fx, a);
    let token = result.lease.unwrap().fencing_token;
    start(&fx, a, token);
    post(&fx, a, token, EvidenceKind::Assertion).unwrap();

    let outcome = post_review(
        &fx.hub,
        a,
        &fx.reviewer,
        true,
        Some("looks good"),
        inspected(&fx, a),
    )
    .unwrap();

    assert_eq!(outcome.task.state, TaskState::Approved);
    assert_eq!(
        reviews(&fx),
        vec![("approved".to_string(), Some("looks good".to_string()))]
    );
}

#[test]
fn self_review_is_blocked_and_leaves_no_review_row() {
    let fx = setup(vec![task_draft("a", &[EvidenceKind::Assertion])]);
    let a = task(&fx, "Task a");
    // A leader is reviewer-tier, so the self check is what stops them.
    let leader = register_agent(&fx.hub, Tier::Leader);

    let result = fx
        .hub
        .apply_event(a, TaskEvent::Claim, &leader, EventInput::default())
        .unwrap();
    let token = result.lease.unwrap().fencing_token;
    fx.hub
        .apply_event(
            a,
            TaskEvent::Start,
            &leader,
            EventInput {
                fencing_token: Some(token),
                ..Default::default()
            },
        )
        .unwrap();
    evidence_store::post_evidence(
        &fx.hub,
        a,
        &leader,
        token,
        EvidenceKind::Assertion,
        serde_json::json!({ "text": "worked on it" }),
    )
    .unwrap();

    let err = post_review(&fx.hub, a, &leader, true, None, inspected(&fx, a)).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::REVIEW_SELF);
    assert!(reviews(&fx).is_empty());
}

#[test]
fn stale_evidence_review_is_rejected() {
    let fx = setup(vec![task_draft("a", &[EvidenceKind::Assertion])]);
    let a = task(&fx, "Task a");
    let result = claim(&fx, a);
    let token = result.lease.unwrap().fencing_token;
    start(&fx, a, token);
    post(&fx, a, token, EvidenceKind::Assertion).unwrap();

    let mut stale = inspected(&fx, a);
    stale[0].1 = "0".repeat(64);
    let err = post_review(&fx.hub, a, &fx.reviewer, true, None, stale).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::REVIEW_STALE_EVIDENCE);
    assert!(reviews(&fx).is_empty());

    // Inspecting nothing is equally stale.
    let err = post_review(&fx.hub, a, &fx.reviewer, true, None, vec![]).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::REVIEW_STALE_EVIDENCE);
}

#[test]
fn third_rejection_escalates_and_a_human_can_resolve() {
    let fx = setup(vec![task_draft("a", &[EvidenceKind::Assertion])]);
    let a = task(&fx, "Task a");
    let result = claim(&fx, a);
    let mut token = result.lease.unwrap().fencing_token;
    start(&fx, a, token);

    for round in 1..=3 {
        evidence_store::post_evidence(
            &fx.hub,
            a,
            &fx.worker,
            token,
            EvidenceKind::Assertion,
            serde_json::json!({ "text": format!("attempt round {round}") }),
        )
        .unwrap();
        let rejected = fx
            .hub
            .apply_event(
                a,
                TaskEvent::Reject,
                &fx.reviewer,
                EventInput {
                    review_feedback: Some(format!("round {round}")),
                    inspected_json: Some("[]".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        if round < 3 {
            assert_eq!(rejected.to, TaskState::InProgress);
            token = rejected
                .lease
                .expect("rejection hands a fresh lease")
                .fencing_token;
        } else {
            assert_eq!(rejected.to, TaskState::Blocked);
            assert!(rejected.lease.is_none());
        }
    }

    let escalation_id: EscalationId = fx
        .hub
        .db()
        .read(|conn| {
            let raw: String = conn.query_row(
                "SELECT id FROM escalations WHERE task_id = ?1 AND status = 'open'",
                [a.to_string()],
                |row| row.get(0),
            )?;
            Ok(raw.parse().unwrap())
        })
        .unwrap();

    // Agents cannot resolve escalations.
    let err = escalation::resolve(
        &fx.hub,
        escalation_id,
        EscalationAction::ResetCounter,
        None,
        &fx.worker,
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_FORBIDDEN);

    let resumed = escalation::resolve(
        &fx.hub,
        escalation_id,
        EscalationAction::ResetCounter,
        Some("fresh start"),
        &Actor::human(),
    )
    .unwrap();
    assert_eq!(resumed.state, TaskState::InReview);
    assert_eq!(resumed.rejection_count, 0);

    // Resolving again is rejected: the escalation is no longer open.
    let err = escalation::resolve(
        &fx.hub,
        escalation_id,
        EscalationAction::CancelHold,
        None,
        &Actor::human(),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::ESCALATION_NOT_OPEN);
}

mod extra;
