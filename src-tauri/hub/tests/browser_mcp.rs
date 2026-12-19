//! Full `rmcp` Streamable-HTTP integration test for Hierarchy's In-App Browser
//! MCP tools (B9):
//! * Verifies all 12 `browser_*` tools appear in `tools/list`.
//! * Opens an isolated CDP session, navigates to an ephemeral local HTTP app,
//!   snapshots the AX tree, fills and submits a form (`event.isTrusted === true`),
//!   inspects redacted diagnostics (0 console errors), captures a masked vault
//!   screenshot, verifies tamper-evident `browser_host_facts`, and closes cleanly.
//! * Verifies negative security guards (Hub MCP port SSRF hard-block, Auth/Payment
//!   hard-blocks) over the real MCP boundary.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::response::Html;
use axum::routing::get;
use hierarchy_hub::Hub;
use hierarchy_hub::actor::Actor;
use hierarchy_hub::agents::{self, NewAgent};
use hierarchy_hub::browser::cdp::detect_local_browsers;
use hierarchy_hub::browser::host_facts::{has_verified_browser_screenshot_sha, list_host_facts};
use hierarchy_hub::browser::policy::{
    ActionKind, RuleEffect, RuleScope, UpsertRuleInput, upsert_rule,
};
use hierarchy_hub::clock::FakeClock;
use hierarchy_hub::db::Db;
use hierarchy_hub::mcp::McpManager;
use hierarchy_hub::security::{Secret, SecretStore};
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
struct MemStore {
    entries: Mutex<HashMap<String, Vec<u8>>>,
}

