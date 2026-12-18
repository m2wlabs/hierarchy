use std::path::Path;
use std::sync::Arc;

use rusqlite::params;

use super::*;
use crate::actor::Actor;
use crate::clock::{Clock, FakeClock};
use crate::db::Db;
use crate::evidence::EvidenceKind;
use crate::ids::{AgentId, PlanVersionId, ProjectId, TaskId};
use crate::plan::model::{
    Criterion, EvidenceRequirement, PhaseDraft, PlanDraft, StageDraft, TaskDraft, TypedCriterion,
};
use crate::plan::{self};
use crate::project::{self, NewProject};
use crate::security::{MemoryStore, Secret};
use crate::state::{EventInput, TaskEvent, TaskState};
use crate::tier::Tier;
use crate::workspace::{self, CreateWorkspace};

fn run_git(dir: &Path, args: &[&str]) {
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

fn git_stdout(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn init_repo(dir: &Path) {
    run_git(dir, &["init", "-q", "-b", "main"]);
    run_git(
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

fn test_hub(data_dir: &Path) -> (Hub, Arc<FakeClock>) {
    let db = Db::open_in_memory(&Secret::new([9u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let clock = Arc::new(FakeClock::new(1_000));
    let hub = Hub::new(
        db,
        clock.clone(),
        Box::new(MemoryStore::new()),
        data_dir.to_path_buf(),
    );
    (hub, clock)
}

struct Fixture {
    hub: Hub,
    clock: Arc<FakeClock>,
    _data: tempfile::TempDir,
    repo: tempfile::TempDir,
    project: ProjectId,
    _plan: PlanVersionId,
}

fn setup(plan: PlanDraft) -> Fixture {
    let data = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    init_repo(repo.path());
    let (hub, clock) = test_hub(data.path());

    let workspace = workspace::create(
        &hub,
        CreateWorkspace {
            name: "ws".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let project = project::create(
        &hub,
        NewProject {
            workspace_id: workspace.id,
            name: "Proj".into(),
            repo_path: repo.path().to_string_lossy().into_owned(),
            base_branch: None,
        },
    )
    .unwrap();
    let imported = plan::import(&hub, project.id, plan).unwrap();
    plan::lock(&hub, imported.plan_version_id, "owner").unwrap();

    Fixture {
        hub,
        clock,
        _data: data,
        repo,
        project: project.id,
        _plan: imported.plan_version_id,
    }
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

fn two_task_plan() -> PlanDraft {
    PlanDraft {
        schema_version: 1,
        spec_hash: None,
        blueprint_hash: None,
        hooks: vec![],
        stages: vec![StageDraft {
            name: "Stage".into(),
            description: None,
            entry_criteria: vec![Criterion::Typed(TypedCriterion::AllPhasesComplete)],
            exit_criteria: vec![Criterion::Typed(TypedCriterion::AllPhasesComplete)],
            phases: vec![PhaseDraft {
                name: "Phase".into(),
                description: None,
                tasks: vec![task_draft("a"), task_draft("b")],
            }],
        }],
    }
}

fn fixture_plan() -> PlanDraft {
    serde_json::from_str(include_str!("../../../fixtures/plan-v1.json")).unwrap()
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

fn register_agent(hub: &Hub, tier: Tier) -> Actor {
    let id = AgentId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO agents (id, name, provider, model, tier, declared_capabilities_json, created_at)
                 VALUES (?1, ?2, 'test', 'test', ?3, '[]', 0)",
                params![id.to_string(), id.to_string(), tier.as_str()],
            )?;
            Ok(())
        })
        .unwrap();
    Actor::agent(id.to_string(), tier)
}

fn apply(
    hub: &Hub,
    task: TaskId,
    event: TaskEvent,
    actor: &Actor,
    input: EventInput,
) -> crate::HubResult<crate::state::TaskTransitionResult> {
    hub.apply_event(task, event, actor, input)
}

fn with_token(token: i64) -> EventInput {
    EventInput {
        fencing_token: Some(token),
        ..Default::default()
    }
}

fn commit_file(worktree: &Path, name: &str, content: &str) {
    std::fs::write(worktree.join(name), content).unwrap();
    run_git(worktree, &["add", "."]);
    run_git(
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

/// Claim -> start (creates the worktree) -> commit -> evidence -> validation
/// -> approve. Returns the approved task's worktree path.
fn drive_to_approved(
    hub: &Hub,
    task: TaskId,
    worker: &Actor,
    reviewer: &Actor,
    file: &str,
    content: &str,
) -> std::path::PathBuf {
    let token = apply(hub, task, TaskEvent::Claim, worker, EventInput::default())
        .unwrap()
        .lease
        .unwrap()
        .fencing_token;
    apply(hub, task, TaskEvent::Start, worker, with_token(token)).unwrap();

    let worktree = hub
        .db()
        .read(|conn| crate::task::repo::get(conn, task))
        .unwrap()
        .unwrap()
        .worktree_path
        .unwrap();
    let worktree = std::path::PathBuf::from(worktree);
    commit_file(&worktree, file, content);

    apply(
        hub,
        task,
        TaskEvent::PostEvidence,
        worker,
        with_token(token),
    )
    .unwrap();
    apply(
        hub,
        task,
        TaskEvent::ValidationPassed,
        &Actor::system(),
        EventInput::default(),
    )
    .unwrap();
    apply(
        hub,
        task,
        TaskEvent::Approve,
        reviewer,
        EventInput::default(),
    )
    .unwrap();
    worktree
}

#[test]
fn merges_approved_task_and_cleans_up() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let task = task_by_title(&fx.hub, "Task a");
    let mut events = fx.hub.events().subscribe();

    let worktree = drive_to_approved(&fx.hub, task, &worker, &reviewer, "a.txt", "hello");

    let outcome = merge_approved_task(&fx.hub, task).unwrap();
    assert!(outcome.merged, "{outcome:?}");
    assert!(outcome.merge_commit.is_some());
    assert!(outcome.changed_files.iter().any(|f| f.contains("a.txt")));

    let row = fx
        .hub
        .db()
        .read(|conn| crate::task::repo::get(conn, task))
        .unwrap()
        .unwrap();
    assert_eq!(row.state, TaskState::Approved);
    assert_eq!(row.merge_status, crate::task::MergeStatus::Merged);
    assert!(row.merge_commit.is_some());

    // The integration worktree has the file; the user checkout does not.
    let project = project::get(&fx.hub, fx.project).unwrap();
    let integration = project.integration_branch.unwrap();
    let integration_wt = fx
        .hub
        .data_dir()
        .join("worktrees")
        .join(fx.project.to_string())
        .join("_integration");
    assert!(integration_wt.join("a.txt").exists());
    assert!(!fx.repo.path().join("a.txt").exists());
    assert_eq!(
        git_stdout(fx.repo.path(), &["branch", "--show-current"]),
        "main"
    );
    let _ = integration;

    // Worktree removed after merge (auto cleanup default true).
    assert!(!worktree.exists());

    // A task.merged event carried the changed files.
    let mut merged_event = None;
    while let Ok(event) = events.try_recv() {
        if event.kind == "task.merged" {
            merged_event = Some(event);
        }
    }
    let merged_event = merged_event.expect("task.merged event");
    assert_eq!(
        merged_event.data["changedFiles"].as_array().unwrap().len(),
        1
    );
}

#[test]
fn conflicting_merge_returns_task_to_in_progress() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let a = task_by_title(&fx.hub, "Task a");
    let b = task_by_title(&fx.hub, "Task b");

    drive_to_approved(&fx.hub, a, &worker, &reviewer, "shared.txt", "from a");
    let b_worktree = drive_to_approved(&fx.hub, b, &worker, &reviewer, "shared.txt", "from b");

    assert!(merge_approved_task(&fx.hub, a).unwrap().merged);

    let outcome = merge_approved_task(&fx.hub, b).unwrap();
    assert!(!outcome.merged);
    assert!(
        outcome
            .conflict_files
            .iter()
            .any(|f| f.contains("shared.txt"))
    );

    let row = fx
        .hub
        .db()
        .read(|conn| crate::task::repo::get(conn, b))
        .unwrap()
        .unwrap();
    assert_eq!(row.state, TaskState::InProgress);
    assert_eq!(row.merge_status, crate::task::MergeStatus::Conflict);
    assert_eq!(row.block_reason.as_deref(), Some("merge_conflict"));
    // The task worktree is kept for the rebase.
    assert!(b_worktree.exists());

    // The integration worktree was aborted back to a clean state.
    let integration_wt = fx
        .hub
        .data_dir()
        .join("worktrees")
        .join(fx.project.to_string())
        .join("_integration");
    assert_eq!(git_stdout(&integration_wt, &["status", "--porcelain"]), "");
}

#[test]
fn non_conflicting_parallel_merges_succeed() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let a = task_by_title(&fx.hub, "Task a");
    let b = task_by_title(&fx.hub, "Task b");

    drive_to_approved(&fx.hub, a, &worker, &reviewer, "a.txt", "a");
    drive_to_approved(&fx.hub, b, &worker, &reviewer, "b.txt", "b");

    assert!(merge_approved_task(&fx.hub, a).unwrap().merged);
    assert!(merge_approved_task(&fx.hub, b).unwrap().merged);
}

#[test]
fn dependents_unlock_only_after_the_merge() {
    let fx = setup(fixture_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let repo_init = task_by_title(&fx.hub, "Initialise repository");
    let ci = task_by_title(&fx.hub, "Add CI pipeline");

    drive_to_approved(&fx.hub, repo_init, &worker, &reviewer, "README.md", "hi");

    // Approved but not merged: the dependent still cannot be claimed.
    let err = apply(
        &fx.hub,
        ci,
        TaskEvent::Claim,
        &worker,
        EventInput::default(),
    )
    .unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_DEPS_NOT_READY);

    merge_approved_task(&fx.hub, repo_init).unwrap();

    apply(
        &fx.hub,
        ci,
        TaskEvent::Claim,
        &worker,
        EventInput::default(),
    )
    .unwrap();
}

#[test]
fn diff_and_status_helpers() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let task = task_by_title(&fx.hub, "Task a");
    let worktree = drive_to_approved(&fx.hub, task, &worker, &reviewer, "a.txt", "hello");

    let diff = task_diff(&fx.hub, task).unwrap();
    assert!(diff.stat.contains("a.txt"));
    assert!(diff.diff.contains("+hello"));
    assert!(!diff.truncated);

    let status = worktree_status(&fx.hub, task).unwrap();
    assert!(status.clean);
    assert!(status.head.is_some());
    assert!(worktree.exists());
}

#[test]
fn merge_requires_the_task_to_be_approved() {
    let fx = setup(two_task_plan());
    let task = task_by_title(&fx.hub, "Task a");
    let err = merge_approved_task(&fx.hub, task).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::MERGE_FAILED);
}

fn task_row(hub: &Hub, task: TaskId) -> crate::task::Task {
    hub.db()
        .read(|conn| crate::task::repo::get(conn, task))
        .unwrap()
        .unwrap()
}

fn integration_worktree(fx: &Fixture) -> std::path::PathBuf {
    let integration = crate::git::worktree::project_init_integration(&fx.hub, fx.project).unwrap();
    std::path::PathBuf::from(integration.worktree_path)
}

#[test]
fn merge_failure_is_persisted_and_retryable() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let task = task_by_title(&fx.hub, "Task a");
    drive_to_approved(&fx.hub, task, &worker, &reviewer, "a.txt", "hello");
    let mut events = fx.hub.events().subscribe();

    // Dirty the integration worktree so the clean-worktree pre-check fails.
    let integration_wt = integration_worktree(&fx);
    std::fs::write(integration_wt.join("dirty.txt"), "uncommitted").unwrap();

    let err = merge_approved_task(&fx.hub, task).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::MERGE_FAILED);
    let row = task_row(&fx.hub, task);
    assert_eq!(row.state, TaskState::Approved);
    assert_eq!(row.merge_status, crate::task::MergeStatus::Failed);
    assert!(
        row.merge_error
            .as_deref()
            .unwrap_or("")
            .contains("uncommitted"),
        "merge_error: {:?}",
        row.merge_error
    );
    let audit_count: i64 = fx
        .hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM audit_log WHERE action = 'task.merge_failed'",
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(audit_count, 1);
    let mut failed_event = false;
    while let Ok(event) = events.try_recv() {
        if event.kind == "task.merge_failed" {
            failed_event = true;
        }
    }
    assert!(failed_event, "task.merge_failed event must be published");

    // Agents cannot retry; the human owner can.
    let err = merge_retry(&fx.hub, task, &worker).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_FORBIDDEN);

    std::fs::remove_file(integration_wt.join("dirty.txt")).unwrap();
    let outcome = merge_retry(&fx.hub, task, &Actor::human()).unwrap();
    assert!(outcome.merged);
    let row = task_row(&fx.hub, task);
    assert_eq!(row.merge_status, crate::task::MergeStatus::Merged);
    assert_eq!(row.merge_error, None);
    assert!(row.merge_commit.is_some());
}

#[test]
fn startup_recovery_retries_failed_merge_and_unlocks_dependents() {
    let fx = setup(fixture_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let repo_init = task_by_title(&fx.hub, "Initialise repository");
    let ci = task_by_title(&fx.hub, "Add CI pipeline");
    drive_to_approved(&fx.hub, repo_init, &worker, &reviewer, "README.md", "hi");

    let integration_wt = integration_worktree(&fx);
    std::fs::write(integration_wt.join("dirty.txt"), "uncommitted").unwrap();
    assert!(merge_approved_task(&fx.hub, repo_init).is_err());
    assert_eq!(
        task_row(&fx.hub, repo_init).merge_status,
        crate::task::MergeStatus::Failed
    );

    // The blocker is gone when the app starts again.
    std::fs::remove_file(integration_wt.join("dirty.txt")).unwrap();
    let report = crate::lease::recover(&fx.hub).unwrap();
    assert_eq!(report.merge_retries, vec![repo_init.to_string()]);
    let row = task_row(&fx.hub, repo_init);
    assert_eq!(row.merge_status, crate::task::MergeStatus::Merged);
    assert_eq!(row.merge_error, None);

    // The dependent task unlocks.
    apply(
        &fx.hub,
        ci,
        TaskEvent::Claim,
        &worker,
        EventInput::default(),
    )
    .unwrap();
}

#[test]
fn crash_between_merge_and_transition_is_idempotent() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let a = task_by_title(&fx.hub, "Task a");
    let b = task_by_title(&fx.hub, "Task b");
    drive_to_approved(&fx.hub, a, &worker, &reviewer, "a.txt", "a");
    drive_to_approved(&fx.hub, b, &worker, &reviewer, "b.txt", "b");

    // Crash simulation: the git merge happens, the transition does not.
    let crashed = merge_task(&fx.hub, a).unwrap();
    assert!(crashed.merged);
    let merge_a = crashed.merge_commit.clone().unwrap();
    let row = task_row(&fx.hub, a);
    assert_eq!(row.state, TaskState::Approved);
    assert_eq!(row.merge_status, crate::task::MergeStatus::Pending);

    // Another task merges normally in the meantime.
    let outcome_b = merge_approved_task(&fx.hub, b).unwrap();
    assert!(outcome_b.merged);
    let head_b = outcome_b.merge_commit.clone().unwrap();
    assert_ne!(head_b, merge_a);

    // Recovery completes task a exactly once with its original merge commit.
    let recovered = merge_approved_task(&fx.hub, a).unwrap();
    assert!(recovered.merged);
    assert_eq!(recovered.merge_commit.as_deref(), Some(merge_a.as_str()));
    assert!(
        recovered.changed_files.iter().any(|f| f.contains("a.txt")),
        "changed: {:?}",
        recovered.changed_files
    );
    assert!(!recovered.changed_files.iter().any(|f| f.contains("b.txt")));
    let row = task_row(&fx.hub, a);
    assert_eq!(row.merge_status, crate::task::MergeStatus::Merged);
    assert_eq!(row.merge_commit.as_deref(), Some(merge_a.as_str()));

    // No duplicate merge commit was created.
    let integration_wt = integration_worktree(&fx);
    assert_eq!(git_stdout(&integration_wt, &["rev-parse", "HEAD"]), head_b);
    let err = merge_retry(&fx.hub, a, &Actor::human()).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::MERGE_FAILED);
}

fn write_failing_hooks(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    for name in [
        "pre-commit",
        "commit-msg",
        "pre-merge-commit",
        "post-commit",
    ] {
        std::fs::write(
            dir.join(name),
            "#!/bin/sh\necho blocked by hook >&2\nexit 1\n",
        )
        .unwrap();
    }
}

#[test]
fn hub_commits_and_merges_ignore_user_signing_and_hooks() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let a = task_by_title(&fx.hub, "Task a");
    let b = task_by_title(&fx.hub, "Task b");
    drive_to_approved(&fx.hub, a, &worker, &reviewer, "a.txt", "a");

    // The user's repo config: signing on, signature verification on, and
    // hooks that reject every commit and merge.
    let hooks = tempfile::tempdir().unwrap();
    write_failing_hooks(hooks.path());
    run_git(fx.repo.path(), &["config", "commit.gpgsign", "true"]);
    run_git(
        fx.repo.path(),
        &["config", "merge.verifySignatures", "true"],
    );
    run_git(
        fx.repo.path(),
        &["config", "core.hooksPath", hooks.path().to_str().unwrap()],
    );

    // The merge still succeeds.
    let outcome = merge_approved_task(&fx.hub, a).unwrap();
    assert!(outcome.merged, "{outcome:?}");

    // A WIP commit on lease expiry also succeeds.
    let token = apply(&fx.hub, b, TaskEvent::Claim, &worker, EventInput::default())
        .unwrap()
        .lease
        .unwrap()
        .fencing_token;
    apply(&fx.hub, b, TaskEvent::Start, &worker, with_token(token)).unwrap();
    let worktree = std::path::PathBuf::from(task_row(&fx.hub, b).worktree_path.unwrap());
    std::fs::write(worktree.join("wip.txt"), "partial work").unwrap();
    fx.clock.advance(31 * 60_000);
    let expired = crate::lease::sweep(&fx.hub, fx.clock.now_ms()).unwrap();
    assert_eq!(expired, vec![b]);
    let diagnostic: String = fx
        .hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT diagnostic_json FROM task_attempts WHERE task_id = ?1 ORDER BY attempt_no DESC LIMIT 1",
                [b.to_string()],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert!(
        !diagnostic.contains("wipCommitError"),
        "diagnostic: {diagnostic}"
    );
    assert_eq!(
        git_stdout(&worktree, &["log", "-1", "--format=%s"]),
        "WIP: lease expired (attempt 1)"
    );
    assert_eq!(git_stdout(&worktree, &["status", "--porcelain"]), "");
}

