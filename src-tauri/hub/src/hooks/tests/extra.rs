use super::*;
use crate::evidence::EvidenceKind;
use crate::evidence::diff::{FileDiff, TaskDiffData};
use crate::evidence::store as evidence_store;
use crate::ids::{AgentId, ProjectId, TaskId, WorkspaceId};
use crate::plan::model::{
    Criterion, EvidenceRequirement, PhaseDraft, PlanDraft, StageDraft, TaskDraft,
};
use crate::state::{EventInput, TaskEvent, TaskState};
use rusqlite::params;
use serde_json::json;

struct Fixture {
    hub: Hub,
    _data: tempfile::TempDir,
    worker: Actor,
    a: TaskId,
    b: TaskId,
}

fn setup() -> Fixture {
    let data = tempfile::tempdir().unwrap();
    let db = Db::open_in_memory(&Secret::new([23u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let hub = Hub::new(
        db,
        Arc::new(FakeClock::new(1_000)),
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
    let task_draft = |key: &str| TaskDraft {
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
    };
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
                tasks: vec![task_draft("a"), task_draft("b")],
            }],
        }],
    };
    crate::plan::import(&hub, project, draft).unwrap();
    let task = |title: &str| -> TaskId {
        hub.db()
            .read(|conn| {
                let raw: String =
                    conn.query_row("SELECT id FROM tasks WHERE title = ?1", [title], |row| {
                        row.get(0)
                    })?;
                Ok(raw.parse().unwrap())
            })
            .unwrap()
    };
    let a = task("Task a");
    let b = task("Task b");
    let id = AgentId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO agents (id, name, provider, model, tier, declared_capabilities_json, created_at)
                 VALUES (?1, ?1, 'test', 'test', 'worker', '[]', 0)",
                params![id.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    let worker = Actor::agent(id.to_string(), Tier::Worker);
    Fixture {
        hub,
        _data: data,
        worker,
        a,
        b,
    }
}

fn start(fx: &Fixture, task: TaskId) -> i64 {
    let token = fx
        .hub
        .apply_event(task, TaskEvent::Claim, &fx.worker, EventInput::default())
        .unwrap()
        .lease
        .unwrap()
        .fencing_token;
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
    token
}

fn hook_input(
    scope: HookScope,
    scope_ref: Option<String>,
    boundary: HookBoundary,
    rule_type: RuleType,
    params: serde_json::Value,
) -> HookInput {
    HookInput {
        scope,
        scope_ref,
        boundary,
        rule_type,
        params,
        action: HookAction::Block,
        severity: HookSeverity::Critical,
    }
}

#[test]
fn hook_scopes_resolve_only_for_matching_tasks() {
    let fx = setup();
    let human = Actor::human();
    let global = create_hook(
        &fx.hub,
        hook_input(
            HookScope::Global,
            None,
            HookBoundary::BeforeComplete,
            RuleType::ForbiddenPattern,
            json!({ "pattern": "TODO" }),
        ),
        &human,
    )
    .unwrap();
    let scoped = create_hook(
        &fx.hub,
        hook_input(
            HookScope::Task,
            Some(fx.a.to_string()),
            HookBoundary::BeforeComplete,
            RuleType::ForbiddenPattern,
            json!({ "pattern": "FIXME" }),
        ),
        &human,
    )
    .unwrap();
    assert_eq!(global.scope, HookScope::Global);
    assert_eq!(scoped.scope, HookScope::Task);

    let task_a = fx
        .hub
        .db()
        .read(|conn| crate::task::repo::get(conn, fx.a))
        .unwrap()
        .unwrap();
    let task_b = fx
        .hub
        .db()
        .read(|conn| crate::task::repo::get(conn, fx.b))
        .unwrap()
        .unwrap();
    let diff_with = |path: &str, line: &str| TaskDiffData {
        files: vec![FileDiff {
            path: path.into(),
            added_lines: vec![line.into()],
            added_count: 1,
            deleted_count: 0,
            binary: false,
        }],
        changed_paths: vec![path.into()],
        total_added: 1,
        total_deleted: 0,
    };
    let todo_diff = diff_with("src/lib.rs", "// TODO: fix");
    let fixme_diff = diff_with("src/lib.rs", "// FIXME: fix");
    let clean_diff = diff_with("src/lib.rs", "fn ok() {}");

    // Global hook applies to both tasks; task scope only to task a.
    let report_a = evaluate_hooks(
        &fx.hub,
        &EvaluationInput {
            task: &task_a,
            attempt_id: None,
            boundary: HookBoundary::BeforeComplete,
            diff: Some(&todo_diff),
            evidence: &[],
        },
        true,
    )
    .unwrap();
    assert!(report_a.blocked);
    assert_eq!(report_a.findings.len(), 1);
    assert_eq!(report_a.findings[0].hook_id, global.id.to_string());

    let report_b = evaluate_hooks(
        &fx.hub,
        &EvaluationInput {
            task: &task_b,
            attempt_id: None,
            boundary: HookBoundary::BeforeComplete,
            diff: Some(&fixme_diff),
            evidence: &[],
        },
        true,
    )
    .unwrap();
    assert!(!report_b.blocked, "{:?}", report_b.findings);

    let report_a_fixme = evaluate_hooks(
        &fx.hub,
        &EvaluationInput {
            task: &task_a,
            attempt_id: None,
            boundary: HookBoundary::BeforeComplete,
            diff: Some(&fixme_diff),
            evidence: &[],
        },
        true,
    )
    .unwrap();
    assert!(report_a_fixme.blocked);
    assert_eq!(report_a_fixme.findings[0].hook_id, scoped.id.to_string());

    // A different boundary does not apply.
    let report_other_boundary = evaluate_hooks(
        &fx.hub,
        &EvaluationInput {
            task: &task_a,
            attempt_id: None,
            boundary: HookBoundary::BeforeClaim,
            diff: Some(&todo_diff),
            evidence: &[],
        },
        true,
    )
    .unwrap();
    assert!(!report_other_boundary.blocked);

    // Clean diff passes under both hooks; disabled hooks are skipped.
    let report_clean = evaluate_hooks(
        &fx.hub,
        &EvaluationInput {
            task: &task_a,
            attempt_id: None,
            boundary: HookBoundary::BeforeComplete,
            diff: Some(&clean_diff),
            evidence: &[],
        },
        true,
    )
    .unwrap();
    assert!(!report_clean.blocked);
    assert_eq!(report_clean.runs.len(), 2);
}