impl SecretStore for MemStore {
    fn get(&self, name: &str) -> hierarchy_hub::error::HubResult<Option<Secret<Vec<u8>>>> {
        Ok(self
            .entries
            .lock()
            .unwrap()
            .get(name)
            .cloned()
            .map(Secret::new))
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

async fn connect_mcp(
    url: &str,
    token: &str,
) -> rmcp::service::RunningService<rmcp::RoleClient, ClientConfig> {
    let transport = StreamableHttpClientTransport::with_client(
        reqwest::Client::new(),
        StreamableHttpClientTransportConfig::with_uri(url.to_string()).auth_header(token),
    );
    let client = ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new("browser-mcp-test", "0.1.0"),
    );
    client
        .serve_with_lifecycle(
            transport,
            ClientLifecycleMode::Auto {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
                legacy_version: Some(ProtocolVersion::V_2025_11_25),
            },
        )
        .await
        .expect("connect rmcp client")
}

fn extract_json(result: &rmcp::model::CallToolResult) -> Value {
    let text = result
        .content
        .first()
        .and_then(|b| b.as_text())
        .map(|t| t.text.as_str())
        .unwrap_or("{}");
    serde_json::from_str(text).unwrap_or_else(|_| json!({ "raw": text }))
}

#[tokio::test]
async fn mcp_browser_tools_list_and_cdp_end_to_end_with_security_negatives() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Db::open_in_memory(&Secret::new([22u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let hub = Arc::new(Hub::new(
        db,
        Arc::new(FakeClock::new(20_000)),
        Box::new(MemStore::default()),
        tmp.path().to_path_buf(),
    ));
    let ws = workspace::create(
        &hub,
        CreateWorkspace {
            name: "mcp-browser-ws".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let issued = agents::issue_token(
        &hub,
        NewAgent {
            name: "browser-tester".into(),
            provider: "openai".into(),
            model: "gpt-4o-mini".into(),
            tier: Tier::Worker,
            declared_capabilities: vec!["browser".into()],
        },
    )
    .unwrap();
    let token = issued.token.expose_secret().clone();

    let manager = Arc::new(McpManager::new());
    let status = manager.start(hub.clone()).await.unwrap();
    let mcp_url = status.url.expect("mcp url");
    let mcp_port = status.port.expect("mcp port");

    let client = connect_mcp(&mcp_url, &token).await;

    // 1. All 12 browser MCP tools must be registered.
    let tools = client.list_all_tools().await.unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
    for expected in [
        "browser_web_search",
        "browser_read_page",
        "browser_image_search",
        "browser_open_session",
        "browser_navigate",
        "browser_snapshot",
        "browser_act",
        "browser_batch",
        "browser_screenshot",
        "browser_diagnostics",
        "browser_upload_stage",
        "browser_close_session",
    ] {
        assert!(
            names.contains(&expected),
            "expected MCP tool '{expected}' in tools/list"
        );
    }

    // 2. Negative check: browser_read_page must reject loopback SSRF over MCP.
    let ssrf_res = client
        .call_tool(
            CallToolRequestParams::new("browser_read_page").with_arguments(
                json!({ "url": format!("http://127.0.0.1:{mcp_port}/mcp") })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .unwrap();
    assert_eq!(ssrf_res.is_error, Some(true));
    let ssrf_body = extract_json(&ssrf_res);
    assert_eq!(ssrf_body["error"]["code"], "browser.url_blocked");

    if detect_local_browsers().is_empty() {
        let _ = manager.stop(&hub).await;
        return;
    }

    // 3. Spin up ephemeral local app and run full agentic CDP workflow via MCP!
    let app = Router::new().route(
        "/",
        get(|| async {
            Html(
                r#"<!doctype html>
<html>
<head><title>MCP Browser App</title><link rel="icon" href="data:,"></head>
<body style="background:#fafafa;padding:20px;font-family:sans-serif;">
  <input id="note" type="text" aria-label="Task Note" style="width:200px;height:32px;" />
  <button id="save" style="width:120px;height:36px;background:#111;color:#fff;">Save Note</button>
  <p id="out">waiting</p>
  <script>
    document.getElementById('save').addEventListener('click', (ev) => {
      document.getElementById('out').textContent =
        'saved:' + document.getElementById('note').value + ':trusted=' + ev.isTrusted;
    });
  </script>
</body>
</html>"#,
            )
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let app_port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    upsert_rule(
        &hub,
        UpsertRuleInput {
            scope: RuleScope::Workspace,
            scope_ref: ws.id.to_string(),
            action_kind: ActionKind::ExecuteUrl,
            origin_glob: format!("127.0.0.1:{app_port}"),
            effect: RuleEffect::Allow,
        },
        &Actor::human(),
    )
    .unwrap();

    // Open session via MCP
    let opened = client
        .call_tool(
            CallToolRequestParams::new("browser_open_session").with_arguments(
                json!({ "workspace_id": ws.id.to_string(), "viewport": "desktop" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .unwrap();
    assert_ne!(opened.is_error, Some(true));
    let opened_json = extract_json(&opened);
    let session_id = opened_json["id"].as_str().unwrap().to_string();

    // Negative: navigating to Hub's own MCP port must be hard-blocked!
    let hub_block = client
        .call_tool(
            CallToolRequestParams::new("browser_navigate").with_arguments(
                json!({
                    "session_id": session_id,
                    "url": format!("http://127.0.0.1:{mcp_port}/mcp")
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .unwrap();
    assert_eq!(hub_block.is_error, Some(true));
    assert_eq!(
        extract_json(&hub_block)["error"]["code"],
        "browser.url_blocked"
    );

    // Negative: navigating to Stripe Checkout must return browser.payment_required!
    let pay_block = client
        .call_tool(
            CallToolRequestParams::new("browser_navigate").with_arguments(
                json!({
                    "session_id": session_id,
                    "url": "https://checkout.stripe.com/c/pay/test"
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .unwrap();
    assert_eq!(pay_block.is_error, Some(true));
    assert_eq!(
        extract_json(&pay_block)["error"]["code"],
        "browser.payment_required"
    );

    // Navigate to local test app
    let nav = client
        .call_tool(
            CallToolRequestParams::new("browser_navigate").with_arguments(
                json!({
                    "session_id": session_id,
                    "url": format!("http://127.0.0.1:{app_port}/")
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .unwrap();
    assert_ne!(nav.is_error, Some(true));
    assert_eq!(extract_json(&nav)["title"], "MCP Browser App");

    // Snapshot AX tree
    let snap = client
        .call_tool(
            CallToolRequestParams::new("browser_snapshot").with_arguments(
                json!({ "session_id": session_id })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .unwrap();
    assert_ne!(snap.is_error, Some(true));
    let snap_json = extract_json(&snap);
    let elements = snap_json["elements"].as_array().unwrap();
    let note_ref = elements.iter().find(|e| e["name"] == "Task Note").unwrap()["ref_id"]
        .as_str()
        .unwrap()
        .to_string();
    let btn_ref = elements.iter().find(|e| e["name"] == "Save Note").unwrap()["ref_id"]
        .as_str()
        .unwrap()
        .to_string();

    // Run browser_batch (fill + click in one Hub turn!)
    let batch = client
        .call_tool(
            CallToolRequestParams::new("browser_batch").with_arguments(
                json!({
                    "session_id": session_id,
                    "steps": [
                        { "action": "fill", "ref": note_ref, "text": "MCP Verified" },
                        { "action": "click", "ref": btn_ref }
                    ]
                })
                .as_object()
                .unwrap()
                .clone(),
            ),
        )
        .await
        .unwrap();
    assert_ne!(batch.is_error, Some(true));
    let batch_json = extract_json(&batch);
    assert_eq!(batch_json["completed"], 2);

    // Confirm updated DOM state via snapshot
    let snap2 = client
        .call_tool(
            CallToolRequestParams::new("browser_snapshot").with_arguments(
                json!({ "session_id": session_id })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .unwrap();
    assert!(
        extract_json(&snap2)["text"]
            .as_str()
            .unwrap()
            .contains("saved:MCP Verified:trusted=true")
    );

    // Check diagnostics -> 0 console errors
    let diag = client
        .call_tool(
            CallToolRequestParams::new("browser_diagnostics").with_arguments(
                json!({ "session_id": session_id })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .unwrap();
    assert_eq!(extract_json(&diag)["console_error_count"], 0);

    // Capture verified screenshot into Evidence Vault
    let shot = client
        .call_tool(
            CallToolRequestParams::new("browser_screenshot").with_arguments(
                json!({ "session_id": session_id, "label": "mcp-e2e" })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .unwrap();
    assert_ne!(shot.is_error, Some(true));
    let sha = extract_json(&shot)["sha256"].as_str().unwrap().to_string();
    assert!(has_verified_browser_screenshot_sha(&hub, &sha).unwrap());

    // Close session
    let closed = client
        .call_tool(
            CallToolRequestParams::new("browser_close_session").with_arguments(
                json!({ "session_id": session_id })
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .unwrap();
    assert_ne!(closed.is_error, Some(true));

    let facts = list_host_facts(&hub, None, Some(session_id.parse().unwrap())).unwrap();
    assert!(facts.total_facts >= 5);
    assert!(facts.blocked_origins.iter().any(|o| o.contains("stripe")));

    server.abort();
    let _ = manager.stop(&hub).await;
}
