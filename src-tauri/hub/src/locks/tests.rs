use std::sync::Arc;

use super::*;
use crate::actor::Actor;
use crate::clock::{Clock, FakeClock};
use crate::db::Db;
use crate::evidence::EvidenceKind;
use crate::ids::{AgentId, PlanVersionId, ProjectId, TaskId, WorkspaceId};
use crate::plan;
use crate::plan::model::{
    Criterion, EvidenceRequirement, PhaseDraft, PlanDraft, StageDraft, TaskDraft,
};
use crate::security::{MemoryStore, Secret};
use crate::state::{EventInput, TaskEvent, TaskTransitionResult};
use crate::tier::Tier;

#[test]
fn path_overlap_matrix() {
    assert!(paths_conflict("src/api", "src/api"));
    assert!(paths_conflict("src/api", "src/api/routes/user.rs"));
    assert!(paths_conflict("src/api/routes/user.rs", "src/api"));
    assert!(!paths_conflict("src/api", "src/apis"));
    assert!(!paths_conflict("src/api", "src/web"));
    assert!(paths_conflict("src/**/*.ts", "src/api/x.ts"));
    assert!(paths_conflict("src/api/x.ts", "src/**/*.ts"));
    assert!(!paths_conflict("src/**/*.ts", "docs/readme.md"));
    // Windows separators and case are normalized.
    assert!(paths_conflict("SRC\\API", "src/api/x.rs"));
    // Trailing slashes and ./ are normalized.
    assert!(paths_conflict("./src/api/", "src/api/x.rs"));
}

#[test]
fn resource_and_path_namespaces_do_not_mix() {
    assert!(keys_conflict("res:db", "res:db"));
    assert!(!keys_conflict("res:db", "res:db2"));
    assert!(!keys_conflict("res:src", "path:src"));
    assert!(keys_conflict("path:src", "path:src/x"));
}

struct Fixture {
    hub: Hub,
    clock: Arc<FakeClock>,
    _data: tempfile::TempDir,
    plan: PlanVersionId,
    worker: Actor,
}

fn task_draft(key: &str) -> TaskDraft {
    TaskDraft {
        key: key.into(),
        title: format!("Task {key}"),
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
    }
}

fn setup() -> Fixture {
    let data = tempfile::tempdir().unwrap();
    let db = Db::open_in_memory(&Secret::new([10u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let clock = Arc::new(FakeClock::new(1_000));
    let hub = Hub::new(
        db,
        clock.clone(),
        Box::new(MemoryStore::new()),
        data.path().to_path_buf(),
    );

    // A project row without a repo is enough for lock tests.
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
                rusqlite::params![project_id.to_string(), workspace_id.to_string()],
            )?;
            Ok(())
        })
        .unwrap();

    let mut a = task_draft("a");
    a.lock_keys = vec!["db".into()];
    a.touches_paths = vec!["src/api".into()];
    let mut b = task_draft("b");
    b.lock_keys = vec!["db".into()];
    let mut c = task_draft("c");
    c.touches_paths = vec!["src/api/routes".into()];
    let d = task_draft("d");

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
                tasks: vec![a, b, c, d],
            }],
        }],
    };
    let imported = plan::import(&hub, project_id, draft).unwrap();
    plan::lock(&hub, imported.plan_version_id, "owner").unwrap();

    let agent_id = AgentId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO agents (id, name, provider, model, tier, declared_capabilities_json, created_at)
                 VALUES (?1, ?1, 'test', 'test', 'worker', '[]', 0)",
                [agent_id.to_string()],
            )?;
            Ok(())
        })
        .unwrap();

    Fixture {
        hub,
        clock,
        _data: data,
        plan: imported.plan_version_id,
        worker: Actor::agent(agent_id.to_string(), Tier::Worker),
    }
}

fn lock_expiries(fx: &Fixture, task: TaskId) -> Vec<Option<i64>> {
    fx.hub
        .db()
        .read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT expires_at FROM resource_locks WHERE task_id = ?1 ORDER BY lock_key",
            )?;
            let rows = stmt
                .query_map([task.to_string()], |row| row.get::<_, Option<i64>>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .unwrap()
}

