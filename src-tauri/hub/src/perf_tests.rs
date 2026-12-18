//! Phase 3 performance acceptance: validation + hook evaluation for a
//! 2,000-line diff must stay under 500 ms on the encrypted file DB.

use std::sync::Arc;
use std::time::Instant;

use rusqlite::params;
use serde_json::json;

use crate::clock::FakeClock;
use crate::db::Db;
use crate::evidence::EvidenceKind;
use crate::evidence::diff::parse_unified_diff;
use crate::evidence::store::Evidence;
use crate::evidence::validate::validate_file_diff;
use crate::hooks::{
    EvaluationInput, HookAction, HookBoundary, HookInput, HookScope, HookSeverity, RuleType,
    create_hook, evaluate_hooks,
};
use crate::ids::{ProjectId, TaskId, WorkspaceId};
use crate::security::{MemoryStore, Secret};

fn encrypted_hub(dir: &std::path::Path) -> (crate::Hub, TaskId) {
    let db = Db::open(dir.join("perf.db"), &Secret::new([55u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let hub = crate::Hub::new(
        db,
        Arc::new(FakeClock::new(1_000)),
        Box::new(MemoryStore::new()),
        dir.join("data"),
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
    let draft: crate::plan::model::PlanDraft =
        serde_json::from_str(include_str!("../fixtures/plan-v1.json")).unwrap();
    // plan-v1 has no hooks field in fixture text? It does via serde default.
    let imported = crate::plan::import(&hub, project, draft).unwrap();
    crate::plan::lock(&hub, imported.plan_version_id, "owner").unwrap();
    let task_id = hub
        .db()
        .read(|conn| {
            let raw: String = conn.query_row(
                "SELECT id FROM tasks WHERE title = 'Initialise repository'",
                [],
                |row| row.get(0),
            )?;
            Ok(raw.parse::<TaskId>().unwrap())
        })
        .unwrap();
    (hub, task_id)
}

#[test]
fn validation_and_hooks_for_2000_line_diff_under_500ms_on_encrypted_file_db() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, task_id) = encrypted_hub(dir.path());
    let task = hub
        .db()
        .read(|conn| crate::task::repo::get(conn, task_id))
        .unwrap()
        .unwrap();

    let human = crate::actor::Actor::human();
    for (boundary, rule_type, params) in [
        (
            HookBoundary::BeforeComplete,
            RuleType::SecretScan,
            json!({}),
        ),
        (
            HookBoundary::BeforeReview,
            RuleType::ForbiddenPattern,
            json!({ "pattern": "NEVER_MATCH_PHASE3_PERF" }),
        ),
    ] {
        create_hook(
            &hub,
            HookInput {
                scope: HookScope::Global,
                scope_ref: None,
                boundary,
                rule_type,
                params,
                action: HookAction::Block,
                severity: HookSeverity::Critical,
            },
            &human,
        )
        .unwrap();
    }

    let mut diff_text = String::from(
        "diff --git a/src/perf.rs b/src/perf.rs\n--- /dev/null\n+++ b/src/perf.rs\n@@ -0,0 +1,2000 @@\n",
    );
    for index in 0..2_000 {
        diff_text.push_str(&format!(
            "+fn line_{index}() -> usize {{ {index} * 2 + 1 }}\n"
        ));
    }
    let diff = parse_unified_diff(&diff_text);
    assert_eq!(diff.total_added, 2_000);
    assert_eq!(diff.files.len(), 1);

    let payload = json!({
        "files": ["src/perf.rs"],
        "stats": { "additions": 2000, "deletions": 0, "files": 1 }
    });
    let record = Evidence {
        id: crate::ids::EvidenceId::new(),
        task_id,
        attempt_id: None,
        agent_id: None,
        kind: EvidenceKind::FileDiff,
        payload_json: payload.to_string(),
        checksum_sha256: "perf".into(),
        created_at: 1_000,
    };
    let evidence = vec![record];

    let started = Instant::now();
    let findings = validate_file_diff(&evidence[0], &payload, Some(&diff));
    assert!(findings.is_empty(), "{findings:?}");
    for boundary in [HookBoundary::BeforeComplete, HookBoundary::BeforeReview] {
        let report = evaluate_hooks(
            &hub,
            &EvaluationInput {
                task: &task,
                attempt_id: None,
                boundary,
                diff: Some(&diff),
                evidence: &evidence,
            },
            false,
        )
        .unwrap();
        assert!(!report.blocked, "{:?}", report.findings);
        assert_eq!(report.runs.len(), 1);
    }
    let elapsed = started.elapsed();
    eprintln!(
        "PERF phase3 validation+hooks 2000-line diff on encrypted file DB: {} ms",
        elapsed.as_millis()
    );
    assert!(
        elapsed.as_millis() < 500,
        "validation + hooks for 2000-line diff took {elapsed:?} (budget 500 ms)"
    );
}