#[test]
fn wip_commit_failure_is_recorded_in_diagnostics() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let b = task_by_title(&fx.hub, "Task b");
    let token = apply(&fx.hub, b, TaskEvent::Claim, &worker, EventInput::default())
        .unwrap()
        .lease
        .unwrap()
        .fencing_token;
    apply(&fx.hub, b, TaskEvent::Start, &worker, with_token(token)).unwrap();
    let worktree = std::path::PathBuf::from(task_row(&fx.hub, b).worktree_path.unwrap());
    std::fs::write(worktree.join("wip.txt"), "partial work").unwrap();
    let head_before = git_stdout(&worktree, &["rev-parse", "HEAD"]);

    // Block the index so `git add` / `git commit` fail.
    let git_dir =
        std::path::PathBuf::from(git_stdout(&worktree, &["rev-parse", "--absolute-git-dir"]));
    std::fs::write(git_dir.join("index.lock"), "").unwrap();

    fx.clock.advance(31 * 60_000);
    let expired = crate::lease::sweep(&fx.hub, fx.clock.now_ms()).unwrap();
    assert_eq!(expired, vec![b]);
    let (head_commit, diagnostic): (Option<String>, String) = fx
        .hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT head_commit, diagnostic_json FROM task_attempts
                 WHERE task_id = ?1 ORDER BY attempt_no DESC LIMIT 1",
                [b.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .unwrap();
    assert!(
        diagnostic.contains("wipCommitError"),
        "diagnostic: {diagnostic}"
    );
    assert_eq!(head_commit.as_deref(), Some(head_before.as_str()));
    assert_eq!(git_stdout(&worktree, &["rev-parse", "HEAD"]), head_before);
    // The uncommitted work is still in the worktree.
    assert!(worktree.join("wip.txt").exists());
}

