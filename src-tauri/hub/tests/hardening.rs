//! P2-13 hardening tests: failure injection (kill mid-merge, DB busy, keychain
//! denied), the missing-git test (separate `git_missing.rs` binary because it
//! mutates `PATH`), and the 10k-task performance sanity check.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hierarchy_hub::Hub;
use hierarchy_hub::actor::Actor;
use hierarchy_hub::audit;
use hierarchy_hub::clock::FakeClock;
use hierarchy_hub::db::Db;
use hierarchy_hub::error::{HubError, HubResult};
use hierarchy_hub::evidence::EvidenceKind;
use hierarchy_hub::git::merge::merge_task;
use hierarchy_hub::git::worktree::project_init_integration;
use hierarchy_hub::ids::{AgentId, PlanVersionId, TaskId};
use hierarchy_hub::locks;
use hierarchy_hub::plan;
use hierarchy_hub::plan::model::{
    Criterion, EvidenceRequirement, PhaseDraft, PlanDraft, StageDraft, TaskDraft, TypedCriterion,
};
use hierarchy_hub::project::{self, NewProject};
use hierarchy_hub::security::keychain::load_or_create_master_key;
use hierarchy_hub::security::{Secret, SecretStore};
use hierarchy_hub::settings::{self, Scope};
use hierarchy_hub::state::{EventInput, TaskEvent, TaskState};
use hierarchy_hub::task::{MergeStatus, repo as task_repo};
use hierarchy_hub::tier::Tier;
use hierarchy_hub::workspace::{self, CreateWorkspace};
use rusqlite::params;
use serde_json::json;

#[derive(Default)]
struct TestStore {
    entries: Mutex<HashMap<String, Vec<u8>>>,
}

impl SecretStore for TestStore {
    fn get(&self, name: &str) -> HubResult<Option<Secret<Vec<u8>>>> {
        let entries = self.entries.lock().unwrap();
        Ok(entries.get(name).cloned().map(Secret::new))
    }

    fn set(&self, name: &str, value: Secret<Vec<u8>>) -> HubResult<()> {
        self.entries
            .lock()
            .unwrap()
            .insert(name.to_string(), value.into_inner());
        Ok(())
    }

    fn delete(&self, name: &str) -> HubResult<()> {
        self.entries.lock().unwrap().remove(name);
        Ok(())
    }
}

struct DeniedStore {
    writes: AtomicUsize,
}

impl DeniedStore {
    fn denied() -> HubError {
        HubError::KeychainUnavailable {
            message: "access denied by the OS keychain".into(),
        }
    }
}

impl SecretStore for DeniedStore {
    fn get(&self, _name: &str) -> HubResult<Option<Secret<Vec<u8>>>> {
        Err(Self::denied())
    }

    fn set(&self, _name: &str, _value: Secret<Vec<u8>>) -> HubResult<()> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        Err(Self::denied())
    }

    fn delete(&self, _name: &str) -> HubResult<()> {
        Err(Self::denied())
    }
}

fn git(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git must be available for hardening tests")
}

fn git_ok(dir: &Path, args: &[&str]) -> String {
    let output = git(dir, args);
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn init_repo(repo: &Path) {
    std::fs::create_dir_all(repo).unwrap();
    git_ok(repo, &["init", "-q", "-b", "main"]);
    git_ok(repo, &["config", "user.name", "Hardening Test"]);
    git_ok(repo, &["config", "user.email", "hardening@example.com"]);
    git_ok(repo, &["config", "commit.gpgsign", "false"]);
    std::fs::write(repo.join("README.md"), "base\n").unwrap();
    git_ok(repo, &["add", "-A"]);
    git_ok(repo, &["commit", "-q", "-m", "initial commit"]);
}

/// Install a git merge driver that signals when it starts, sleeps for three
/// seconds, then takes the incoming version. No PATH or global config change.
fn configure_slow_merge_driver(repo: &Path, marker: &Path) {
    let script = repo.parent().unwrap().join("slow-merge-driver.sh");
    let marker_posix = marker.to_string_lossy().replace('\\', "/");
    let script_posix = script.to_string_lossy().replace('\\', "/");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho started > \"{marker_posix}\"\nsleep 3\ncp \"$3\" \"$2\"\nexit 0\n"
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::write(repo.join(".gitattributes"), "slow.txt merge=slowdriver\n").unwrap();
    std::fs::write(repo.join("slow.txt"), "base\n").unwrap();
    git_ok(repo, &["add", "-A"]);
    git_ok(
        repo,
        &["commit", "-q", "-m", "add slow merge driver fixture"],
    );
    git_ok(
        repo,
        &[
            "config",
            "merge.slowdriver.driver",
            &format!("\"{script_posix}\" %O %A %B"),
        ],
    );
}

fn open_file_hub(
    db_path: &Path,
    key: &Secret<[u8; 32]>,
    data_dir: &Path,
    clock: Arc<FakeClock>,
) -> Hub {
    let db = Db::open(db_path, key).unwrap();
    db.migrate(0).unwrap();
    Hub::new(
        db,
        clock,
        Box::new(TestStore::default()),
        data_dir.to_path_buf(),
    )
}

fn task_draft(key: &str, depends_on: &[&str]) -> TaskDraft {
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
        depends_on: depends_on.iter().map(|dep| dep.to_string()).collect(),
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
                tasks: vec![task_draft("a", &[]), task_draft("b", &["a"])],
            }],
        }],
    }
}