fn reviewer_actor(fx: &Fixture) -> Actor {
    let id = AgentId::new();
    fx.hub
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO agents (id, name, provider, model, tier, declared_capabilities_json, created_at)
                 VALUES (?1, ?1, 'test', 'test', 'leader', '[]', 0)",
                [id.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    Actor::agent(id.to_string(), Tier::Leader)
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

fn claim(fx: &Fixture, task: TaskId) -> crate::HubResult<TaskTransitionResult> {
    fx.hub
        .apply_event(task, TaskEvent::Claim, &fx.worker, EventInput::default())
}

#[test]
fn contended_locks_block_claims_and_hide_tasks() {
    let fx = setup();
    let a = task(&fx, "Task a");
    let b = task(&fx, "Task b");
    let c = task(&fx, "Task c");
    let d = task(&fx, "Task d");

    claim(&fx, a).unwrap();

    for (other, label) in [(b, "same lock key"), (c, "path prefix")] {
        let err = claim(&fx, other).unwrap_err();
        assert_eq!(err.code(), crate::error::codes::LOCK_CONTENDED, "{label}");
        assert!(err.to_string().contains(&a.to_string()), "{label}: {err}");
    }

    // b and c are hidden while a holds the locks; d is free.
    let available: Vec<TaskId> = available_tasks(&fx.hub, fx.plan, None)
        .unwrap()
        .iter()
        .map(|task| task.id)
        .collect();
    assert!(!available.contains(&b));
    assert!(!available.contains(&c));
    assert!(available.contains(&d));

    // Disjoint paths are fine.
    claim(&fx, d).unwrap();
}

#[test]
fn available_tasks_filters_agent_tier_and_capabilities() {
    let fx = setup();
    let project_id: ProjectId = fx
        .hub
        .db()
        .read(|conn| {
            let raw: String =
                conn.query_row("SELECT id FROM projects LIMIT 1", [], |row| row.get(0))?;
            Ok(raw.parse::<ProjectId>().unwrap())
        })
        .unwrap();
    let mut rust = task_draft("rust");
    rust.min_tier = Tier::Specialist;
    rust.required_capabilities = vec!["rust".into()];
    let plain = task_draft("plain");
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
                tasks: vec![rust, plain],
            }],
        }],
    };
    let imported = plan::import(&fx.hub, project_id, draft).unwrap();
    plan::lock(&fx.hub, imported.plan_version_id, "owner").unwrap();

    // The fixture worker declares no capabilities and only meets worker tier.
    let titles: Vec<String> = available_tasks(&fx.hub, imported.plan_version_id, Some(&fx.worker))
        .unwrap()
        .into_iter()
        .map(|task| task.title)
        .collect();
    assert_eq!(titles, vec!["Task plain"]);

    let rust_agent_id = AgentId::new();
    fx.hub
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO agents (id, name, provider, model, tier, declared_capabilities_json, created_at)
                 VALUES (?1, ?1, 'test', 'test', 'specialist', '[\"rust\"]', 0)",
                [rust_agent_id.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    let rust_agent = Actor::agent(rust_agent_id.to_string(), Tier::Specialist);
    let titles: Vec<String> = available_tasks(&fx.hub, imported.plan_version_id, Some(&rust_agent))
        .unwrap()
        .into_iter()
        .map(|task| task.title)
        .collect();
    assert_eq!(titles, vec!["Task rust", "Task plain"]);
}

#[test]
fn releasing_a_task_frees_its_locks() {
    let fx = setup();
    let a = task(&fx, "Task a");
    let b = task(&fx, "Task b");

    let result = claim(&fx, a).unwrap();
    let token = result.lease.unwrap().fencing_token;

    let held: Vec<String> = fx.hub.db().read(|conn| held_by(conn, a)).unwrap();
    assert_eq!(held.len(), 2); // res:db and path:src/api

    fx.hub
        .apply_event(
            a,
            TaskEvent::Release,
            &fx.worker,
            EventInput {
                fencing_token: Some(token),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        fx.hub
            .db()
            .read(|conn| held_by(conn, a))
            .unwrap()
            .is_empty()
    );

    claim(&fx, b).unwrap();
}

#[test]
fn expired_locks_are_ignored() {
    let fx = setup();
    let a = task(&fx, "Task a");
    let b = task(&fx, "Task b");

    claim(&fx, a).unwrap();
    // Force a's locks to look expired and sweep them.
    fx.hub
        .db()
        .write(|tx| {
            tx.execute("UPDATE resource_locks SET expires_at = 0", [])?;
            Ok(())
        })
        .unwrap();
    crate::lease::sweep(&fx.hub, fx.hub.clock().now_ms()).unwrap();

    claim(&fx, b).unwrap();
}

#[test]
fn renew_extends_lease_and_locks() {
    let fx = setup();
    let a = task(&fx, "Task a");
    let b = task(&fx, "Task b");
    let grant = claim(&fx, a).unwrap().lease.unwrap();
    let original_expiry = grant.expires_at;

    // 20 minutes in, the agent renews its lease. Locks must move with it.
    fx.clock.advance(20 * 60_000);
    let renewed = crate::lease::renew(&fx.hub, a, grant.fencing_token, &fx.worker).unwrap();
    assert!(renewed.expires_at > original_expiry);
    let expiries = lock_expiries(&fx, a);
    assert_eq!(expiries.len(), 2);
    assert!(
        expiries
            .iter()
            .all(|expiry| *expiry == Some(renewed.expires_at)),
        "locks must expire with the renewed lease: {expiries:?}"
    );

    // Past the original lease/lock expiry the renewed lease still owns both.
    fx.clock.set(original_expiry + 1);
    crate::lease::sweep(&fx.hub, fx.clock.now_ms()).unwrap();
    let err = claim(&fx, b).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LOCK_CONTENDED);
    assert_eq!(fx.hub.db().read(|conn| held_by(conn, a)).unwrap().len(), 2);
}

