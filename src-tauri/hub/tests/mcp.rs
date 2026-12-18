//! End-to-end MCP tests: a real `rmcp` Streamable-HTTP client drives a full
//! task lifecycle against the loopback server, plus the required negatives
//! (self-review, zombie lease, missing/revoked token, contended lock).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hierarchy_hub::Hub;
use hierarchy_hub::agents::{self, NewAgent};
use hierarchy_hub::clock::FakeClock;
use hierarchy_hub::db::Db;
use hierarchy_hub::ids::{ProjectId, TaskId};
use hierarchy_hub::mcp::McpManager;
use hierarchy_hub::plan;
use hierarchy_hub::project::{self, NewProject};
use hierarchy_hub::security::{Secret, SecretStore};
use hierarchy_hub::task::repo as task_repo;
use hierarchy_hub::tier::Tier;
use hierarchy_hub::workspace::{self, CreateWorkspace};
use rmcp::model::{
    CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation, ProtocolVersion,
};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::{ClientLifecycleMode, ClientServiceExt};
use serde_json::{Value, json};

#[derive(Default)]
struct TestStore {
    entries: Mutex<HashMap<String, Vec<u8>>>,
}

impl SecretStore for TestStore {
    fn get(&self, name: &str) -> hierarchy_hub::error::HubResult<Option<Secret<Vec<u8>>>> {
        let entries = self.entries.lock().unwrap();
        Ok(entries.get(name).cloned().map(Secret::new))
    }

    fn set(&self, name: &str, value: Secret<Vec<u8>>) -> hierarchy_hub::error::HubResult<()> {
        self.entries
            .lock()
            .unwrap()
            .insert(name.to_string(), value.into_inner());
        Ok(())
    }

    fn delete(&self, name: &str) -> hierarchy_hub::error::HubResult<()> {
        self.entries.lock().unwrap().remove(name);
        Ok(())
    }
}

struct Fixture {
    _tmp: tempfile::TempDir,
    hub: Arc<Hub>,
    clock: Arc<FakeClock>,
    project_id: ProjectId,
    repo: PathBuf,
    worker_token: String,
    worker2_token: String,
    reviewer_token: String,
    task_a: TaskId,
    task_b: TaskId,
    task_c: TaskId,
    manager: Arc<McpManager>,
    url: String,
}

fn git(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git must be available for MCP integration tests")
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
    git_ok(repo, &["init", "-b", "main"]);
    git_ok(repo, &["config", "user.name", "MCP Test"]);
    git_ok(repo, &["config", "user.email", "mcp-test@example.com"]);
    git_ok(repo, &["config", "commit.gpgsign", "false"]);
    std::fs::write(repo.join("README.md"), "base\n").unwrap();
    git_ok(repo, &["add", "-A"]);
    git_ok(repo, &["commit", "-m", "initial commit"]);
}

fn issue_token(hub: &Hub, name: &str, tier: Tier) -> String {
    let issued = agents::issue_token(
        hub,
        NewAgent {
            name: name.to_string(),
            provider: "openai".to_string(),
            model: "gpt-4o-mini".to_string(),
            tier,
            declared_capabilities: vec![],
        },
    )
    .expect("issue token");
    issued.token.expose_secret().clone()
}

fn draft() -> Value {
    json!({
        "schema_version": 1,
        "stages": [{
            "name": "Stage One",
            "description": "Lifecycle stage",
            "entry_criteria": ["Spec approved"],
            "exit_criteria": [
                { "type": "all_phases_complete" },
                { "type": "no_blocked_tasks" },
                { "type": "all_tasks_have_evidence" }
            ],
            "phases": [{
                "name": "Phase One",
                "tasks": [
                    {
                        "key": "a",
                        "title": "Task a",
                        "description": "first task",
                        "min_tier": "worker",
                        "required_evidence": [{ "kind": "command_result" }],
                        "lock_keys": ["shared"],
                        "touches_paths": ["a.txt"]
                    },
                    {
                        "key": "b",
                        "title": "Task b",
                        "description": "dependent task",
                        "min_tier": "worker",
                        "required_evidence": [{ "kind": "test_output" }],
                        "depends_on": ["a"],
                        "lock_keys": ["shared"],
                        "touches_paths": ["b.txt"]
                    },
                    {
                        "key": "c",
                        "title": "Task c",
                        "description": "contended task",
                        "min_tier": "worker",
                        "required_evidence": [{ "kind": "command_result" }],
                        "lock_keys": ["shared"],
                        "touches_paths": ["c.txt"]
                    }
                ]
            }]
        }]
    })
}