fn big_plan(total: usize) -> PlanDraft {
    let mut phases = Vec::new();
    let mut created = 0;
    let mut phase_idx = 0;
    while created < total {
        let count = (total - created).min(100);
        let tasks = (0..count)
            .map(|i| {
                let n = created + i;
                TaskDraft {
                    key: format!("t{n:05}"),
                    title: format!("Task {n}"),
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
            })
            .collect();
        phases.push(PhaseDraft {
            name: format!("Phase {phase_idx}"),
            description: None,
            tasks,
        });
        created += count;
        phase_idx += 1;
    }
    PlanDraft {
        schema_version: 1,
        spec_hash: None,
        blueprint_hash: None,
        hooks: vec![],
        stages: vec![StageDraft {
            name: "Big Stage".into(),
            description: None,
            entry_criteria: vec![Criterion::Typed(TypedCriterion::AllPhasesComplete)],
            exit_criteria: vec![Criterion::Typed(TypedCriterion::AllPhasesComplete)],
            phases,
        }],
    }
}

fn seed_agent(hub: &Hub, tier: Tier) -> Actor {
    let id = AgentId::new();
    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO agents
                    (id, name, provider, model, tier, declared_capabilities_json, created_at)
                 VALUES (?1, ?2, 'test', 'test', ?3, '[]', 0)",
                params![id.to_string(), id.to_string(), tier.as_str()],
            )?;
            Ok(())
        })
        .unwrap();
    Actor::agent(id.to_string(), tier)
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

fn with_token(token: i64) -> EventInput {
    EventInput {
        fencing_token: Some(token),
        ..Default::default()
    }
}

/// Claim -> start -> commit -> evidence -> validation -> approve, without
/// running the merge gate (that is what the caller wants to inject around).
fn drive_to_approved(
    hub: &Hub,
    task: TaskId,
    worker: &Actor,
    reviewer: &Actor,
    files: &[String],
) -> PathBuf {
    let claim = hub
        .apply_event(task, TaskEvent::Claim, worker, EventInput::default())
        .unwrap();
    let token = claim.lease.expect("claim grants a lease").fencing_token;
    hub.apply_event(task, TaskEvent::Start, worker, with_token(token))
        .unwrap();

    let worktree = hub
        .db()
        .read(|conn| task_repo::get(conn, task))
        .unwrap()
        .unwrap()
        .worktree_path
        .expect("start creates a worktree");
    let worktree = PathBuf::from(worktree);
    for name in files {
        std::fs::write(worktree.join(name), format!("content of {name}\n")).unwrap();
    }
    git_ok(&worktree, &["add", "-A"]);
    git_ok(&worktree, &["commit", "-q", "-m", "task work"]);

    hub.apply_event(task, TaskEvent::PostEvidence, worker, with_token(token))
        .unwrap();
    hub.apply_event(
        task,
        TaskEvent::ValidationPassed,
        &Actor::system(),
        EventInput::default(),
    )
    .unwrap();
    hub.apply_event(task, TaskEvent::Approve, reviewer, EventInput::default())
        .unwrap();
    worktree
}

fn verify_audit_chain(hub: &Hub) {
    let report = hub
        .db()
        .read(|conn| audit::verify_chain(conn, audit::AuditRange::default()))
        .unwrap();
    assert!(
        report.ok,
        "audit chain broken at {:?}",
        report.first_bad_seq
    );
}

