//! Generic audit coverage: every public mutating service function must append
//! at least one audit row in the same transaction (decision D10).

use std::path::Path;
use std::sync::Arc;

use rusqlite::params;
use serde_json::json;

use crate::Hub;
use crate::actor::Actor;
use crate::agents::{self, NewAgent};
use crate::audit::{self, AuditRange};
use crate::clock::{Clock, FakeClock};
use crate::cost::guard::{self, Budget, BudgetScope, OverLimitAction, UsageInput};
use crate::cost::prices::{self, PriceRow};
use crate::db::Db;
use crate::escalation::{self, EscalationAction};
use crate::evidence::EvidenceKind;
use crate::evidence::store as evidence_store;
use crate::ids::{EscalationId, StageId, TaskId};
use crate::plan::{self, PlanDraft};
use crate::project::{self, NewProject};
use crate::review;
use crate::security::{MemoryStore, Secret};
use crate::settings::{self, Scope};
use crate::state::{EventInput, TaskEvent};
use crate::tier::Tier;
use crate::workspace::{self, CreateWorkspace};

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn init_repo(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    git(
        dir,
        &[
            "-c",
            "user.email=t@example.com",
            "-c",
            "user.name=Test",
            "commit",
            "--allow-empty",
            "-m",
            "init",
        ],
    );
}

fn commit_file(worktree: &Path, name: &str, content: &str) {
    std::fs::write(worktree.join(name), content).unwrap();
    git(worktree, &["add", "."]);
    git(
        worktree,
        &[
            "-c",
            "user.email=t@example.com",
            "-c",
            "user.name=Test",
            "commit",
            "-q",
            "-m",
            "work",
        ],
    );
}

fn audit_count(hub: &Hub) -> i64 {
    hub.db()
        .read(|conn| Ok(conn.query_row("SELECT count(*) FROM audit_log", [], |row| row.get(0))?))
        .unwrap()
}

/// Run one mutating service call and assert it appended at least one audit row.
fn audited<T>(hub: &Hub, label: &str, f: impl FnOnce() -> T) -> T {
    let before = audit_count(hub);
    let out = f();
    let after = audit_count(hub);
    assert!(
        after > before,
        "{label}: expected at least one audit row (before {before}, after {after})"
    );
    out
}

fn task_by_title(hub: &Hub, title: &str) -> TaskId {
    hub.db()
        .read(|conn| {
            let raw: String =
                conn.query_row("SELECT id FROM tasks WHERE title = ?1", [title], |row| {
                    row.get(0)
                })?;
            Ok(raw.parse::<TaskId>().unwrap())
        })
        .unwrap()
}

fn inspected(hub: &Hub, task: TaskId) -> Vec<(crate::ids::EvidenceId, String)> {
    hub.db()
        .read(|conn| evidence_store::latest_for_task(conn, task))
        .unwrap()
        .into_iter()
        .map(|record| (record.id, record.checksum_sha256))
        .collect()
}

fn with_token(token: i64) -> EventInput {
    EventInput {
        fencing_token: Some(token),
        ..Default::default()
    }
}