#[test]
fn locks_are_held_through_review_until_merge() {
    let fx = setup();
    let a = task(&fx, "Task a");
    let b = task(&fx, "Task b");
    let token = claim(&fx, a).unwrap().lease.unwrap().fencing_token;
    for event in [TaskEvent::Start, TaskEvent::PostEvidence] {
        fx.hub
            .apply_event(
                a,
                event,
                &fx.worker,
                EventInput {
                    fencing_token: Some(token),
                    ..Default::default()
                },
            )
            .unwrap();
    }
    fx.hub
        .apply_event(
            a,
            TaskEvent::ValidationPassed,
            &Actor::system(),
            EventInput::default(),
        )
        .unwrap();

    // The task waits in review far longer than a lease lasts.
    fx.clock.advance(5 * 60 * 60_000);
    let swept = crate::lease::sweep(&fx.hub, fx.clock.now_ms()).unwrap();
    assert!(swept.is_empty());
    let expiries = lock_expiries(&fx, a);
    assert_eq!(expiries, vec![None, None]);
    let err = claim(&fx, b).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LOCK_CONTENDED);

    // Approval alone does not release the locks; the merge does.
    let reviewer = reviewer_actor(&fx);
    fx.hub
        .apply_event(a, TaskEvent::Approve, &reviewer, EventInput::default())
        .unwrap();
    let err = claim(&fx, b).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LOCK_CONTENDED);

    fx.hub
        .apply_event(
            a,
            TaskEvent::MergeOk,
            &Actor::system(),
            EventInput {
                merge_commit: Some("abc123".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        fx.hub
            .db()
            .read(|conn| held_by(conn, a))
            .unwrap()
            .is_empty()
    );
    claim(&fx, b).unwrap();
}

#[test]
fn rejected_task_rearms_lock_expiry_with_new_lease() {
    let fx = setup();
    let a = task(&fx, "Task a");
    let b = task(&fx, "Task b");
    let token = claim(&fx, a).unwrap().lease.unwrap().fencing_token;
    for event in [TaskEvent::Start, TaskEvent::PostEvidence] {
        fx.hub
            .apply_event(
                a,
                event,
                &fx.worker,
                EventInput {
                    fencing_token: Some(token),
                    ..Default::default()
                },
            )
            .unwrap();
    }
    fx.hub
        .apply_event(
            a,
            TaskEvent::ValidationPassed,
            &Actor::system(),
            EventInput::default(),
        )
        .unwrap();
    fx.clock.advance(2 * 60 * 60_000);

    let reviewer = reviewer_actor(&fx);
    let rejected = fx
        .hub
        .apply_event(a, TaskEvent::Reject, &reviewer, EventInput::default())
        .unwrap();
    let grant = rejected.lease.expect("reject grants a fresh lease");
    assert!(grant.fencing_token > token);
    assert_eq!(
        lock_expiries(&fx, a),
        vec![Some(grant.expires_at), Some(grant.expires_at)]
    );

    // The fresh lease keeps blocking others until it expires.
    let err = claim(&fx, b).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::LOCK_CONTENDED);
    fx.clock.advance(31 * 60_000);
    crate::lease::sweep(&fx.hub, fx.clock.now_ms()).unwrap();
    claim(&fx, b).unwrap();
}