#[test]
fn kill_mid_merge_is_recovered_exactly_once_after_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let repo = tmp.path().join("repo");
    init_repo(&repo);
    let db_path = tmp.path().join("hub.db");
    let key = Secret::new([41u8; 32]);
    let clock = Arc::new(FakeClock::new(10_000));

    let task_a;
    let task_b;
    let plan_id: PlanVersionId;
    let integration_worktree: PathBuf;
    let crashed_merge_commit: String;

    {
        // Process #1: approve task a, then perform the git merge and die
        // before the `merge_ok` transition can commit.
        let hub = open_file_hub(&db_path, &key, &data_dir, clock.clone());
        let workspace = workspace::create(
            &hub,
            CreateWorkspace {
                name: "Hardening WS".into(),
                description: None,
                root_path: None,
            },
        )
        .unwrap();
        let project = project::create(
            &hub,
            NewProject {
                workspace_id: workspace.id,
                name: "Hardening Project".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                base_branch: Some("main".into()),
            },
        )
        .unwrap();
        let imported = plan::import(&hub, project.id, two_task_plan()).unwrap();
        plan::lock(&hub, imported.plan_version_id, "tester").unwrap();
        plan_id = imported.plan_version_id;
        task_a = task_by_title(&hub, "Task a");
        task_b = task_by_title(&hub, "Task b");
        let worker = seed_agent(&hub, Tier::Worker);
        let reviewer = seed_agent(&hub, Tier::Leader);

        drive_to_approved(&hub, task_a, &worker, &reviewer, &["a.txt".to_string()]);
        let approved = hub
            .db()
            .read(|conn| task_repo::get(conn, task_a))
            .unwrap()
            .unwrap();
        assert_eq!(approved.state, TaskState::Approved);
        assert_eq!(approved.merge_status, MergeStatus::Pending);
        let branch = approved.branch_name.expect("task branch exists");

        let integration = project_init_integration(&hub, project.id).unwrap();
        integration_worktree = PathBuf::from(&integration.worktree_path);
        git_ok(
            &integration_worktree,
            &["merge", "--no-ff", "--no-edit", &branch],
        );
        crashed_merge_commit = git_ok(&integration_worktree, &["rev-parse", "HEAD"]);

        // Hub (and its open SQLCipher handle) is dropped here: the process
        // was "killed" between `git merge` and recording `merge_ok`.
        let still_pending = hub
            .db()
            .read(|conn| task_repo::get(conn, task_a))
            .unwrap()
            .unwrap();
        assert_eq!(still_pending.state, TaskState::Approved);
        assert_eq!(still_pending.merge_status, MergeStatus::Pending);
    }

    // Process #2: startup recovery detects the approved/pending task whose
    // branch is already merged and completes the transition exactly once.
    let hub = open_file_hub(&db_path, &key, &data_dir, clock.clone());
    let report = hierarchy_hub::lease::recover(&hub).unwrap();
    assert!(
        report
            .merge_retries
            .iter()
            .any(|id| id == &task_a.to_string()),
        "recovery must retry task a: {report:?}"
    );
    assert!(report.inconsistent_tasks.is_empty(), "{report:?}");

    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_a))
        .unwrap()
        .unwrap();
    assert_eq!(task.state, TaskState::Approved);
    assert_eq!(task.merge_status, MergeStatus::Merged);
    assert_eq!(
        task.merge_commit.as_deref(),
        Some(crashed_merge_commit.as_str())
    );
    assert_eq!(
        git_ok(&integration_worktree, &["show", "HEAD:a.txt"]),
        "content of a.txt"
    );

    // A second recovery / retry is a no-op: no duplicate merge commit.
    let again = hierarchy_hub::lease::recover(&hub).unwrap();
    assert!(again.merge_retries.is_empty(), "{again:?}");
    assert_eq!(
        git_ok(&integration_worktree, &["rev-parse", "HEAD"]),
        crashed_merge_commit
    );
    assert_eq!(
        git_ok(
            &integration_worktree,
            &["rev-list", "--merges", "--count", "HEAD"]
        ),
        "1",
        "the crash recovery must not create a second merge commit"
    );

    // The dependent task unlocks, and the user checkout is untouched.
    let available = locks::available_tasks(&hub, plan_id, None).unwrap();
    let ids: Vec<TaskId> = available.iter().map(|task| task.id).collect();
    assert!(
        ids.contains(&task_b),
        "dependent task b must unlock: {ids:?}"
    );
    assert!(!ids.contains(&task_a));
    assert_eq!(
        std::fs::read_to_string(repo.join("README.md")).unwrap(),
        "base\n"
    );
    verify_audit_chain(&hub);
}

