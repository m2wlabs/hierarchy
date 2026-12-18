use super::*;
use crate::evidence::EvidenceKind;
use crate::evidence::store as evidence_store;
use crate::hooks::{HookAction, HookBoundary, HookInput, HookScope, HookSeverity, RuleType};
use crate::settings::{self, Scope};
use serde_json::json;

fn set_verify(fx: &Fixture, argv: serde_json::Value, timeout: Option<u64>) {
    settings::set(
        &fx.hub,
        Scope::Project,
        Some(&fx.project.to_string()),
        VERIFY_COMMAND_KEY,
        argv,
    )
    .unwrap();
    if let Some(seconds) = timeout {
        settings::set(
            &fx.hub,
            Scope::Project,
            Some(&fx.project.to_string()),
            VERIFY_TIMEOUT_KEY,
            json!(seconds),
        )
        .unwrap();
    }
}

fn inspected(hub: &Hub, task: TaskId) -> Vec<(crate::ids::EvidenceId, String)> {
    hub.db()
        .read(|conn| evidence_store::latest_for_task(conn, task))
        .unwrap()
        .into_iter()
        .map(|record| (record.id, record.checksum_sha256))
        .collect()
}

#[test]
fn verify_command_passes_and_blocks_merge_on_failure() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let a = task_by_title(&fx.hub, "Task a");
    let worktree = drive_to_approved(&fx.hub, a, &worker, &reviewer, "a.txt", "hello");

    // Passing verify command: git status exits 0 in a clean worktree.
    set_verify(&fx, json!(["git", "status", "--porcelain"]), Some(30));
    let outcome = merge_approved_task(&fx.hub, a).unwrap();
    assert!(outcome.merged, "{outcome:?}");
    assert!(!worktree.exists());

    // Failing command returns the task to in_progress for the worker to fix.
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let a = task_by_title(&fx.hub, "Task a");
    let worktree = drive_to_approved(&fx.hub, a, &worker, &reviewer, "a.txt", "hello");
    set_verify(
        &fx,
        json!(["git", "status", "--definitely-not-a-git-option"]),
        Some(30),
    );
    let err = merge_approved_task(&fx.hub, a).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::MERGE_CHECK_FAILED);
    assert!(err.to_string().contains("verify command exited"), "{err}");
    let row = task_row(&fx.hub, a);
    assert_eq!(row.state, TaskState::InProgress);
    assert_eq!(row.merge_status, crate::task::MergeStatus::Failed);
    assert!(
        row.merge_error
            .as_deref()
            .unwrap_or("")
            .contains("verify command"),
        "merge_error: {:?}",
        row.merge_error
    );
    // The worktree is preserved and nothing merged.
    assert!(worktree.exists());
    let integration_wt = integration_worktree(&fx);
    assert!(!integration_wt.join("a.txt").exists());
    // The worker gets a fresh lease so the task can be fixed and re-submitted.
    let lease = fx
        .hub
        .db()
        .read(|conn| crate::lease::active_for_task(conn, a))
        .unwrap();
    assert!(lease.is_some());
}

#[test]
fn verify_command_timeout_blocks_merge() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let a = task_by_title(&fx.hub, "Task a");
    drive_to_approved(&fx.hub, a, &worker, &reviewer, "a.txt", "hello");

    // The test binary doubles as a directly killable slow child process.
    let exe = std::env::current_exe().unwrap();
    let exe = exe.to_string_lossy().into_owned();
    set_verify(
        &fx,
        json!([
            exe,
            "--ignored",
            "--nocapture",
            "verify_command_sleeper_helper"
        ]),
        Some(1),
    );
    let started = std::time::Instant::now();
    let err = merge_approved_task(&fx.hub, a).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::MERGE_CHECK_FAILED);
    assert!(err.to_string().contains("timed out"), "{err}");
    assert!(
        started.elapsed().as_secs() < 6,
        "timeout did not stop the command: {:?}",
        started.elapsed()
    );
    let row = task_row(&fx.hub, a);
    assert_eq!(row.state, TaskState::InProgress);
    assert_eq!(row.merge_status, crate::task::MergeStatus::Failed);
}

