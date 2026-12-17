use std::path::Path;
use std::sync::Arc;

use super::*;
use crate::clock::FakeClock;
use crate::db::Db;
use crate::ids::PlanVersionId;
use crate::plan::{self, PlanDraft};
use crate::project::{self, NewProject};
use crate::security::{MemoryStore, Secret};
use crate::workspace::{self, CreateWorkspace};

fn run_git(dir: &Path, args: &[&str]) -> git::cli::GitOutput {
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
    git::cli::GitOutput {
        stdout: String::from_utf8_lossy(&out.stdout).trim().to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        exit_code: out.status.code(),
    }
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

fn test_hub(data_dir: &Path) -> Hub {
    let db = Db::open_in_memory(&Secret::new([7u8; 32])).unwrap();
    db.migrate(0).unwrap();
    Hub::new(
        db,
        Arc::new(FakeClock::new(1_000)),
        Box::new(MemoryStore::new()),
        data_dir.to_path_buf(),
    )
}

fn setup() -> (Hub, tempfile::TempDir, tempfile::TempDir, ProjectId) {
    let data = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    init_repo(repo.path());
    let hub = test_hub(data.path());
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
    (hub, data, repo, project.id)
}

fn import_plan(hub: &Hub, project: ProjectId) -> PlanVersionId {
    let draft: PlanDraft =
        serde_json::from_str(include_str!("../../../fixtures/plan-v1.json")).unwrap();
    plan::import(hub, project, draft).unwrap().plan_version_id
}

fn task(hub: &Hub, title: &str) -> TaskId {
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

#[test]
fn integration_branch_and_worktree_are_idempotent() {
    let (hub, _data, repo, project) = setup();
    let first = project_init_integration(&hub, project).unwrap();
    let second = project_init_integration(&hub, project).unwrap();
    assert_eq!(first, second);

    assert_eq!(first.branch, "hierarchy/integration/proj");
    assert!(Path::new(&first.worktree_path).is_dir());
    let head = run_git(repo.path(), &["rev-parse", &first.branch]);
    assert_eq!(head.stdout, first.head_commit);
    // The user's checkout is untouched: still on main.
    assert_eq!(
        run_git(repo.path(), &["branch", "--show-current"]).stdout,
        "main"
    );
}

#[test]
fn task_worktree_is_created_from_integration_head() {
    let (hub, _data, repo, project) = setup();
    import_plan(&hub, project);
    let integration = project_init_integration(&hub, project).unwrap();

    let id = task(&hub, "Initialise repository");
    let info = worktree_create(&hub, id).unwrap();
    assert_eq!(info.branch, format!("hierarchy/task-{id}"));
    assert_eq!(info.base_commit, integration.head_commit);
    assert!(Path::new(&info.path).is_dir());

    let row = hub
        .db()
        .read(|conn| task_repo::get(conn, id))
        .unwrap()
        .unwrap();
    assert_eq!(row.branch_name.as_deref(), Some(info.branch.as_str()));
    assert_eq!(row.worktree_path.as_deref(), Some(info.path.as_str()));
    assert_eq!(row.base_commit.as_deref(), Some(info.base_commit.as_str()));

    // Idempotent.
    assert_eq!(worktree_create(&hub, id).unwrap(), info);
    // A real worktree of the repo.
    assert!(worktree_registered(repo.path(), Path::new(&info.path)).unwrap());
}

#[test]
fn user_checkout_is_never_modified() {
    let (hub, _data, repo, project) = setup();
    import_plan(&hub, project);
    let user_file = repo.path().join("user-file.txt");
    std::fs::write(&user_file, "mine").unwrap();
    let before = run_git(repo.path(), &["status", "--porcelain"]).stdout;

    let id = task(&hub, "Initialise repository");
    worktree_create(&hub, id).unwrap();

    assert_eq!(std::fs::read_to_string(&user_file).unwrap(), "mine");
    assert_eq!(
        run_git(repo.path(), &["status", "--porcelain"]).stdout,
        before
    );
    assert_eq!(
        run_git(repo.path(), &["branch", "--show-current"]).stdout,
        "main"
    );
}

#[test]
fn paths_with_spaces_and_unicode_work() {
    let base = tempfile::tempdir().unwrap();
    let repo_dir = base.path().join("rêpo with space");
    std::fs::create_dir(&repo_dir).unwrap();
    init_repo(&repo_dir);

    let data = tempfile::tempdir().unwrap();
    let hub = test_hub(data.path());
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
            repo_path: repo_dir.to_string_lossy().into_owned(),
            base_branch: None,
        },
    )
    .unwrap();
    import_plan(&hub, project.id);

    let id = task(&hub, "Initialise repository");
    let info = worktree_create(&hub, id).unwrap();
    assert!(Path::new(&info.path).is_dir());
}

#[test]
fn removal_refuses_paths_outside_the_worktree_root() {
    let (hub, _data, repo, project) = setup();
    import_plan(&hub, project);
    let id = task(&hub, "Initialise repository");
    worktree_create(&hub, id).unwrap();

    // Tamper: point the task at the user's repository.
    hub.db()
        .write(|tx| {
            tx.execute(
                "UPDATE tasks SET worktree_path = ?2 WHERE id = ?1",
                rusqlite::params![id.to_string(), repo.path().to_string_lossy()],
            )?;
            Ok(())
        })
        .unwrap();

    let err = worktree_remove(&hub, id).unwrap_err();
    assert_eq!(err.code(), crate::error::codes::INVALID_INPUT);
    assert!(repo.path().is_dir());
}

#[test]
fn concurrent_worktree_creation_is_serialized_by_the_repo_lock() {
    let (hub, _data, _repo, project) = setup();
    import_plan(&hub, project);
    let a = task(&hub, "Initialise repository");
    let b = task(&hub, "Add CI pipeline");

    let (ra, rb) = std::thread::scope(|scope| {
        let ha = scope.spawn(|| worktree_create(&hub, a));
        let hb = scope.spawn(|| worktree_create(&hub, b));
        (ha.join().unwrap(), hb.join().unwrap())
    });
    let ra = ra.unwrap();
    let rb = rb.unwrap();
    assert_ne!(ra.path, rb.path);
    assert!(Path::new(&ra.path).is_dir());
    assert!(Path::new(&rb.path).is_dir());
}