#[test]
fn second_start_and_repeated_worktree_create_are_idempotent() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let a = task_by_title(&fx.hub, "Task a");
    let token = apply(&fx.hub, a, TaskEvent::Claim, &worker, EventInput::default())
        .unwrap()
        .lease
        .unwrap()
        .fencing_token;
    apply(&fx.hub, a, TaskEvent::Start, &worker, with_token(token)).unwrap();
    let created_rows = |hub: &Hub| -> i64 {
        hub.db()
            .read(|conn| {
                Ok(conn.query_row(
                    "SELECT count(*) FROM audit_log WHERE action = 'task.worktree_created'",
                    [],
                    |row| row.get(0),
                )?)
            })
            .unwrap()
    };
    assert_eq!(created_rows(&fx.hub), 1);
    let path = task_row(&fx.hub, a).worktree_path.unwrap();

    // A second start is rejected by the state table before any git work.
    let err = apply(&fx.hub, a, TaskEvent::Start, &worker, with_token(token)).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::TASK_ILLEGAL_TRANSITION);
    assert_eq!(created_rows(&fx.hub), 1);

    // worktree_create is strictly idempotent for a live worktree.
    let first = crate::git::worktree::worktree_create(&fx.hub, a).unwrap();
    let second = crate::git::worktree::worktree_create(&fx.hub, a).unwrap();
    assert_eq!(first.branch, second.branch);
    assert_eq!(first.path, second.path);
    assert_eq!(first.base_commit, second.base_commit);
    assert_eq!(second.path, path);
    assert_eq!(created_rows(&fx.hub), 1);
}