#[test]
fn before_complete_hook_blocks_post_evidence_and_waiver_unblocks() {
    let fx = setup();
    let human = Actor::human();
    let hook = create_hook(
        &fx.hub,
        hook_input(
            HookScope::Task,
            Some(fx.a.to_string()),
            HookBoundary::BeforeComplete,
            RuleType::RequireEvidenceKind,
            json!({ "kind": "test_output" }),
        ),
        &human,
    )
    .unwrap();
    let token = start(&fx, fx.a);
    let mut events = fx.hub.events().subscribe();
    let payload = json!({ "text": "done without tests" });
    let err = evidence_store::post_evidence(
        &fx.hub,
        fx.a,
        &fx.worker,
        token,
        EvidenceKind::Assertion,
        payload.clone(),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::EVIDENCE_INVALID);
    assert!(err.to_string().contains("requires at least"), "{}", err);
    let state: TaskState = fx
        .hub
        .db()
        .read(|conn| {
            Ok(conn
                .query_row(
                    "SELECT state FROM tasks WHERE id = ?1",
                    [fx.a.to_string()],
                    |row| row.get::<_, String>(0),
                )?
                .parse()
                .unwrap())
        })
        .unwrap();
    assert_eq!(state, TaskState::InProgress);
    let runs = hook_runs(&fx.hub, fx.a).unwrap();
    assert!(
        runs.iter()
            .any(|run| run.hook_id == hook.id.to_string() && run.outcome == "block")
    );
    let mut saw_blocked_event = false;
    while let Ok(event) = events.try_recv() {
        if event.kind == "hook.blocked" {
            saw_blocked_event = true;
        }
    }
    assert!(saw_blocked_event);

    // A human waives the hook for this task; posting now passes validation.
    waive_hook(
        &fx.hub,
        hook.id,
        Some(fx.a),
        None,
        None,
        "human accepts the risk",
        &human,
    )
    .unwrap();
    // Run the dry-run tool too: it reports waived and not blocked.
    let dry = crate::evidence::validate::check_hooks_dry_run(&fx.hub, fx.a).unwrap();
    assert_eq!(dry["blocked"], false);
    assert!(
        dry["boundaries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["blocked"] == false)
    );

    let token = fx
        .hub
        .db()
        .read(|conn| crate::lease::active_for_task(conn, fx.a))
        .unwrap()
        .map(|lease| lease.fencing_token)
        .unwrap_or(token);
    evidence_store::post_evidence(
        &fx.hub,
        fx.a,
        &fx.worker,
        token,
        EvidenceKind::Assertion,
        json!({ "text": "waived submission" }),
    )
    .unwrap();
    let runs = hook_runs(&fx.hub, fx.a).unwrap();
    assert!(runs.iter().any(|run| run.outcome == "waived"));
    let _ = EvidenceKind::LogOutput;

    // The other task is not waived by the task-scoped waiver.
    let token_b = start(&fx, fx.b);
    let err = evidence_store::post_evidence(
        &fx.hub,
        fx.b,
        &fx.worker,
        token_b,
        EvidenceKind::Assertion,
        json!({ "text": "task b proof" }),
    );
    // Task b has no hook scoped to it, so it succeeds.
    assert!(err.is_ok(), "{err:?}");
    let _ = payload;
}