#[test]
fn db_busy_returns_retryable_error_and_reads_still_work() {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let db_path = tmp.path().join("busy.db");
    let key = Secret::new([43u8; 32]);
    let clock = Arc::new(FakeClock::new(1_000));
    let hub = open_file_hub(&db_path, &key, &data_dir, clock);

    // A second connection (another process) takes the write lock.
    let blocker = Db::open(&db_path, &key).unwrap();
    blocker
        .read(|conn| {
            conn.execute_batch("BEGIN IMMEDIATE")?;
            Ok(())
        })
        .unwrap();

    // WAL readers are not blocked by an external writer.
    let read_start = Instant::now();
    let count: i64 = hub
        .db()
        .read(|conn| Ok(conn.query_row("SELECT count(*) FROM settings", [], |row| row.get(0))?))
        .unwrap();
    assert_eq!(count, 0);
    assert!(
        read_start.elapsed() < Duration::from_secs(1),
        "reads must not wait for the external writer"
    );

    // Writes wait for the busy timeout, then surface the retryable db.locked.
    let err = settings::set(&hub, Scope::Computer, None, "test.busy", json!(1)).unwrap_err();
    assert_eq!(err.code(), "db.locked");
    assert!(err.retryable(), "db.locked must be retryable");

    // Once the lock is released the same write succeeds.
    blocker
        .read(|conn| {
            conn.execute_batch("COMMIT")?;
            Ok(())
        })
        .unwrap();
    settings::set(&hub, Scope::Computer, None, "test.busy", json!(1)).unwrap();
    assert_eq!(
        settings::get(&hub, Scope::Computer, None, "test.busy").unwrap(),
        Some(json!(1))
    );
}

#[test]
fn keychain_denied_fails_closed_and_never_writes_a_key() {
    let store = DeniedStore {
        writes: AtomicUsize::new(0),
    };
    for database_exists in [false, true] {
        let err = load_or_create_master_key(&store, database_exists).unwrap_err();
        assert_eq!(err.code(), "keychain.unavailable");
        assert!(!err.retryable());
    }
    assert_eq!(
        store.writes.load(Ordering::SeqCst),
        0,
        "a denied keychain must never be written to"
    );
}