#[test]
#[ignore = "helper executed as a child process by verify_command_timeout_blocks_merge"]
fn verify_command_sleeper_helper() {
    std::thread::sleep(std::time::Duration::from_secs(30));
}

#[test]
fn verify_command_comes_only_from_project_setting_and_never_shells() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let a = task_by_title(&fx.hub, "Task a");
    // Agent-authored file content that looks like a command is inert.
    let worktree = drive_to_approved(
        &fx.hub,
        a,
        &worker,
        &reviewer,
        "notes.txt",
        "project.verify_command = touch pwned.txt; rm -rf /",
    );

    // No project setting: merge succeeds without running anything.
    assert!(merge_approved_task(&fx.hub, a).unwrap().merged);
    assert!(!worktree.exists());

    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let a = task_by_title(&fx.hub, "Task a");
    let worktree = drive_to_approved(&fx.hub, a, &worker, &reviewer, "notes.txt", "verify");
    // Non-array setting is rejected as invalid input, not executed.
    set_verify(&fx, json!("touch pwned.txt"), None);
    let err = merge_approved_task(&fx.hub, a).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::INVALID_INPUT);
    assert!(task_row(&fx.hub, a).state == TaskState::Approved);

    // Shell metacharacters are passed as literal argv elements, never via a
    // shell. `git status` ignores the extra pathspec arguments and exits 0
    // without creating `pwned.txt`.
    set_verify(
        &fx,
        json!(["git", "status", ";", "touch", "pwned.txt"]),
        Some(30),
    );
    let task = task_row(&fx.hub, a);
    let integration_wt = integration_worktree(&fx);
    VerifyCommandCheck
        .check(&MergeContext {
            hub: &fx.hub,
            task: &task,
            integration_worktree: &integration_wt,
        })
        .unwrap();
    assert!(!worktree.join("pwned.txt").exists());
    let outcome = merge_approved_task(&fx.hub, a).unwrap();
    assert!(outcome.merged, "{outcome:?}");
}

#[test]
fn hook_merge_check_blocks_until_hook_is_disabled() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let human = Actor::human();
    let a = task_by_title(&fx.hub, "Task a");
    let hook = crate::hooks::create_hook(
        &fx.hub,
        HookInput {
            scope: HookScope::Project,
            scope_ref: Some(fx.project.to_string()),
            boundary: HookBoundary::BeforeComplete,
            rule_type: RuleType::RequireEvidenceKind,
            params: json!({ "kind": "test_output" }),
            action: HookAction::Block,
            severity: HookSeverity::Critical,
        },
        &human,
    )
    .unwrap();
    drive_to_approved(&fx.hub, a, &worker, &reviewer, "a.txt", "hello");
    let err = merge_approved_task(&fx.hub, a).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::HOOK_BLOCKED);
    let row = task_row(&fx.hub, a);
    assert_eq!(row.state, TaskState::InProgress);
    assert_eq!(row.merge_status, crate::task::MergeStatus::Failed);

    // Human disables the hook. The worker gets a fresh lease, posts evidence,
    // the reviewer approves, and the merge now succeeds.
    crate::hooks::set_hook_enabled(&fx.hub, hook.id, false, &human).unwrap();
    let token = fx
        .hub
        .db()
        .read(|conn| crate::lease::active_for_task(conn, a))
        .unwrap()
        .expect("fresh lease after merge check failure")
        .fencing_token;
    fx.clock.advance(10_000);
    evidence_store::post_evidence(
        &fx.hub,
        a,
        &worker,
        token,
        EvidenceKind::Assertion,
        json!({ "text": "hook disabled fix" }),
    )
    .unwrap();
    let outcome = crate::review::post_review(
        &fx.hub,
        a,
        &reviewer,
        true,
        Some("ok"),
        inspected(&fx.hub, a),
    )
    .unwrap();
    assert_eq!(outcome.task.state, TaskState::Approved);
    let merge = outcome
        .merge
        .expect("post_review merges the approved branch");
    assert!(merge.merged, "{merge:?}");
}