async fn setup() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let repo = tmp.path().join("repo");
    init_repo(&repo);

    let db = Db::open_in_memory(&Secret::new([17u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let clock = Arc::new(FakeClock::new(10_000));
    let hub = Arc::new(Hub::new(
        db,
        clock.clone(),
        Box::new(TestStore::default()),
        data_dir,
    ));

    let workspace = workspace::create(
        &hub,
        CreateWorkspace {
            name: "MCP WS".into(),
            description: None,
            root_path: None,
        },
    )
    .unwrap();
    let project = project::create(
        &hub,
        NewProject {
            workspace_id: workspace.id,
            name: "MCP Project".into(),
            repo_path: repo.to_string_lossy().into_owned(),
            base_branch: Some("main".into()),
        },
    )
    .unwrap();

    let parsed: plan::PlanDraft = serde_json::from_value(draft()).unwrap();
    let imported = plan::import(&hub, project.id, parsed).unwrap();
    let locked = plan::lock(&hub, imported.plan_version_id, "tester").unwrap();

    let tasks = hub
        .db()
        .read(|conn| task_repo::list_by_plan(conn, locked.id))
        .unwrap();
    let find = |title: &str| {
        tasks
            .iter()
            .find(|task| task.title == title)
            .unwrap_or_else(|| panic!("missing task {title}"))
            .id
    };
    let task_a = find("Task a");
    let task_b = find("Task b");
    let task_c = find("Task c");

    let worker_token = issue_token(&hub, "worker-1", Tier::Worker);
    let worker2_token = issue_token(&hub, "worker-2", Tier::Worker);
    let reviewer_token = issue_token(&hub, "reviewer-1", Tier::Leader);

    let manager = Arc::new(McpManager::new());
    let status = manager.start(hub.clone()).await.expect("start MCP");
    assert!(status.running);
    let url = status.url.expect("running status has url");

    Fixture {
        _tmp: tmp,
        hub,
        clock,
        project_id: project.id,
        repo,
        worker_token,
        worker2_token,
        reviewer_token,
        task_a,
        task_b,
        task_c,
        manager,
        url,
    }
}

type Client = rmcp::service::RunningService<rmcp::RoleClient, ClientConfig>;

async fn connect(url: &str, token: &str) -> Client {
    let transport = StreamableHttpClientTransport::with_client(
        reqwest::Client::new(),
        // `auth_header` takes the raw bearer token (it adds the `Bearer ` prefix).
        StreamableHttpClientTransportConfig::with_uri(url.to_string()).auth_header(token),
    );
    let client_info = ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new("hierarchy-mcp-test", "0.1.0"),
    );
    client_info
        .serve_with_lifecycle(
            transport,
            ClientLifecycleMode::Auto {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
                legacy_version: Some(ProtocolVersion::V_2025_11_25),
            },
        )
        .await
        .expect("MCP client connects")
}

/// Call a tool and return `(is_error, parsed JSON body)`.
async fn call(client: &Client, name: &str, args: Value) -> (bool, Value) {
    let params = CallToolRequestParams::new(name.to_string())
        .with_arguments(args.as_object().cloned().unwrap_or_default());
    let result = client.call_tool(params).await.expect("tool call transport");
    let text = result
        .content
        .iter()
        .filter_map(|block| block.as_text())
        .map(|text| text.text.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    (result.is_error.unwrap_or(false), parsed)
}

fn error_code(body: &Value) -> &str {
    body["error"]["code"].as_str().unwrap_or("<missing code>")
}

fn audit_count(hub: &Hub) -> i64 {
    hub.db()
        .read(|conn| Ok(conn.query_row("SELECT count(*) FROM audit_log", [], |row| row.get(0))?))
        .unwrap()
}

#[tokio::test]
async fn full_lifecycle_over_mcp_merges_and_unlocks_dependent() {
    let fx = setup().await;
    let worker = connect(&fx.url, &fx.worker_token).await;
    let reviewer = connect(&fx.url, &fx.reviewer_token).await;

    let tools = worker.list_all_tools().await.unwrap();
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
    for expected in [
        "register_agent",
        "get_project_state",
        "get_available_tasks",
        "get_task_context",
        "claim_task",
        "renew_task_lock",
        "release_task",
        "post_evidence",
        "request_review",
        "get_review_queue",
        "post_review",
        "check_hooks",
        "report_hook_violation",
        "claim_review",
        "release_review",
        "get_escalations",
        "resolve_escalation",
        "report_usage",
        "send_message",
        "get_messages",
        "request_agent_action",
        "query_memory",
        "post_memory",
        "upvote_memory",
    ] {
        assert!(
            names.contains(&expected),
            "missing tool {expected}: {names:?}"
        );
    }

    let (is_error, registered) = call(&worker, "register_agent", json!({})).await;
    assert!(!is_error, "{registered}");
    assert_eq!(registered["name"], "worker-1");
    assert_eq!(registered["tier"], "worker");

    let (is_error, state) = call(
        &worker,
        "get_project_state",
        json!({ "project_id": fx.project_id.to_string() }),
    )
    .await;
    assert!(!is_error, "{state}");
    assert_eq!(state["plan"]["status"], "locked");
    assert_eq!(state["stages"][0]["status"], "active");

    // Only Task a is available initially (b depends on a; c is also free but
    // has no unmet dependency, so both a and c are listed).
    let (is_error, available) = call(
        &worker,
        "get_available_tasks",
        json!({ "project_id": fx.project_id.to_string() }),
    )
    .await;
    assert!(!is_error, "{available}");
    let available_ids: Vec<String> = available["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|task| task["id"].as_str().unwrap().to_string())
        .collect();
    assert!(available_ids.contains(&fx.task_a.to_string()));
    assert!(available_ids.contains(&fx.task_c.to_string()));
    assert!(!available_ids.contains(&fx.task_b.to_string()));

    // Claim + start: grants a lease with a fencing token and creates the worktree.
    let (is_error, claim) = call(
        &worker,
        "claim_task",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(!is_error, "{claim}");
    assert_eq!(claim["task"]["state"], "in_progress");
    let token = claim["lease"]["fencing_token"]
        .as_i64()
        .expect("fencing token");
    let worktree = PathBuf::from(
        claim["task"]["worktree_path"]
            .as_str()
            .expect("worktree path"),
    );
    assert!(
        worktree.is_dir(),
        "worktree must exist at {}",
        worktree.display()
    );

    let (is_error, renewed) = call(
        &worker,
        "renew_task_lock",
        json!({ "task_id": fx.task_a.to_string(), "fencing_token": token }),
    )
    .await;
    assert!(!is_error, "{renewed}");
    assert_eq!(renewed["fencing_token"], token);
    assert_eq!(renewed["renewals"], 1);

    let (is_error, context) = call(
        &worker,
        "get_task_context",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(!is_error, "{context}");
    assert_eq!(context["task"]["state"], "in_progress");
    assert_eq!(context["lessons"], json!([]));
    assert_eq!(context["dependencies"], json!([]));

    // Commit real work on the task branch so the merge gate has something to merge.
    std::fs::write(worktree.join("a.txt"), "from task a\n").unwrap();
    git_ok(&worktree, &["add", "-A"]);
    git_ok(&worktree, &["commit", "-m", "task a work"]);

    let (is_error, posted) = call(
        &worker,
        "post_evidence",
        json!({
            "task_id": fx.task_a.to_string(),
            "fencing_token": token,
            "kind": "command_result",
            "payload": { "command": "echo ok", "exit_code": 0, "stdout": "ok" }
        }),
    )
    .await;
    assert!(!is_error, "{posted}");
    assert_eq!(posted["task"]["state"], "in_review");

    let (is_error, confirmed) = call(
        &worker,
        "request_review",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(!is_error, "{confirmed}");
    assert_eq!(confirmed["task"]["state"], "in_review");

    let (is_error, queue) = call(&reviewer, "get_review_queue", json!({})).await;
    assert!(!is_error, "{queue}");
    let entry = queue["queue"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["task"]["id"] == fx.task_a.to_string())
        .expect("task a in review queue");
    let evidence = entry["latest_evidence"].as_array().unwrap();
    assert_eq!(evidence.len(), 1);
    let evaluated = json!([{
        "id": evidence[0]["id"],
        "checksum_sha256": evidence[0]["checksum_sha256"],
    }]);

    // Reviewer approves; the merge gate merges the task branch.
    let (is_error, reviewed) = call(
        &reviewer,
        "post_review",
        json!({
            "task_id": fx.task_a.to_string(),
            "approved": true,
            "feedback": "looks good",
            "inspected_evidence": evaluated
        }),
    )
    .await;
    assert!(!is_error, "{reviewed}");
    assert_eq!(reviewed["task"]["state"], "approved");
    assert_eq!(reviewed["task"]["merge_status"], "merged");
    assert_eq!(reviewed["merge"]["merged"], true);
    assert!(
        reviewed["merge"]["changed_files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|file| file.as_str().unwrap().contains("a.txt")),
        "merge must report a.txt as changed: {reviewed}"
    );

    // The dependent task unlocks only after the merge.
    let (is_error, available) = call(
        &worker,
        "get_available_tasks",
        json!({ "project_id": fx.project_id.to_string() }),
    )
    .await;
    assert!(!is_error, "{available}");
    let available_ids: Vec<String> = available["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|task| task["id"].as_str().unwrap().to_string())
        .collect();
    assert!(
        available_ids.contains(&fx.task_b.to_string()),
        "dependent task b must unlock after merge: {available}"
    );

    // Merged commits are on the integration branch only; the user's base branch
    // and checkout are untouched.
    let project = project::get(&fx.hub, fx.project_id).unwrap();
    let integration_branch = project
        .integration_branch
        .expect("integration branch recorded");
    assert_eq!(
        git_ok(&fx.repo, &["show", &format!("{integration_branch}:a.txt")]),
        "from task a"
    );
    assert!(
        !git(&fx.repo, &["show", "main:a.txt"]).status.success(),
        "base branch must not contain task work"
    );
    assert_eq!(
        std::fs::read_to_string(fx.repo.join("README.md")).unwrap(),
        "base\n",
        "user checkout must stay untouched"
    );

    // Usage reporting works through MCP and the audit chain stays valid.
    let (is_error, usage) = call(
        &worker,
        "report_usage",
        json!({
            "project_id": fx.project_id.to_string(),
            "task_id": fx.task_a.to_string(),
            "provider": "openai",
            "model": "gpt-4o-mini",
            "input_tokens": 1000,
            "output_tokens": 500
        }),
    )
    .await;
    assert!(!is_error, "{usage}");
    assert!(usage["cost_micro_usd"].as_i64().unwrap() > 0);

    let chain = fx
        .hub
        .db()
        .read(|conn| hierarchy_hub::audit::verify_chain(conn, Default::default()))
        .unwrap();
    assert!(chain.ok, "audit chain must verify after the full lifecycle");
    let agent_rows: i64 = fx
        .hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM audit_log WHERE action = 'mcp.tool_called' AND actor_type = 'agent'",
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert!(
        agent_rows >= 10,
        "each tool call must be audited as agent ({agent_rows})"
    );

    worker.cancel().await.ok();
    reviewer.cancel().await.ok();
    fx.manager.stop(&fx.hub).await.unwrap();
}

#[tokio::test]
async fn missing_or_revoked_tokens_and_bad_origin_are_rejected_before_tools() {
    let fx = setup().await;
    let http = reqwest::Client::new();
    let init_body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": { "name": "raw-test", "version": "0.1" }
        }
    });
    let send = |headers: Vec<(&'static str, String)>| {
        let request = http
            .post(&fx.url)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream");
        headers
            .into_iter()
            .fold(request, |request, (name, value)| {
                request.header(name, value)
            })
            .body(init_body.to_string())
            .send()
    };

    // No Authorization header.
    let response = send(vec![]).await.unwrap();
    assert_eq!(response.status().as_u16(), 401, "missing token must be 401");

    // Malformed scheme.
    let response = send(vec![("authorization", "Basic dXNlcjpwYXNz".into())])
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 401, "non-bearer must be 401");

    // Unknown token.
    let response = send(vec![("authorization", "Bearer hier_deadbeef".into())])
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 401, "unknown token must be 401");

    // Revoked token.
    let revocable = issue_token(&fx.hub, "revoked-agent", Tier::Worker);
    let agent = agents::list(&fx.hub)
        .unwrap()
        .into_iter()
        .find(|agent| agent.name == "revoked-agent")
        .unwrap();
    agents::revoke_token(&fx.hub, agent.id).unwrap();
    let response = send(vec![("authorization", format!("Bearer {revocable}"))])
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 401, "revoked token must be 401");

    // Tokens issued above are the only audit rows written; none came from HTTP.
    let before = audit_count(&fx.hub);

    // Foreign Origin with a valid token.
    let response = send(vec![
        ("authorization", format!("Bearer {}", fx.worker_token)),
        ("origin", "http://evil.example".into()),
    ])
    .await
    .unwrap();
    assert_eq!(
        response.status().as_u16(),
        403,
        "foreign origin must be 403"
    );

    // Rejected requests must not run any tool or touch the audit log.
    assert_eq!(
        audit_count(&fx.hub),
        before,
        "rejected requests must not reach any tool"
    );
    fx.manager.stop(&fx.hub).await.unwrap();
}

#[tokio::test]
async fn self_review_is_rejected_over_mcp() {
    let fx = setup().await;
    // A reviewer-tier agent that authors the work still cannot approve it.
    let author_token = issue_token(&fx.hub, "author-reviewer", Tier::Leader);
    let author = connect(&fx.url, &author_token).await;

    let (is_error, claim) = call(
        &author,
        "claim_task",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(!is_error, "{claim}");
    let token = claim["lease"]["fencing_token"].as_i64().unwrap();
    let (is_error, posted) = call(
        &author,
        "post_evidence",
        json!({
            "task_id": fx.task_a.to_string(),
            "fencing_token": token,
            "kind": "command_result",
            "payload": { "command": "true", "exit_code": 0, "stdout": "ok" }
        }),
    )
    .await;
    assert!(!is_error, "{posted}");
    assert_eq!(posted["task"]["state"], "in_review");

    // The queue is filtered per agent: the author is never eligible.
    let (is_error, queue) = call(&author, "get_review_queue", json!({})).await;
    assert!(!is_error, "{queue}");
    assert!(
        queue["queue"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["task"]["id"] != fx.task_a.to_string()),
        "author must not see the task in its review queue: {queue}"
    );
    let (is_error, context) = call(
        &author,
        "get_task_context",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(!is_error, "{context}");
    let evidence = &context["evidence"][0];
    let (is_error, reviewed) = call(
        &author,
        "post_review",
        json!({
            "task_id": fx.task_a.to_string(),
            "approved": true,
            "feedback": "approving my own work",
            "inspected_evidence": [{ "id": evidence["id"], "checksum_sha256": evidence["checksum_sha256"] }]
        }),
    )
    .await;
    assert!(is_error, "self-review must fail: {reviewed}");
    assert_eq!(error_code(&reviewed), "review.self_review");

    author.cancel().await.ok();
    fx.manager.stop(&fx.hub).await.unwrap();
}

#[tokio::test]
async fn zombie_agent_cannot_post_evidence_or_renew_after_lease_expiry() {
    let fx = setup().await;
    let zombie = connect(&fx.url, &fx.worker_token).await;
    let next = connect(&fx.url, &fx.worker2_token).await;

    let (is_error, claim) = call(
        &zombie,
        "claim_task",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(!is_error, "{claim}");
    let old_token = claim["lease"]["fencing_token"].as_i64().unwrap();

    // Expire the lease without running the sweeper: the next claim reclaims it.
    fx.clock
        .advance(hierarchy_hub::lease::DEFAULT_LEASE_MINUTES * 60_000 + 1_000);
    let (is_error, reclaim) = call(
        &next,
        "claim_task",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(
        !is_error,
        "second worker must be able to claim the expired task: {reclaim}"
    );
    let new_token = reclaim["lease"]["fencing_token"].as_i64().unwrap();
    assert_ne!(old_token, new_token, "fencing tokens must increase");

    let (is_error, evidence) = call(
        &zombie,
        "post_evidence",
        json!({
            "task_id": fx.task_a.to_string(),
            "fencing_token": old_token,
            "kind": "command_result",
            "payload": { "command": "true", "exit_code": 0, "stdout": "zombie write" }
        }),
    )
    .await;
    assert!(is_error, "zombie evidence must be rejected: {evidence}");
    assert_eq!(error_code(&evidence), "lease.stale");

    let (is_error, renew) = call(
        &zombie,
        "renew_task_lock",
        json!({ "task_id": fx.task_a.to_string(), "fencing_token": old_token }),
    )
    .await;
    assert!(is_error, "zombie renewal must be rejected: {renew}");
    assert_eq!(error_code(&renew), "lease.stale");

    let (is_error, release) = call(
        &zombie,
        "release_task",
        json!({ "task_id": fx.task_a.to_string(), "fencing_token": old_token }),
    )
    .await;
    assert!(is_error, "zombie release must be rejected: {release}");
    assert_eq!(error_code(&release), "lease.stale");

    // The current holder is unaffected and can continue.
    let (is_error, posted) = call(
        &next,
        "post_evidence",
        json!({
            "task_id": fx.task_a.to_string(),
            "fencing_token": new_token,
            "kind": "command_result",
            "payload": { "command": "true", "exit_code": 0, "stdout": "ok" }
        }),
    )
    .await;
    assert!(!is_error, "{posted}");
    assert_eq!(posted["task"]["state"], "in_review");

    zombie.cancel().await.ok();
    next.cancel().await.ok();
    fx.manager.stop(&fx.hub).await.unwrap();
}

#[tokio::test]
async fn contended_lock_hides_task_and_rejects_claim() {
    let fx = setup().await;
    let first = connect(&fx.url, &fx.worker_token).await;
    let second = connect(&fx.url, &fx.worker2_token).await;

    let (is_error, claim) = call(
        &first,
        "claim_task",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(!is_error, "{claim}");

    // Task c shares lock key `shared` with Task a, so it is hidden and rejected.
    let (is_error, available) = call(
        &second,
        "get_available_tasks",
        json!({ "project_id": fx.project_id.to_string() }),
    )
    .await;
    assert!(!is_error, "{available}");
    let ids: Vec<String> = available["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|task| task["id"].as_str().unwrap().to_string())
        .collect();
    assert!(
        !ids.contains(&fx.task_c.to_string()),
        "contended task c must be hidden: {available}"
    );

    let (is_error, contended) = call(
        &second,
        "claim_task",
        json!({ "task_id": fx.task_c.to_string() }),
    )
    .await;
    assert!(is_error, "contended claim must fail: {contended}");
    assert_eq!(error_code(&contended), "lock.contended");

    let (is_error, dependent) = call(
        &second,
        "claim_task",
        json!({ "task_id": fx.task_b.to_string() }),
    )
    .await;
    assert!(is_error, "dependent claim must fail: {dependent}");
    assert_eq!(error_code(&dependent), "task.dependencies_not_ready");

    first.cancel().await.ok();
    second.cancel().await.ok();
    fx.manager.stop(&fx.hub).await.unwrap();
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
    git_ok(repo, &["commit", "-m", "add slow merge driver fixture"]);
    git_ok(
        repo,
        &[
            "config",
            "merge.slowdriver.driver",
            &format!("\"{script_posix}\" %O %A %B"),
        ],
    );
}

#[tokio::test]
async fn slow_merge_does_not_block_other_mcp_clients_or_the_db_lock() {
    let fx = setup().await;
    let marker = fx.repo.parent().unwrap().join("slow-merge.marker");
    configure_slow_merge_driver(&fx.repo, &marker);

    let worker = connect(&fx.url, &fx.worker_token).await;
    let second = connect(&fx.url, &fx.worker2_token).await;
    let reviewer = connect(&fx.url, &fx.reviewer_token).await;

    let (is_error, claim) = call(
        &worker,
        "claim_task",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(!is_error, "{claim}");
    let token = claim["lease"]["fencing_token"].as_i64().unwrap();
    let worktree = PathBuf::from(claim["task"]["worktree_path"].as_str().unwrap());
    // Advance the integration branch on the same file so the three-way merge
    // must run the slow merge driver.
    let integration =
        hierarchy_hub::git::worktree::project_init_integration(&fx.hub, fx.project_id).unwrap();
    let integration_worktree = PathBuf::from(integration.worktree_path);
    std::fs::write(integration_worktree.join("slow.txt"), "from integration\n").unwrap();
    git_ok(&integration_worktree, &["add", "slow.txt"]);
    git_ok(
        &integration_worktree,
        &["commit", "-m", "integration changes slow.txt"],
    );
    std::fs::write(worktree.join("a.txt"), "from task a\n").unwrap();
    std::fs::write(worktree.join("slow.txt"), "from task a\n").unwrap();
    git_ok(&worktree, &["add", "-A"]);
    git_ok(&worktree, &["commit", "-m", "task a work"]);

    let (is_error, posted) = call(
        &worker,
        "post_evidence",
        json!({
            "task_id": fx.task_a.to_string(),
            "fencing_token": token,
            "kind": "command_result",
            "payload": { "command": "true", "exit_code": 0, "stdout": "ok" }
        }),
    )
    .await;
    assert!(!is_error, "{posted}");
    let (is_error, confirmed) = call(
        &worker,
        "request_review",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(!is_error, "{confirmed}");

    let (is_error, queue) = call(&reviewer, "get_review_queue", json!({})).await;
    assert!(!is_error, "{queue}");
    let entry = queue["queue"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["task"]["id"] == fx.task_a.to_string())
        .expect("task a in review queue");
    let evidence = &entry["latest_evidence"][0];
    let review_args = json!({
        "task_id": fx.task_a.to_string(),
        "approved": true,
        "feedback": "slow merge",
        "inspected_evidence": [{
            "id": evidence["id"],
            "checksum_sha256": evidence["checksum_sha256"],
        }]
    });
    let review_call =
        tokio::spawn(async move { call(&reviewer, "post_review", review_args).await });

    // Wait until the slow git merge has actually started, then probe from a
    // second MCP client while it is sleeping in the driver.
    let wait = Instant::now();
    while !marker.exists() {
        if review_call.is_finished() {
            let outcome = review_call.await.unwrap();
            panic!("post_review finished before the slow merge started: {outcome:?}");
        }
        assert!(
            wait.elapsed() < Duration::from_secs(15),
            "slow git merge never started"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        !review_call.is_finished(),
        "the delayed merge finished before the probe"
    );

    let start = Instant::now();
    let (is_error, available) = call(
        &second,
        "get_available_tasks",
        json!({ "project_id": fx.project_id.to_string() }),
    )
    .await;
    let elapsed = start.elapsed();
    assert!(!is_error, "{available}");
    assert!(
        elapsed < Duration::from_millis(1000),
        "get_available_tasks took {elapsed:?} while a slow merge was in flight"
    );

    // A direct DB read must also answer while git is sleeping: the DB mutex
    // is not held across the git call.
    let db_start = Instant::now();
    let count: i64 = fx
        .hub
        .db()
        .read(|conn| Ok(conn.query_row("SELECT count(*) FROM tasks", [], |row| row.get(0))?))
        .unwrap();
    let db_elapsed = db_start.elapsed();
    assert_eq!(count, 3);
    assert!(
        db_elapsed < Duration::from_millis(500),
        "a DB read waited {db_elapsed:?} for the in-flight git merge"
    );
    assert!(
        !review_call.is_finished(),
        "the merge was already finished when the probes returned"
    );

    let (is_error, reviewed) = review_call.await.unwrap();
    assert!(!is_error, "{reviewed}");
    assert_eq!(reviewed["task"]["merge_status"], "merged", "{reviewed}");
    assert_eq!(reviewed["merge"]["merged"], true, "{reviewed}");

    worker.cancel().await.ok();
    second.cancel().await.ok();
    fx.manager.stop(&fx.hub).await.unwrap();
}

#[tokio::test]
async fn phase3_validation_hooks_reviewer_change_and_merge_over_mcp() {
    let fx = setup().await;
    let worker = connect(&fx.url, &fx.worker_token).await;
    let reviewer = connect(&fx.url, &fx.reviewer_token).await;

    // Human installs a blocking secret-scan hook scoped to task a.
    let human = hierarchy_hub::actor::Actor::human();
    let hook = hierarchy_hub::hooks::create_hook(
        &fx.hub,
        hierarchy_hub::hooks::HookInput {
            scope: hierarchy_hub::hooks::HookScope::Task,
            scope_ref: Some(fx.task_a.to_string()),
            boundary: hierarchy_hub::hooks::HookBoundary::BeforeComplete,
            rule_type: hierarchy_hub::hooks::RuleType::SecretScan,
            params: json!({}),
            action: hierarchy_hub::hooks::HookAction::Block,
            severity: hierarchy_hub::hooks::HookSeverity::Critical,
        },
        &human,
    )
    .unwrap();
    assert_eq!(hook.scope, hierarchy_hub::hooks::HookScope::Task);

    let (is_error, claim) = call(
        &worker,
        "claim_task",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(!is_error, "{claim}");
    let token = claim["lease"]["fencing_token"].as_i64().unwrap();
    let worktree = PathBuf::from(claim["task"]["worktree_path"].as_str().unwrap());
    std::fs::write(worktree.join("a.txt"), "from task a\n").unwrap();
    git_ok(&worktree, &["add", "-A"]);
    git_ok(&worktree, &["commit", "-m", "task a work"]);

    // 1. Fake diff evidence is rejected with machine-readable findings.
    let (is_error, fake) = call(
        &worker,
        "post_evidence",
        json!({
            "task_id": fx.task_a.to_string(),
            "fencing_token": token,
            "kind": "file_diff",
            "payload": {
                "files": ["src/fake.rs"],
                "stats": { "additions": 99, "deletions": 7, "files": 3 }
            }
        }),
    )
    .await;
    assert!(is_error, "fabricated diff must be rejected: {fake}");
    assert_eq!(error_code(&fake), "evidence.invalid");
    let findings = fake["error"]["findings"].as_array().unwrap();
    assert!(
        findings
            .iter()
            .any(|f| f["code"] == "evidence.diff_mismatch"),
        "expected diff_mismatch finding: {fake}"
    );
    let (is_error, context) = call(
        &worker,
        "get_task_context",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(!is_error, "{context}");
    assert_eq!(context["task"]["state"], "in_progress");
    assert!(
        context["validation_findings"]["outcome"] == "failed",
        "validation findings must be visible in get_task_context: {context}"
    );

    // 2. Real evidence carrying a secret in the diff is blocked by the hook.
    std::fs::write(worktree.join("a.txt"), "AKIAIOSFODNN7EXAMPLE\n").unwrap();
    git_ok(&worktree, &["add", "-A"]);
    git_ok(&worktree, &["commit", "-m", "add secret"]);
    let (is_error, secret) = call(
        &worker,
        "post_evidence",
        json!({
            "task_id": fx.task_a.to_string(),
            "fencing_token": token,
            "kind": "command_result",
            "payload": { "command": "test", "exit_code": 0, "stdout": "ok" }
        }),
    )
    .await;
    assert!(is_error, "hook must block the secret: {secret}");
    assert_eq!(error_code(&secret), "evidence.invalid");
    let findings = secret["error"]["findings"].as_array().unwrap();
    assert!(
        findings.iter().any(|f| f["code"] == "hook.blocked"),
        "expected hook.blocked finding: {secret}"
    );
    let (is_error, dry) = call(
        &worker,
        "check_hooks",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(!is_error, "{dry}");
    assert_eq!(
        dry["blocked"], true,
        "check_hooks must report blocked: {dry}"
    );
    let (is_error, violation) = call(
        &worker,
        "report_hook_violation",
        json!({
            "task_id": fx.task_a.to_string(),
            "hook_id": hook.id.to_string(),
            "details": "secret found in a.txt",
            "severity": "warning"
        }),
    )
    .await;
    assert!(!is_error, "{violation}");
    assert_eq!(violation["recorded"], true);

    // 3. Fix the branch so the secret is gone from the final diff, then post
    // real evidence. A new attempt starts after validation_failed.
    git_ok(&worktree, &["reset", "--hard", "HEAD~1"]);
    std::fs::write(worktree.join("a.txt"), "from task a fixed\n").unwrap();
    git_ok(&worktree, &["add", "-A"]);
    git_ok(&worktree, &["commit", "-m", "fix secret"]);
    let (is_error, posted) = call(
        &worker,
        "post_evidence",
        json!({
            "task_id": fx.task_a.to_string(),
            "fencing_token": token,
            "kind": "command_result",
            "payload": { "command": "test", "exit_code": 0, "stdout": "all good" }
        }),
    )
    .await;
    assert!(!is_error, "{posted}");
    assert_eq!(posted["task"]["state"], "in_review");

    // 4. The human changes the reviewer mid-flight (reassign to reviewer-2).
    let issued = agents::issue_token(
        &fx.hub,
        NewAgent {
            name: "reviewer-2".into(),
            provider: "openai".into(),
            model: "gpt-4o-mini".into(),
            tier: Tier::Leader,
            declared_capabilities: vec![],
        },
    )
    .unwrap();
    let reviewer2_token = issued.token.expose_secret().clone();
    let reviewer2 = connect(&fx.url, &reviewer2_token).await;
    hierarchy_hub::review::reassign_review(&fx.hub, fx.task_a, Some(issued.agent.id), &human)
        .unwrap();

    // reviewer-1 lost eligibility; reviewer-2 sees the task and claims it.
    let (is_error, old_queue) = call(&reviewer, "get_review_queue", json!({})).await;
    assert!(!is_error, "{old_queue}");
    assert!(
        old_queue["queue"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["task"]["id"] != fx.task_a.to_string()),
        "previous reviewer must not see the reassigned task: {old_queue}"
    );
    let (is_error, old_claim) = call(
        &reviewer,
        "claim_review",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(is_error, "{old_claim}");
    assert_eq!(error_code(&old_claim), "review.not_eligible");

    let (is_error, queue) = call(&reviewer2, "get_review_queue", json!({})).await;
    assert!(!is_error, "{queue}");
    let entry = queue["queue"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["task"]["id"] == fx.task_a.to_string())
        .expect("reassigned task in reviewer-2 queue");
    let inspected: Vec<Value> = entry["latest_evidence"]
        .as_array()
        .unwrap()
        .iter()
        .map(|evidence| {
            json!({
                "id": evidence["id"],
                "checksum_sha256": evidence["checksum_sha256"],
            })
        })
        .collect();
    let (is_error, lease) = call(
        &reviewer2,
        "claim_review",
        json!({ "task_id": fx.task_a.to_string() }),
    )
    .await;
    assert!(!is_error, "{lease}");
    let _fencing = lease["fencing_token"].as_i64().unwrap();

    let (is_error, reviewed) = call(
        &reviewer2,
        "post_review",
        json!({
            "task_id": fx.task_a.to_string(),
            "approved": true,
            "feedback": "verified",
            "inspected_evidence": inspected
        }),
    )
    .await;
    assert!(!is_error, "{reviewed}");
    assert_eq!(reviewed["task"]["state"], "approved");
    assert_eq!(reviewed["task"]["merge_status"], "merged", "{reviewed}");
    assert_eq!(reviewed["merge"]["merged"], true, "{reviewed}");

    // 5. The dependent task unlocks after the merge.
    let (is_error, available) = call(
        &worker,
        "get_available_tasks",
        json!({ "project_id": fx.project_id.to_string() }),
    )
    .await;
    assert!(!is_error, "{available}");
    let available_ids: Vec<String> = available["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|task| task["id"].as_str().unwrap().to_string())
        .collect();
    assert!(
        available_ids.contains(&fx.task_b.to_string()),
        "dependent task b must unlock: {available}"
    );

    let (is_error, escalations) = call(&worker, "get_escalations", json!({})).await;
    assert!(!is_error, "{escalations}");
    assert!(
        escalations["escalations"].is_array(),
        "get_escalations shape: {escalations}"
    );

    worker.cancel().await.ok();
    reviewer.cancel().await.ok();
    reviewer2.cancel().await.ok();
    fx.manager.stop(&fx.hub).await.unwrap();
}

#[tokio::test]
async fn phase4_chat_and_memory_mcp_tools_respect_isolation_and_redaction() {
    use hierarchy_hub::actor::Actor;
    use hierarchy_hub::chat::{self, ConversationKind};

    let fx = setup().await;
    let worker = connect(&fx.url, &fx.worker_token).await;
    let worker2 = connect(&fx.url, &fx.worker2_token).await;
    let reviewer = connect(&fx.url, &fx.reviewer_token).await;

    let (is_error, registered) = call(&worker, "register_agent", json!({})).await;
    assert!(!is_error, "{registered}");
    let worker_agent_id = registered["id"].as_str().unwrap().to_string();
    let (is_error, registered2) = call(&worker2, "register_agent", json!({})).await;
    assert!(!is_error, "{registered2}");
    let worker2_agent_id = registered2["id"].as_str().unwrap().to_string();
    let (is_error, registered_reviewer) = call(&reviewer, "register_agent", json!({})).await;
    assert!(!is_error, "{registered_reviewer}");
    let reviewer_agent_id = registered_reviewer["id"].as_str().unwrap().to_string();

    let conversation = chat::create_conversation(
        &fx.hub,
        fx.project_id,
        ConversationKind::GroupChat,
        Some("Phase 4 group"),
        None,
        &Actor::human(),
    )
    .unwrap();
    let conversation_id = conversation.id.to_string();

    // Targeted message with a secret: stored redacted, mirrored to everyone,
    // but only the targeted agent and the sender see it in private context.
    let (is_error, sent) = call(
        &worker,
        "send_message",
        json!({
            "conversation_id": conversation_id,
            "target_agent_id": worker2_agent_id,
            "body": "Task note for worker-2 sk_test_aaaaaaaaaaaaaaaaaaaa"
        }),
    )
    .await;
    assert!(!is_error, "{sent}");
    assert_eq!(sent["message"]["target_agent_id"], worker2_agent_id);
    let stored_body = sent["message"]["body"].as_str().unwrap();
    assert!(!stored_body.contains("sk_test_"), "{stored_body}");
    assert!(stored_body.contains("Task note"), "{stored_body}");

    let (is_error, action) = call(
        &worker,
        "request_agent_action",
        json!({
            "conversation_id": conversation_id,
            "target_agent_id": worker2_agent_id,
            "body": "Please verify the fixture"
        }),
    )
    .await;
    assert!(!is_error, "{action}");
    assert_eq!(action["message"]["workflow"]["action_request"], true);

    // Human-visible transcript shows every message to any reader.
    let (is_error, visible) = call(
        &reviewer,
        "get_messages",
        json!({ "conversation_id": conversation_id, "limit": 10 }),
    )
    .await;
    assert!(!is_error, "{visible}");
    assert_eq!(visible["messages"].as_array().unwrap().len(), 2);

    // Private context: worker-2 sees both targeted messages; the reviewer sees neither.
    let worker2_agent = worker2_agent_id.parse().unwrap();
    let reviewer_agent = reviewer_agent_id.parse().unwrap();
    let worker_agent = worker_agent_id.parse().unwrap();
    let worker2_ctx = chat::build_agent_context(&fx.hub, conversation.id, worker2_agent).unwrap();
    assert_eq!(worker2_ctx.messages.len(), 2);
    let reviewer_ctx = chat::build_agent_context(&fx.hub, conversation.id, reviewer_agent).unwrap();
    assert!(
        reviewer_ctx.messages.is_empty(),
        "{:?}",
        reviewer_ctx.messages
    );
    let worker_ctx = chat::build_agent_context(&fx.hub, conversation.id, worker_agent).unwrap();
    assert_eq!(worker_ctx.messages.len(), 2, "sender sees own messages");

    // Shared memory: redacts PII/secrets, FTS search, upvotes.
    let (is_error, posted) = call(
        &worker,
        "post_memory",
        json!({
            "project_id": fx.project_id.to_string(),
            "scope": "project",
            "kind": "lesson",
            "title": "Lockfile trap sk_test_bbbbbbbbbbbbbbbbbbbb",
            "body": "Run bun install before build. Contact alice@example.com or 555-123-4567.",
            "tags": ["build", "gotcha"]
        }),
    )
    .await;
    assert!(!is_error, "{posted}");
    let entry = &posted["entry"];
    assert_eq!(entry["scope"], "project");
    assert!(!entry["title"].as_str().unwrap().contains("sk_test_"));
    assert!(
        !entry["body"]
            .as_str()
            .unwrap()
            .contains("alice@example.com")
    );
    assert!(!entry["body"].as_str().unwrap().contains("555-123-4567"));
    let memory_id = entry["id"].as_str().unwrap().to_string();

    let (is_error, found) = call(
        &reviewer,
        "query_memory",
        json!({
            "query": "lockfile",
            "project_id": fx.project_id.to_string(),
            "scope": "project",
            "kind": "lesson"
        }),
    )
    .await;
    assert!(!is_error, "{found}");
    let entries = found["entries"].as_array().unwrap();
    assert!(!entries.is_empty(), "FTS should find the lesson: {found}");
    assert_eq!(entries[0]["id"], memory_id);
    assert!(entries[0]["reuse_count"].as_i64().unwrap() >= 1);

    let (is_error, upvoted) =
        call(&worker2, "upvote_memory", json!({ "memory_id": memory_id })).await;
    assert!(!is_error, "{upvoted}");
    assert_eq!(upvoted["entry"]["upvotes"], 1);

    let (is_error, missing) = call(
        &worker,
        "post_memory",
        json!({
            "scope": "project",
            "kind": "lesson",
            "title": "No project",
            "body": "Must fail closed"
        }),
    )
    .await;
    assert!(is_error, "{missing}");
    assert_eq!(error_code(&missing), "input.invalid");

    worker.cancel().await.ok();
    worker2.cancel().await.ok();
    reviewer.cancel().await.ok();
    fx.manager.stop(&fx.hub).await.unwrap();
}

#[tokio::test]
async fn phase4_canvas_mcp_tools_enforce_roles_and_file_verification() {
    use hierarchy_hub::graph::GraphKind;
    use hierarchy_hub::graph::repo::{self, NewCanvasNode};

    let fx = setup().await;
    let worker = connect(&fx.url, &fx.worker_token).await;
    // reviewer_token in this fixture is issued with Tier::Leader.
    let leader = connect(&fx.url, &fx.reviewer_token).await;

    let (is_error, blueprints) = call(
        &worker,
        "canvas_upsert_nodes",
        json!({
            "project_id": fx.project_id.to_string(),
            "graph_kind": "blueprint",
            "nodes": [{ "label": "Nope", "zoom_level": 0 }]
        }),
    )
    .await;
    assert!(is_error, "worker must not edit blueprint: {blueprints}");
    assert_eq!(error_code(&blueprints), "state.forbidden");

    let (is_error, live) = call(
        &leader,
        "canvas_upsert_nodes",
        json!({
            "project_id": fx.project_id.to_string(),
            "graph_kind": "live",
            "nodes": [{ "label": "Core Module", "zoom_level": 1, "lane": "service", "node_type": "module" }]
        }),
    )
    .await;
    assert!(!is_error, "{live}");
    let module_id = live["nodes"][0]["node"]["id"].as_str().unwrap().to_string();

    let (is_error, fake) = call(
        &leader,
        "canvas_upsert_nodes",
        json!({
            "project_id": fx.project_id.to_string(),
            "graph_kind": "live",
            "nodes": [{ "label": "Fake", "zoom_level": 2, "node_type": "file", "path": "does/not/exist.rs" }]
        }),
    )
    .await;
    assert!(is_error, "{fake}");
    assert_eq!(error_code(&fake), "canvas.file_not_found");

    let now = fx.hub.clock().now_ms();
    let unmapped = fx
        .hub
        .db()
        .write(|tx| {
            repo::insert_canvas_node(
                tx,
                NewCanvasNode {
                    project_id: fx.project_id,
                    graph_kind: GraphKind::Live,
                    node_type: "file".into(),
                    label: "README.md".into(),
                    parent_id: None,
                    path: Some("README.md".into()),
                    plan_task_id: None,
                    status: Some("approved".into()),
                    metadata_json: None,
                    zoom_level: 2,
                    lane: None,
                    icon_library: None,
                    icon_name: None,
                    icon_palette: false,
                    pinned: false,
                    mapped_state: Some("unmapped".into()),
                    blueprint_node_id: None,
                    path_globs_json: None,
                    contract_kind: None,
                    agent_id: None,
                    phase_id: None,
                    updated_by: Some("system".into()),
                },
                now,
            )
        })
        .unwrap();

    let (is_error, pending) = call(
        &leader,
        "canvas_get_unmapped",
        json!({ "project_id": fx.project_id.to_string() }),
    )
    .await;
    assert!(!is_error, "{pending}");
    assert_eq!(pending["count"], 1);

    let (is_error, synced) = call(
        &leader,
        "canvas_sync_live_map",
        json!({
            "project_id": fx.project_id.to_string(),
            "batch": {
                "map_files": [{ "node_id": unmapped.id.to_string(), "parent_id": module_id }]
            }
        }),
    )
    .await;
    assert!(!is_error, "{synced}");
    assert_eq!(synced["unmapped"], 0);

    let (is_error, fake_batch) = call(
        &leader,
        "canvas_sync_live_map",
        json!({
            "project_id": fx.project_id.to_string(),
            "batch": { "nodes": [{ "label": "X", "zoom_level": 2, "path": "fake/file.rs" }] }
        }),
    )
    .await;
    assert!(is_error, "{fake_batch}");
    assert_eq!(error_code(&fake_batch), "canvas.file_not_found");

    let (is_error, icons) = call(
        &worker,
        "canvas_search_icons",
        json!({ "query": "postgres" }),
    )
    .await;
    assert!(!is_error, "{icons}");
    assert!(!icons["icons"].as_array().unwrap().is_empty());

    let (is_error, graph) = call(
        &leader,
        "canvas_get_graph",
        json!({ "project_id": fx.project_id.to_string(), "graph_kind": "live", "only_unmapped": true }),
    )
    .await;
    assert!(!is_error, "{graph}");
    assert_eq!(graph["nodes"].as_array().unwrap().len(), 0);

    let (is_error, drift) = call(
        &worker,
        "canvas_check_drift",
        json!({ "project_id": fx.project_id.to_string() }),
    )
    .await;
    assert!(!is_error, "{drift}");
    assert_eq!(drift["unmapped_count"], 0);

    let (is_error, proposed) = call(
        &worker,
        "canvas_propose_change_order",
        json!({
            "project_id": fx.project_id.to_string(),
            "rationale": "worker should not propose",
            "proposal": {}
        }),
    )
    .await;
    assert!(is_error, "{proposed}");
    assert_eq!(error_code(&proposed), "state.forbidden");
    let (is_error, proposed) = call(
        &leader,
        "canvas_propose_change_order",
        json!({
            "project_id": fx.project_id.to_string(),
            "rationale": "leader proposes",
            "proposal": {}
        }),
    )
    .await;
    assert!(!is_error, "{proposed}");
    assert_eq!(proposed["status"], "pending");

    let (is_error, traced) = call(
        &leader,
        "canvas_trace_path",
        json!({
            "project_id": fx.project_id.to_string(),
            "graph_kind": "live",
            "start_node_id": module_id,
            "direction": "downstream"
        }),
    )
    .await;
    assert!(!is_error, "{traced}");
    assert!(!traced["visited_node_ids"].as_array().unwrap().is_empty());

    worker.cancel().await.ok();
    leader.cancel().await.ok();
    fx.manager.stop(&fx.hub).await.unwrap();
}