#[test]
fn ten_thousand_tasks_import_and_available_tasks_under_50ms_during_merge() {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let repo = tmp.path().join("repo");
    init_repo(&repo);
    let merge_marker = tmp.path().join("merge-started.marker");
    configure_slow_merge_driver(&repo, &merge_marker);
    let db_path = tmp.path().join("perf.db");
    let key = Secret::new([47u8; 32]);
    let clock = Arc::new(FakeClock::new(1_000));
    let hub = Arc::new(open_file_hub(&db_path, &key, &data_dir, clock));

    let workspace = workspace::create(
        &hub,
        CreateWorkspace {
            name: "Perf WS".into(),
            description: None,
            root_path: None,
        },
    )
    .unwrap();
    let project = project::create(
        &hub,
        NewProject {
            workspace_id: workspace.id,
            name: "Perf Project".into(),
            repo_path: repo.to_string_lossy().into_owned(),
            base_branch: Some("main".into()),
        },
    )
    .unwrap();

    let imported = plan::import(&hub, project.id, big_plan(10_000)).unwrap();
    plan::lock(&hub, imported.plan_version_id, "tester").unwrap();

    let plan_id = imported.plan_version_id;
    let worker = seed_agent(&hub, Tier::Worker);
    let reviewer = seed_agent(&hub, Tier::Leader);
    // One warm-up call before timed samples: first-touch page faults on a
    // freshly started test process are not query cost.
    assert_eq!(
        locks::available_tasks(&hub, plan_id, None).unwrap().len(),
        10_000
    );
    let mut max_available = Duration::ZERO;
    for actor in [None, Some(&worker)] {
        for _ in 0..5 {
            let start = Instant::now();
            let available = locks::available_tasks(&hub, plan_id, actor).unwrap();
            let elapsed = start.elapsed();
            assert_eq!(available.len(), 10_000);
            max_available = max_available.max(elapsed);
        }
    }
    assert!(
        max_available < Duration::from_millis(50),
        "get_available_tasks took {max_available:?} (limit 50 ms)"
    );

    // Put one task through review and start its merge in another thread. While
    // the merge is in flight, `get_available_tasks` must stay fast: the merge
    // runs git outside the database lock.
    let task_zero = task_by_title(&hub, "Task 0");
    let files: Vec<String> = (0..10).map(|i| format!("files/f{i:03}.txt")).collect();
    let worktree = {
        let claim = hub
            .apply_event(task_zero, TaskEvent::Claim, &worker, EventInput::default())
            .unwrap();
        let token = claim.lease.unwrap().fencing_token;
        hub.apply_event(task_zero, TaskEvent::Start, &worker, with_token(token))
            .unwrap();
        let path = PathBuf::from(
            hub.db()
                .read(|conn| task_repo::get(conn, task_zero))
                .unwrap()
                .unwrap()
                .worktree_path
                .unwrap(),
        );
        std::fs::create_dir_all(path.join("files")).unwrap();
        for name in &files {
            std::fs::write(path.join(name), format!("content of {name}\n")).unwrap();
        }
        std::fs::write(path.join("slow.txt"), "from task\n").unwrap();
        git_ok(&path, &["add", "-A"]);
        git_ok(&path, &["commit", "-q", "-m", "task work"]);
        hub.apply_event(
            task_zero,
            TaskEvent::PostEvidence,
            &worker,
            with_token(token),
        )
        .unwrap();
        hub.apply_event(
            task_zero,
            TaskEvent::ValidationPassed,
            &Actor::system(),
            EventInput::default(),
        )
        .unwrap();
        hub.apply_event(
            task_zero,
            TaskEvent::Approve,
            &reviewer,
            EventInput::default(),
        )
        .unwrap();
        path
    };
    // Advance the integration branch on the same file so the three-way merge
    // must run the slow merge driver.
    let integration = project_init_integration(&hub, project.id).unwrap();
    let integration_worktree = PathBuf::from(integration.worktree_path);
    std::fs::write(integration_worktree.join("slow.txt"), "from integration\n").unwrap();
    git_ok(&integration_worktree, &["add", "slow.txt"]);
    git_ok(
        &integration_worktree,
        &["commit", "-q", "-m", "integration work"],
    );

    // Warm-up after the workflow's writes: refilling the page cache after the
    // task transitions is setup cost, not merge-time query cost.
    assert_eq!(
        locks::available_tasks(&hub, plan_id, None).unwrap().len(),
        9_999
    );

    let done = Arc::new(AtomicBool::new(false));
    let merge_hub = hub.clone();
    let merge_done = done.clone();
    let merge_thread = std::thread::spawn(move || {
        let outcome = merge_task(&merge_hub, task_zero).unwrap();
        merge_done.store(true, Ordering::SeqCst);
        outcome
    });
    let wait = Instant::now();
    while !merge_marker.exists() {
        assert!(
            wait.elapsed() < Duration::from_secs(15),
            "slow git merge never started"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    // Run a few calls while the real git merge is in flight (the merge driver
    // is sleeping); each call must stay under 50 ms and never wait on the DB
    // while git runs.
    assert!(
        !done.load(Ordering::SeqCst),
        "merge finished before the in-flight measurement started"
    );
    let mut max_during_merge = Duration::ZERO;
    let mut in_flight = 0usize;
    while in_flight < 3 && !done.load(Ordering::SeqCst) {
        let start = Instant::now();
        let available = locks::available_tasks(&hub, plan_id, None).unwrap();
        let elapsed = start.elapsed();
        assert_eq!(available.len(), 9_999, "task 0 is no longer pending");
        max_during_merge = max_during_merge.max(elapsed);
        in_flight += 1;
    }
    let outcome = merge_thread.join().unwrap();
    assert!(outcome.merged, "{outcome:?}");
    assert!(worktree.is_dir(), "task worktree exists before cleanup");
    assert!(
        in_flight >= 1,
        "expected at least one available_tasks call while the merge was in flight"
    );
    assert!(
        max_during_merge < Duration::from_millis(50),
        "get_available_tasks during merge took {max_during_merge:?} (limit 50 ms)"
    );
    verify_audit_chain(&hub);
}