#[test]
fn every_mutating_service_function_writes_an_audit_row() {
    let data = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    init_repo(repo.path());
    let db = Db::open_in_memory(&Secret::new([21u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let clock = Arc::new(FakeClock::new(10_000));
    let hub = Hub::new(
        db,
        clock.clone(),
        Box::new(MemoryStore::new()),
        data.path().to_path_buf(),
    );
    let human = Actor::human();

    // Workspace and settings.
    let ws = audited(&hub, "workspace::create", || {
        workspace::create(
            &hub,
            CreateWorkspace {
                name: "ws".into(),
                ..Default::default()
            },
        )
        .unwrap()
    });
    audited(&hub, "workspace::rename", || {
        workspace::rename(&hub, ws.id, "ws2").unwrap()
    });
    audited(&hub, "workspace::open", || {
        workspace::open(&hub, ws.id).unwrap()
    });
    audited(&hub, "workspace::archive", || {
        workspace::archive(&hub, ws.id).unwrap()
    });
    audited(&hub, "workspace::unarchive", || {
        workspace::unarchive(&hub, ws.id).unwrap()
    });
    audited(&hub, "settings::set", || {
        settings::set(&hub, Scope::Computer, None, "test.key", json!(1)).unwrap()
    });

    // Project, plan import and lock.
    let project = audited(&hub, "project::create", || {
        project::create(
            &hub,
            NewProject {
                workspace_id: ws.id,
                name: "Proj".into(),
                repo_path: repo.path().to_string_lossy().into_owned(),
                base_branch: None,
            },
        )
        .unwrap()
    });
    let draft: PlanDraft =
        serde_json::from_str(include_str!("../../fixtures/plan-v1.json")).unwrap();
    let imported = audited(&hub, "plan::import", || {
        plan::import(&hub, project.id, draft).unwrap()
    });
    audited(&hub, "plan::lock", || {
        plan::lock(&hub, imported.plan_version_id, "owner").unwrap()
    });

    // Agents.
    let worker_token = audited(&hub, "agents::issue_token (worker)", || {
        agents::issue_token(
            &hub,
            NewAgent {
                name: "worker".into(),
                provider: "test".into(),
                model: "test".into(),
                tier: Tier::Worker,
                declared_capabilities: vec![],
            },
        )
        .unwrap()
    });
    let worker = Actor::agent(worker_token.agent.id.to_string(), Tier::Worker);
    let reviewer = audited(&hub, "agents::issue_token (reviewer)", || {
        agents::issue_token(
            &hub,
            NewAgent {
                name: "reviewer".into(),
                provider: "test".into(),
                model: "test".into(),
                tier: Tier::Leader,
                declared_capabilities: vec![],
            },
        )
        .unwrap()
    });
    let reviewer = Actor::agent(reviewer.agent.id.to_string(), Tier::Leader);
    let specialist = audited(&hub, "agents::issue_token (specialist)", || {
        agents::issue_token(
            &hub,
            NewAgent {
                name: "specialist".into(),
                provider: "test".into(),
                model: "test".into(),
                tier: Tier::Specialist,
                declared_capabilities: vec!["git".into(), "laravel".into()],
            },
        )
        .unwrap()
    });
    let specialist_actor = Actor::agent(specialist.agent.id.to_string(), Tier::Specialist);

    // Task lifecycle: claim, start (worktree), renew, evidence, review, merge.
    let repo_init = task_by_title(&hub, "Initialise repository");
    let grant = audited(&hub, "apply_event(claim)", || {
        hub.apply_event(repo_init, TaskEvent::Claim, &worker, EventInput::default())
            .unwrap()
            .lease
            .unwrap()
    });
    audited(&hub, "apply_event(start)", || {
        hub.apply_event(
            repo_init,
            TaskEvent::Start,
            &worker,
            with_token(grant.fencing_token),
        )
        .unwrap()
    });
    audited(&hub, "lease::renew", || {
        crate::lease::renew(&hub, repo_init, grant.fencing_token, &worker).unwrap()
    });
    let worktree = hub
        .db()
        .read(|conn| crate::task::repo::get(conn, repo_init))
        .unwrap()
        .unwrap()
        .worktree_path
        .unwrap();
    commit_file(Path::new(&worktree), "README.md", "hello");
    audited(&hub, "evidence::post_evidence", || {
        evidence_store::post_evidence(
            &hub,
            repo_init,
            &worker,
            grant.fencing_token,
            EvidenceKind::CommandResult,
            json!({ "command": "git status", "exit_code": 0 }),
        )
        .unwrap()
    });
    let inspected_repo_init = inspected(&hub, repo_init);
    audited(&hub, "review::post_review (approve + merge)", || {
        review::post_review(
            &hub,
            repo_init,
            &reviewer,
            true,
            Some("looks good"),
            inspected_repo_init,
        )
        .unwrap()
    });

    // Second task: hold/resume, reject loop, approve, merge.
    let ci = task_by_title(&hub, "Add CI pipeline");
    let grant = hub
        .apply_event(ci, TaskEvent::Claim, &worker, EventInput::default())
        .unwrap()
        .lease
        .unwrap();
    hub.apply_event(
        ci,
        TaskEvent::Start,
        &worker,
        with_token(grant.fencing_token),
    )
    .unwrap();
    audited(&hub, "apply_event(hold)", || {
        hub.apply_event(ci, TaskEvent::Hold, &human, EventInput::default())
            .unwrap()
    });
    audited(&hub, "apply_event(resume)", || {
        hub.apply_event(ci, TaskEvent::Resume, &human, EventInput::default())
            .unwrap()
    });
    let grant = hub
        .apply_event(ci, TaskEvent::Claim, &worker, EventInput::default())
        .unwrap()
        .lease
        .unwrap();
    hub.apply_event(
        ci,
        TaskEvent::Start,
        &worker,
        with_token(grant.fencing_token),
    )
    .unwrap();
    evidence_store::post_evidence(
        &hub,
        ci,
        &worker,
        grant.fencing_token,
        EvidenceKind::TestOutput,
        json!({
            "command": "cargo test",
            "output": "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
        }),
    )
    .unwrap();
    audited(&hub, "review::post_review (reject)", || {
        review::post_review(
            &hub,
            ci,
            &reviewer,
            false,
            Some("fix it"),
            inspected(&hub, ci),
        )
        .unwrap()
    });
    let fresh = hub
        .db()
        .read(|conn| crate::lease::active_for_task(conn, ci))
        .unwrap()
        .expect("reject grants a fresh lease");
    evidence_store::post_evidence(
        &hub,
        ci,
        &worker,
        fresh.fencing_token,
        EvidenceKind::TestOutput,
        json!({
            "command": "cargo test",
            "output": "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
        }),
    )
    .unwrap();
    audited(&hub, "review::post_review (approve + merge)", || {
        review::post_review(&hub, ci, &reviewer, true, Some("ok"), inspected(&hub, ci)).unwrap()
    });

    // Stage 2 needs a human signoff.
    let stage_two: StageId = hub
        .db()
        .read(|conn| {
            let raw: String = conn.query_row(
                "SELECT id FROM stages WHERE plan_version_id = ?1 AND ordinal = 1",
                [imported.plan_version_id.to_string()],
                |row| row.get(0),
            )?;
            Ok(raw.parse::<StageId>().unwrap())
        })
        .unwrap();
    audited(&hub, "state::sign_off_stage", || {
        crate::state::sign_off_stage(&hub, stage_two, "owner").unwrap()
    });

    // Lease expiry, escalation resolve.
    let api = task_by_title(&hub, "Build API");
    let grant = hub
        .apply_event(
            api,
            TaskEvent::Claim,
            &specialist_actor,
            EventInput::default(),
        )
        .unwrap()
        .lease
        .unwrap();
    hub.apply_event(
        api,
        TaskEvent::Start,
        &specialist_actor,
        with_token(grant.fencing_token),
    )
    .unwrap();
    clock.advance(31 * 60_000);
    audited(&hub, "lease::sweep (lease expiry)", || {
        crate::lease::sweep(&hub, clock.now_ms()).unwrap()
    });
    let grant = hub
        .apply_event(
            api,
            TaskEvent::Claim,
            &specialist_actor,
            EventInput::default(),
        )
        .unwrap()
        .lease
        .unwrap();
    hub.apply_event(
        api,
        TaskEvent::Start,
        &specialist_actor,
        with_token(grant.fencing_token),
    )
    .unwrap();
    hub.apply_event(api, TaskEvent::Hold, &human, EventInput::default())
        .unwrap();
    let escalation_id = EscalationId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO escalations (id, task_id, level, status, created_at)
                 VALUES (?1, ?2, 'leader', 'open', 0)",
                params![escalation_id.to_string(), api.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    audited(&hub, "escalation::resolve", || {
        escalation::resolve(
            &hub,
            escalation_id,
            EscalationAction::CancelHold,
            Some("released"),
            &human,
        )
        .unwrap()
    });

    // Cost: price table, budgets, usage, enforcement, project resume.
    audited(&hub, "prices::price_table_set", || {
        prices::price_table_set(
            &hub,
            PriceRow {
                provider: "custom".into(),
                model: "local".into(),
                input_micro_usd_per_mtok: 1,
                output_micro_usd_per_mtok: 2,
                cached_input_micro_usd_per_mtok: None,
                effective_from: 0,
            },
        )
        .unwrap()
    });
    let budget = audited(&hub, "guard::budget_set", || {
        guard::budget_set(
            &hub,
            Budget {
                id: crate::ids::BudgetId::new().to_string(),
                scope: BudgetScope::Project,
                scope_id: project.id.to_string(),
                token_limit: None,
                cost_limit_micro_usd: Some(100),
                warn_threshold_pct: 80,
                over_limit_action: OverLimitAction::PauseProject,
            },
        )
        .unwrap()
    });
    let usage = |cost: i64| UsageInput {
        project_id: project.id,
        task_id: Some(api),
        stage_id: Some(stage_two),
        agent_id: None,
        provider: "test".into(),
        model: "test-model".into(),
        input_tokens: 0,
        output_tokens: 0,
        cached_tokens: 0,
        cost_micro_usd: Some(cost),
        source: "test".into(),
    };
    audited(&hub, "guard::record_usage", || {
        guard::record_usage(&hub, usage(0)).unwrap()
    });
    let outcome = audited(&hub, "guard::report_usage (breach + project pause)", || {
        guard::report_usage(&hub, usage(100)).unwrap()
    });
    assert!(outcome.enforcement_errors.is_empty(), "{outcome:?}");
    assert_eq!(outcome.breaches.len(), 1);
    assert_eq!(outcome.breaches[0].budget_id, budget.id);
    audited(&hub, "guard::project_resume", || {
        guard::project_resume(&hub, project.id, &human).unwrap()
    });

    // Phase 3: hooks, waivers, review policy/leases, vault export, leader
    // escalation action and project pause.
    let hook = audited(&hub, "hooks::create_hook", || {
        crate::hooks::create_hook(
            &hub,
            crate::hooks::HookInput {
                scope: crate::hooks::HookScope::Global,
                scope_ref: None,
                boundary: crate::hooks::HookBoundary::BeforeComplete,
                rule_type: crate::hooks::RuleType::PathGuard,
                params: json!({ "deny_globs": ["infra/**"] }),
                action: crate::hooks::HookAction::Warn,
                severity: crate::hooks::HookSeverity::Info,
            },
            &human,
        )
        .unwrap()
    });
    let hook_input = crate::hooks::HookInput {
        scope: crate::hooks::HookScope::Global,
        scope_ref: None,
        boundary: crate::hooks::HookBoundary::BeforeComplete,
        rule_type: crate::hooks::RuleType::PathGuard,
        params: json!({ "deny_globs": ["infra/**", "secrets/**"] }),
        action: crate::hooks::HookAction::Warn,
        severity: crate::hooks::HookSeverity::Warning,
    };
    audited(&hub, "hooks::update_hook", || {
        crate::hooks::update_hook(&hub, hook.id, hook_input, &human).unwrap()
    });
    audited(&hub, "hooks::set_hook_enabled", || {
        crate::hooks::set_hook_enabled(&hub, hook.id, false, &human).unwrap()
    });
    audited(&hub, "hooks::waive_hook", || {
        crate::hooks::waive_hook(
            &hub,
            hook.id,
            Some(api),
            None,
            None,
            "phase 3 audit coverage waiver",
            &human,
        )
        .unwrap()
    });

    // Raise the budget so the remaining Phase 3 flow is not paused by the
    // earlier breach test.
    audited(&hub, "guard::budget_set (raise limit)", || {
        guard::budget_set(
            &hub,
            Budget {
                id: budget.id.clone(),
                scope: BudgetScope::Project,
                scope_id: project.id.to_string(),
                token_limit: None,
                cost_limit_micro_usd: Some(1_000_000),
                warn_threshold_pct: 80,
                over_limit_action: OverLimitAction::PauseProject,
            },
        )
        .unwrap()
    });

    // Put `api` in review.
    let grant = hub
        .apply_event(
            api,
            TaskEvent::Claim,
            &specialist_actor,
            EventInput::default(),
        )
        .unwrap()
        .lease
        .unwrap();
    hub.apply_event(
        api,
        TaskEvent::Start,
        &specialist_actor,
        with_token(grant.fencing_token),
    )
    .unwrap();
    audited(&hub, "evidence::post_evidence (phase 3)", || {
        evidence_store::post_evidence(
            &hub,
            api,
            &specialist_actor,
            grant.fencing_token,
            EvidenceKind::TestOutput,
            json!({
                "command": "cargo test",
                "output": "test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
"
            }),
        )
        .unwrap()
    });

    // Review policy, review leases and pin/reassign/human decision.
    let policy = crate::review::ReviewPolicy {
        approvals_required: 1,
        ..Default::default()
    };
    audited(&hub, "review::set_policy", || {
        crate::review::policy::set_policy(
            &hub,
            crate::review::ReviewScope::Task,
            &api.to_string(),
            policy,
            &human,
        )
        .unwrap()
    });
    let lease_grant = audited(&hub, "review::claim_review", || {
        crate::review::claim_review(&hub, api, &reviewer).unwrap()
    });
    audited(&hub, "review::release_review", || {
        crate::review::release_review(&hub, api, Some(lease_grant.fencing_token), &reviewer)
            .unwrap()
    });
    audited(&hub, "review::claim_review (again)", || {
        crate::review::claim_review(&hub, api, &reviewer).unwrap()
    });

    // Leader-level escalation action: send back with guidance.
    let opened =
        crate::escalation::open_escalation(&hub, api, "validation_failure_loop", None).unwrap();
    assert_eq!(opened.level, "leader");
    audited(
        &hub,
        "escalation::resolve_escalation (leader guidance)",
        || {
            crate::escalation::resolve_escalation(
                &hub,
                opened.id,
                "send_back_with_guidance",
                Some("add coverage"),
                &reviewer,
            )
            .unwrap()
        },
    );
    audited(&hub, "review::pin_reviewer", || {
        crate::review::pin_reviewer(
            &hub,
            api,
            Some(reviewer.id_str().unwrap().parse().unwrap()),
            &human,
        )
        .unwrap()
    });
    audited(&hub, "review::reassign_review", || {
        crate::review::reassign_review(
            &hub,
            api,
            Some(reviewer.id_str().unwrap().parse().unwrap()),
            &human,
        )
        .unwrap()
    });
    let to_decide = inspected(&hub, api);
    audited(&hub, "review::human_decide", || {
        crate::review::human_decide(&hub, api, true, Some("human approval"), to_decide, &human)
            .unwrap()
    });

    // Vault export is audited.
    let stored = crate::evidence::vault::put(&hub, b"audit export artifact").unwrap();
    let artifact = hub
        .db()
        .write(|tx| {
            crate::evidence::vault::insert_artifact_in_tx(
                tx,
                None,
                api,
                "log_output",
                &stored,
                "text/plain",
                Some("audit.txt"),
                1,
            )
        })
        .unwrap();
    let export_dir = tempfile::tempdir().unwrap();
    let destination = export_dir.path().join("audit-export.txt");
    audited(&hub, "evidence::vault::export", || {
        crate::evidence::vault::export(&hub, artifact.id, destination.to_str().unwrap(), &human)
            .unwrap()
    });
    assert_eq!(
        std::fs::read(&destination).unwrap(),
        b"audit export artifact"
    );

    // Project pause is audited (resume uses guard::project_resume below).
    audited(&hub, "project::pause", || {
        project::pause(&hub, project.id, Some("audit coverage"), &human).unwrap()
    });
    audited(&hub, "guard::project_resume (after phase 3 pause)", || {
        guard::project_resume(&hub, project.id, &human).unwrap()
    });

    // Phase 4: providers (Track A).
    audited(&hub, "providers::set_api_key", || {
        crate::providers::service::set_api_key(&hub, ws.id, "anthropic", "sk-ant-audit-1234", None)
            .unwrap()
    });
    let custom_provider = audited(&hub, "providers::custom_upsert", || {
        crate::providers::service::custom_upsert(
            &hub,
            ws.id,
            crate::providers::service::CustomProviderInput {
                id: None,
                display_name: "Audit Custom".into(),
                protocol: "openai-chat".into(),
                base_url: "https://api.example.test/v1".into(),
                requires_key: false,
                api_key: None,
                headers: std::collections::BTreeMap::new(),
                models: vec![],
            },
        )
        .unwrap()
    });
    audited(&hub, "providers::tier_route_set", || {
        crate::providers::service::tier_route_set(
            &hub,
            crate::providers::RouteScope::Workspace,
            &ws.id.to_string(),
            crate::providers::TierRole::Leader,
            vec![crate::providers::service::TierRouteEntry {
                provider_id: "anthropic".into(),
                model_id: "claude-sonnet-4".into(),
                reasoning_effort: None,
                context_override: None,
                allow_cross_provider: true,
            }],
        )
        .unwrap()
    });
    audited(&hub, "providers::disconnect", || {
        crate::providers::service::disconnect(&hub, ws.id, "anthropic").unwrap()
    });
    audited(&hub, "providers::custom_delete", || {
        crate::providers::service::custom_delete(&hub, ws.id, &custom_provider.id).unwrap()
    });

    // Phase 4: chat, memory and terminal (Track B).
    let group = audited(&hub, "chat::create_conversation (group)", || {
        crate::chat::create_conversation(
            &hub,
            project.id,
            crate::chat::ConversationKind::GroupChat,
            Some("Audit group"),
            None,
            &human,
        )
        .unwrap()
    });
    audited(&hub, "chat::send_message (group)", || {
        crate::chat::send_message(
            &hub,
            crate::chat::NewMessage::new(group.id, "Audit message"),
            &human,
        )
        .unwrap()
    });
    let side = audited(&hub, "chat::create_conversation (side question)", || {
        crate::chat::create_conversation(
            &hub,
            project.id,
            crate::chat::ConversationKind::SideQuestion,
            Some("Audit side"),
            None,
            &human,
        )
        .unwrap()
    });
    let side_answer = audited(&hub, "chat::send_message (side answer)", || {
        crate::chat::send_message(
            &hub,
            crate::chat::NewMessage::new(side.id, "Side answer"),
            &worker,
        )
        .unwrap()
    });
    audited(&hub, "chat::side_question_promote", || {
        crate::chat::side_question_promote(&hub, side.id, side_answer.id, &human).unwrap()
    });
    let memory = audited(&hub, "memory::create_memory", || {
        crate::memory::create_memory(
            &hub,
            crate::memory::NewMemory {
                workspace_id: None,
                project_id: Some(project.id),
                task_id: None,
                scope: crate::memory::MemoryScope::Project,
                kind: crate::memory::MemoryKind::Lesson,
                title: "Audit lesson".into(),
                body: "Remember the audit lesson.".into(),
                tags: vec!["audit".into()],
                created_by: None,
            },
            &human,
        )
        .unwrap()
    });
    audited(&hub, "memory::query_memory", || {
        crate::memory::query_memory(
            &hub,
            &crate::memory::MemoryQuery {
                text: Some("audit".into()),
                workspace_id: Some(ws.id),
                project_id: Some(project.id),
                scope: None,
                kind: None,
                limit: None,
            },
        )
        .unwrap()
    });
    audited(&hub, "memory::upvote_memory", || {
        crate::memory::upvote_memory(&hub, memory.id, &human).unwrap()
    });
    audited(&hub, "memory::promote_memory", || {
        crate::memory::promote_memory(&hub, memory.id, &human).unwrap()
    });
    audited(&hub, "memory::delete_memory", || {
        crate::memory::delete_memory(&hub, memory.id, &human).unwrap()
    });
    // Phase 4: System Canvas (Track C).
    let canvas_leader = Actor::agent("00000000-0000-7000-8000-0000000000cc", Tier::Leader);
    let live_a = audited(&hub, "graph::upsert_node_json (live A)", || {
        crate::graph::service::upsert_node_json(
            &hub,
            project.id,
            crate::graph::GraphKind::Live,
            &json!({ "label": "Audit live A", "zoom_level": 1, "lane": "service" }),
            &canvas_leader,
        )
        .unwrap()["node"]["id"]
            .as_str()
            .unwrap()
            .to_string()
    });
    let live_b = audited(&hub, "graph::upsert_node_json (live B)", || {
        crate::graph::service::upsert_node_json(
            &hub,
            project.id,
            crate::graph::GraphKind::Live,
            &json!({ "label": "Audit live B", "zoom_level": 1, "lane": "data" }),
            &canvas_leader,
        )
        .unwrap()["node"]["id"]
            .as_str()
            .unwrap()
            .to_string()
    });
    let live_edge = audited(&hub, "graph::upsert_edge_json (live)", || {
        crate::graph::service::upsert_edge_json(
            &hub,
            project.id,
            crate::graph::GraphKind::Live,
            &json!({ "source_id": live_a, "target_id": live_b, "edge_type": "calls" }),
            &canvas_leader,
        )
        .unwrap()["edge"]["id"]
            .as_str()
            .unwrap()
            .to_string()
    });
    let live_edge_id: crate::ids::GraphEdgeId = live_edge.parse().unwrap();
    let live_a_id: crate::ids::GraphNodeId = live_a.parse().unwrap();
    let live_b_id: crate::ids::GraphNodeId = live_b.parse().unwrap();
    audited(&hub, "graph::set_edge_waypoints", || {
        crate::graph::service::set_edge_waypoints(
            &hub,
            project.id,
            crate::graph::GraphKind::Live,
            live_edge_id,
            Some(&json!([{ "x": 10.0, "y": 20.0 }])),
            &canvas_leader,
        )
        .unwrap()
    });
    audited(&hub, "graph::move_nodes_batch", || {
        crate::graph::service::move_nodes_batch(
            &hub,
            project.id,
            crate::graph::GraphKind::Live,
            &[json!({ "id": live_a, "x": 50.0, "y": 60.0 })],
            true,
            &canvas_leader,
        )
        .unwrap()
    });
    audited(&hub, "graph::unpin_node", || {
        crate::graph::service::unpin_node(
            &hub,
            project.id,
            crate::graph::GraphKind::Live,
            live_a_id,
            &canvas_leader,
        )
        .unwrap()
    });
    audited(&hub, "graph::auto_layout", || {
        crate::graph::service::auto_layout(
            &hub,
            project.id,
            crate::graph::GraphKind::Live,
            true,
            &canvas_leader,
        )
        .unwrap()
    });
    audited(&hub, "graph::sync_live_map", || {
        crate::graph::service::sync_live_map(
            &hub,
            project.id,
            &json!({ "nodes": [], "edges": [] }),
            &canvas_leader,
        )
        .unwrap()
    });
    audited(&hub, "graph::delete_edge_service", || {
        crate::graph::service::delete_edge_service(
            &hub,
            project.id,
            crate::graph::GraphKind::Live,
            live_edge_id,
            &canvas_leader,
        )
        .unwrap()
    });
    audited(&hub, "graph::delete_node_service", || {
        crate::graph::service::delete_node_service(
            &hub,
            project.id,
            crate::graph::GraphKind::Live,
            live_b_id,
            &canvas_leader,
        )
        .unwrap()
    });
    audited(&hub, "graph::upload_custom_icon", || {
        crate::graph::service::upload_icon_json(
            &hub,
            "audit-icon",
            r#"<svg viewBox="0 0 24 24"><path d="M0 0h24v24z"/></svg>"#,
            &human,
        )
        .unwrap()
    });
    audited(&hub, "graph::snapshot_for_current_plan", || {
        crate::graph::drift::snapshot_for_current_plan(&hub, project.id, "owner").unwrap()
    });
    let order = audited(&hub, "graph::propose_change_order", || {
        crate::graph::drift::propose_change_order(
            &hub,
            project.id,
            "audit order",
            json!({}),
            &canvas_leader,
        )
        .unwrap()
    });
    let order_id = order["id"].as_str().unwrap().to_string();
    audited(&hub, "graph::apply_change_order", || {
        crate::graph::drift::apply_change_order(&hub, &order_id, true, Some("audit"), &human)
            .unwrap()
    });

    // Token revocation.
    audited(&hub, "agents::revoke_token", || {
        agents::revoke_token(&hub, specialist.agent.id).unwrap()
    });

    // The chain still verifies after every mutation above.
    let report = hub
        .db()
        .read(|conn| audit::verify_chain(conn, AuditRange::default()))
        .unwrap();
    assert!(
        report.ok,
        "audit chain broken at {:?}",
        report.first_bad_seq
    );
}