#[test]
fn paused_project_defers_merge_until_resume() {
    let fx = setup(two_task_plan());
    let worker = register_agent(&fx.hub, Tier::Worker);
    let reviewer = register_agent(&fx.hub, Tier::Leader);
    let a = task_by_title(&fx.hub, "Task a");
    drive_to_approved(&fx.hub, a, &worker, &reviewer, "a.txt", "a");

    fx.hub
        .db()
        .write(|tx| {
            tx.execute(
                "UPDATE projects SET status = 'paused', paused_reason = 'budget' WHERE id = ?1",
                [fx.project.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    let err = merge_approved_task(&fx.hub, a).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::PROJECT_PAUSED);
    let row = task_row(&fx.hub, a);
    assert_eq!(row.merge_status, crate::task::MergeStatus::Pending);
    assert_eq!(row.merge_error, None);
    let integration_wt = integration_worktree(&fx);
    assert!(!integration_wt.join("a.txt").exists());

    // Resuming the project retries deferred merges.
    crate::cost::project_resume(&fx.hub, fx.project, &Actor::human()).unwrap();
    let row = task_row(&fx.hub, a);
    assert_eq!(row.merge_status, crate::task::MergeStatus::Merged);
    assert!(integration_wt.join("a.txt").exists());
}

mod extra;
