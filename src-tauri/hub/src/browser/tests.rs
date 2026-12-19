use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::Router;
use axum::response::Html;
use axum::routing::get;
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::json;

use crate::Hub;
use crate::actor::Actor;
use crate::clock::FakeClock;
use crate::db::Db;
use crate::error::codes;
use crate::evidence::vault;
use crate::ids::WorkspaceId;
use crate::project::{self, NewProject};
use crate::security::{MemoryStore, Secret};
use crate::workspace::{self, CreateWorkspace};

use super::actions::BrowserAction;
use super::cdp::detect_local_browsers;
use super::diagnostics::{
    DiagnosticsBuffer, DiagnosticsFilter, redact_console_text, redact_headers,
};
use super::host_facts::{
    RecordFactInput, has_verified_browser_screenshot_sha, list_host_facts, record_fact,
};
use super::manager::{OpenSessionInput, ScreenshotOptions, ViewportPreset};
use super::policy::{
    ActionKind, HardBlockKind, PolicyEvalContext, PolicyVerdict, RuleEffect, RuleScope,
    UpsertRuleInput, check_download_allowed, detect_captcha_signature, evaluate_url,
    redact_url_query, upsert_rule, validate_public_http_url,
};
use super::research::{extract_readable_article, parse_serp_html, unwrap_search_redirect};
use super::sandbox::{SessionSandbox, validate_single_segment_filename};
use super::snapshot::{
    ElementRect, SnapshotOptions, build_pruned_ax_elements, mask_and_annotate_png,
};

fn test_hub_in(dir: &tempfile::TempDir) -> Arc<Hub> {
    let db = Db::open_in_memory(&Secret::new([11u8; 32])).unwrap();
    db.migrate(0).unwrap();
    Arc::new(Hub::new(
        db,
        Arc::new(FakeClock::new(10_000)),
        Box::new(MemoryStore::new()),
        dir.path().to_path_buf(),
    ))
}

fn create_ws(hub: &Hub) -> WorkspaceId {
    workspace::create(
        hub,
        CreateWorkspace {
            name: "browser-ws".into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id
}

#[test]
fn ssrf_and_public_url_guard_blocks_private_ipv6_and_metadata() {
    assert!(validate_public_http_url("https://docs.rs/tokio").is_ok());
    assert!(validate_public_http_url("http://127.0.0.1:3000").is_err());
    assert!(validate_public_http_url("http://localhost:3000").is_err());
    assert!(validate_public_http_url("http://[::1]:3000").is_err());
    assert!(validate_public_http_url("http://[::ffff:127.0.0.1]/").is_err());
    assert!(validate_public_http_url("http://169.254.169.254/latest/meta-data/").is_err());
    assert!(validate_public_http_url("http://[fd00:ec2::254]/latest").is_err());
    assert!(validate_public_http_url("http://metadata.google.internal/").is_err());
    assert!(validate_public_http_url("http://10.0.0.5/admin").is_err());
    assert!(validate_public_http_url("http://192.168.1.1/").is_err());
    assert!(validate_public_http_url("file:///C:/Windows/win.ini").is_err());
    assert!(validate_public_http_url("javascript:alert(1)").is_err());
    assert!(validate_public_http_url("https://user:pass@example.com").is_err());
}

#[test]
fn policy_table_driven_hard_blocks_and_deny_overrides_allow() {
    let dir = tempfile::tempdir().unwrap();
    let hub = test_hub_in(&dir);
    let ws = create_ws(&hub);
    let human = Actor::human();

    // Allow all localhost:* and *.example.com at workspace scope
    upsert_rule(
        &hub,
        UpsertRuleInput {
            scope: RuleScope::Workspace,
            scope_ref: ws.to_string(),
            action_kind: ActionKind::ExecuteUrl,
            origin_glob: "localhost:*".into(),
            effect: RuleEffect::Allow,
        },
        &human,
    )
    .unwrap();
    upsert_rule(
        &hub,
        UpsertRuleInput {
            scope: RuleScope::Workspace,
            scope_ref: ws.to_string(),
            action_kind: ActionKind::ExecuteUrl,
            origin_glob: "*.example.com".into(),
            effect: RuleEffect::Allow,
        },
        &human,
    )
    .unwrap();
    // Global Deny on evil.example.com must override workspace Allow!
    upsert_rule(
        &hub,
        UpsertRuleInput {
            scope: RuleScope::Global,
            scope_ref: "global".into(),
            action_kind: ActionKind::ExecuteUrl,
            origin_glob: "evil.example.com".into(),
            effect: RuleEffect::Deny,
        },
        &human,
    )
    .unwrap();

    let ctx = PolicyEvalContext {
        workspace_id: Some(ws),
        project_id: None,
        session_id: None,
        task_id: None,
        action_kind: ActionKind::ExecuteUrl,
        hub_mcp_port: Some(43210),
    };

    // Hub MCP port is ALWAYS hard-blocked even when localhost:* is Allow!
    assert_eq!(
        evaluate_url(&hub, "http://127.0.0.1:43210/mcp", &ctx),
        PolicyVerdict::HardBlock(HardBlockKind::HubMcpPort(43210))
    );
    assert_eq!(
        evaluate_url(&hub, "http://localhost:43210/mcp", &ctx),
        PolicyVerdict::HardBlock(HardBlockKind::HubMcpPort(43210))
    );

    // Other localhost port allowed by localhost:* rule
    assert_eq!(
        evaluate_url(&hub, "http://localhost:3000/dashboard", &ctx),
        PolicyVerdict::Allow
    );

    // Deny overrides Allow
    assert!(matches!(
        evaluate_url(&hub, "https://evil.example.com/path", &ctx),
        PolicyVerdict::Deny { .. }
    ));
    assert_eq!(
        evaluate_url(&hub, "https://good.example.com/path", &ctx),
        PolicyVerdict::Allow
    );

    // Auth / Payment hard blocks
    assert!(matches!(
        evaluate_url(&hub, "https://accounts.google.com/signin", &ctx),
        PolicyVerdict::HardBlock(HardBlockKind::AuthRequired { .. })
    ));
    assert!(matches!(
        evaluate_url(&hub, "https://github.com/login", &ctx),
        PolicyVerdict::HardBlock(HardBlockKind::AuthRequired { .. })
    ));
    assert!(matches!(
        evaluate_url(&hub, "https://checkout.stripe.com/pay/cs_test", &ctx),
        PolicyVerdict::HardBlock(HardBlockKind::PaymentRequired { .. })
    ));

    // Unapproved public origin returns Ask
    assert!(matches!(
        evaluate_url(&hub, "https://unapproved.org/", &ctx),
        PolicyVerdict::Ask { .. }
    ));
}

#[test]
fn download_guard_blocks_executables_and_flags_blob_for_approval() {
    assert!(check_download_allowed("payload.exe", "https://example.com/a").is_err());
    assert!(check_download_allowed("diagram.svg", "https://example.com/a").is_err());
    assert!(check_download_allowed("index.html", "https://example.com/a").is_err());
    assert!(check_download_allowed("script.ps1", "https://example.com/a").is_err());
    assert!(!check_download_allowed("report.pdf", "https://example.com/report.pdf").unwrap());
    assert!(check_download_allowed("export.csv", "blob:https://example.com/123").unwrap());
    assert!(check_download_allowed("data.json", "data:application/json,{}").unwrap());
}

#[test]
fn captcha_detector_and_search_redirect_unwrapping_and_readability() {
    assert!(detect_captcha_signature("Just a moment...", "", &[]));
    assert!(detect_captcha_signature(
        "Login",
        "",
        &["cf-turnstile".into()]
    ));
    assert!(!detect_captcha_signature(
        "Hierarchy Docs",
        "Welcome to Hierarchy",
        &[]
    ));

    // DuckDuckGo /l/?uddg=
    assert_eq!(
        unwrap_search_redirect("//duckduckgo.com/l/?uddg=https%3A%2F%2Fdocs.rs%2Ftokio"),
        Some("https://docs.rs/tokio".into())
    );
    // DuckDuckGo redirect pointing to localhost must still be rejected!
    assert_eq!(
        unwrap_search_redirect("//duckduckgo.com/l/?uddg=http%3A%2F%2F127.0.0.1%3A3000"),
        None
    );

    // Bing base64url /ck/a?u=a1...
    use base64::Engine as _;
    let encoded =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("https://rust-lang.org/tools");
    assert_eq!(
        unwrap_search_redirect(&format!("https://www.bing.com/ck/a?u=a1{encoded}")),
        Some("https://rust-lang.org/tools".into())
    );

    // SERP HTML parser
    let ddg_html = r#"<a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.org%2Fguide">Example Guide</a>"#;
    let hits = parse_serp_html("duckduckgo", ddg_html, 5);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].url, "https://example.org/guide");

    // dom_smoothie readability extraction
    let html = r#"<html><head><title>Test Article</title></head><body><article><h1>Test Article</h1><p>This is a detailed article paragraph explaining how Hierarchy Hub validates agent work deterministically in Rust without calling external LLMs.</p><p>Second paragraph with plenty of readable content so readability scores it cleanly as the primary article body.</p></article></body></html>"#;
    let (title, _excerpt, content, truncated) =
        extract_readable_article(html, "https://example.org/article", 800).unwrap();
    assert_eq!(title, "Test Article");
    assert!(content.contains("Hierarchy Hub"));
    assert!(!truncated);
    let (_, _, _, was_truncated) =
        extract_readable_article(html, "https://example.org/article", 200).unwrap();
    assert!(was_truncated);
}

#[test]
fn diagnostics_redacts_headers_query_params_and_console_secrets() {
    let mut diag = DiagnosticsBuffer::default();
    diag.record_request(
        &json!({
            "requestId": "req-1",
            "type": "XHR",
            "request": {
                "method": "GET",
                "url": "https://api.example.com/v1/items?token=supersecret123&page=2",
                "headers": {
                    "Authorization": "Bearer sk-1234567890abcdef1234567890",
                    "Cookie": "sid=topsecret",
                    "X-Api-Key": "secret-key",
                    "Accept": "application/json"
                }
            }
        }),
        100,
    );
    diag.record_response(&json!({
        "requestId": "req-1",
        "response": {
            "status": 500,
            "headers": {
                "Set-Cookie": "sid=newsecret",
                "Content-Type": "application/json"
            }
        }
    }));
    diag.push_console(
        "error",
        "Failed with key sk-proj-1234567890abcdefghijklmnop",
        "console",
        101,
        false,
    );

    let snap = diag.snapshot(&DiagnosticsFilter::default());
    assert_eq!(snap.console_error_count, 1);
    assert_eq!(snap.failed_request_count, 1);
    assert!(!snap.network[0].url.contains("supersecret123"));
    assert!(snap.network[0].url.contains("page=2"));
    assert!(
        !snap.network[0]
            .request_headers
            .contains_key("Authorization")
    );
    assert!(!snap.network[0].request_headers.contains_key("Cookie"));
    assert!(!snap.network[0].request_headers.contains_key("X-Api-Key"));
    assert_eq!(
        snap.network[0]
            .request_headers
            .get("Accept")
            .map(String::as_str),
        Some("application/json")
    );
    assert!(!snap.network[0].response_headers.contains_key("Set-Cookie"));
    assert!(!snap.console[0].text.contains("sk-proj-1234567890"));
    assert_eq!(
        redact_headers(Some(&json!({"Authorization": "Bearer abc", "Host": "ok"}))).len(),
        1
    );
    assert!(!redact_console_text("Bearer abcdefghijklmnop").contains("abcdefghijklmnop"));
    assert!(redact_url_query("https://x.test/?jwt=secret").contains("REDACTED"));
}

#[test]
fn ax_tree_masks_sensitive_values_and_png_masks_sensitive_pixels_solid_black() {
    let nodes = vec![
        json!({
            "nodeId": "1",
            "ignored": false,
            "backendDOMNodeId": 10,
            "role": { "value": "textbox" },
            "name": { "value": "Password" },
            "value": { "value": "hunter2-secret" },
            "properties": [{ "name": "autocomplete", "value": { "value": "current-password" } }]
        }),
        json!({
            "nodeId": "2",
            "ignored": false,
            "backendDOMNodeId": 11,
            "role": { "value": "button" },
            "name": { "value": "Submit" }
        }),
    ];
    let elems = build_pruned_ax_elements(&nodes, None, 50);
    assert_eq!(elems.len(), 2);
    assert!(elems[0].sensitive);
    assert_eq!(elems[0].value.as_deref(), Some("[REDACTED]"));
    assert!(!elems[1].sensitive);

    // Create a bright white 300x300 PNG and mask rect (20,20,80,30) + draw SoM badge on element 2.
    let mut img = RgbaImage::from_pixel(300, 300, Rgba([255, 255, 255, 255]));
    img.put_pixel(50, 35, Rgba([200, 10, 10, 255]));
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut buf, ImageFormat::Png)
        .unwrap();

    let mut som_elems = elems.clone();
    som_elems[1].bounds = Some(ElementRect {
        x: 150.0,
        y: 120.0,
        width: 80.0,
        height: 30.0,
    });

    let masked = mask_and_annotate_png(
        &buf.into_inner(),
        &[ElementRect {
            x: 20.0,
            y: 20.0,
            width: 80.0,
            height: 30.0,
        }],
        &som_elems,
        true,
    )
    .unwrap();

    let decoded = image::load_from_memory(&masked).unwrap().to_rgba8();
    // Sensitive rect must be physically solid black!
    assert_eq!(*decoded.get_pixel(50, 35), Rgba([0, 0, 0, 255]));
    // Unmasked pixel outside rects remains white!
    assert_eq!(*decoded.get_pixel(5, 5), Rgba([255, 255, 255, 255]));
    // SoM outline pixel drawn at button top-left edge is non-white!
    assert_ne!(*decoded.get_pixel(150, 120), Rgba([255, 255, 255, 255]));
}

#[test]
fn sandbox_validates_single_segment_filenames_and_wipes_uploads() {
    let dir = tempfile::tempdir().unwrap();
    let sid = crate::ids::BrowserSessionId::new();
    let sb = SessionSandbox::for_session(dir.path(), sid).unwrap();

    assert!(validate_single_segment_filename("../secret.txt").is_err());
    assert!(validate_single_segment_filename("sub/file.txt").is_err());
    assert!(validate_single_segment_filename(r"C:\Windows\win.ini").is_err());
    assert!(validate_single_segment_filename("..").is_err());

    sb.stage_upload_bytes("fixture.txt", b"hello-upload")
        .unwrap();
    let resolved = sb.resolve_staged_upload("fixture.txt").unwrap();
    assert!(resolved.is_file());
    assert!(sb.resolve_staged_upload("../fixture.txt").is_err());

    let wiped = sb.wipe_uploads().unwrap();
    assert_eq!(wiped, 1);
    assert!(sb.resolve_staged_upload("fixture.txt").is_err());
}

#[tokio::test]
async fn real_cdp_e2e_trusted_actions_masking_takeover_and_vault_provenance() {
    if detect_local_browsers().is_empty() {
        // CI/headless host without Chrome/Edge installed; skip live CDP portion cleanly.
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let hub = test_hub_in(&dir);
    let ws = create_ws(&hub);
    let human = Actor::human();

    // Spin up ephemeral local HTTP test server (axum).
    let app = Router::new().route(
        "/",
        get(|| async {
            Html(
                r#"<!doctype html>
<html>
<head><title>Hierarchy CDP Fixture</title></head>
<body style="background:#f5f5f0;padding:24px;font-family:sans-serif;">
  <h1>Browser E2E Fixture</h1>
  <input id="pw" type="password" value="top-secret-password" aria-label="Password" style="display:block;width:220px;height:36px;margin-bottom:12px;" />
  <input id="name" type="text" aria-label="Display Name" style="display:block;width:220px;height:36px;margin-bottom:12px;" />
  <select id="tier" aria-label="Tier" style="display:block;width:220px;height:36px;margin-bottom:12px;">
    <option value="worker">Worker</option>
    <option value="leader">Leader</option>
  </select>
  <input id="upload" type="file" aria-label="Upload File" style="display:block;margin-bottom:12px;" />
  <button id="go" style="width:140px;height:40px;background:#16a34a;color:#fff;">Run Action</button>
  <div id="status">idle</div>
  <script>
    document.getElementById('go').addEventListener('click', function(ev) {
      const name = document.getElementById('name').value;
      const tier = document.getElementById('tier').value;
      const files = document.getElementById('upload').files.length;
      document.getElementById('status').textContent =
        'trusted=' + ev.isTrusted + '|name=' + name + '|tier=' + tier + '|files=' + files;
    });
  </script>
</body>
</html>"#,
            )
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    // Register a workspace allow rule for our ephemeral test port.
    upsert_rule(
        &hub,
        UpsertRuleInput {
            scope: RuleScope::Workspace,
            scope_ref: ws.to_string(),
            action_kind: ActionKind::ExecuteUrl,
            origin_glob: format!("127.0.0.1:{port}"),
            effect: RuleEffect::Allow,
        },
        &human,
    )
    .unwrap();

    let session = hub
        .browser()
        .sessions
        .open_session(
            &hub,
            OpenSessionInput {
                workspace_id: ws,
                project_id: None,
                task_id: None,
                attempt_id: None,
                agent_id: Some("agent-1".into()),
                viewport: Some(ViewportPreset::Desktop),
                attach_debug_port: None,
                binary_path: None,
            },
            &human,
        )
        .await
        .unwrap();
    let sid: crate::ids::BrowserSessionId = session.id.parse().unwrap();

    // Navigate to local fixture.
    let nav = hub
        .browser()
        .sessions
        .navigate(&hub, sid, &format!("http://127.0.0.1:{port}/"), false)
        .await
        .unwrap();
    assert_eq!(nav.title, "Hierarchy CDP Fixture");

    // Snapshot AX tree -> verify password value NEVER appears in snapshot text!
    let snap = hub
        .browser()
        .sessions
        .snapshot(&hub, sid, SnapshotOptions::default(), false)
        .await
        .unwrap();
    assert!(!snap.text.contains("top-secret-password"));
    assert!(!snap.sensitive_rects.is_empty());

    let name_ref = snap
        .elements
        .iter()
        .find(|e| e.name == "Display Name")
        .expect("Display Name textbox")
        .ref_id
        .clone();
    let tier_ref = snap
        .elements
        .iter()
        .find(|e| e.name == "Tier")
        .expect("Tier combobox")
        .ref_id
        .clone();
    let upload_ref = snap
        .elements
        .iter()
        .find(|e| e.name == "Upload File" || e.role == "button" && e.name.contains("Choose File"))
        .map(|e| e.ref_id.clone());
    let btn_ref = snap
        .elements
        .iter()
        .find(|e| e.role == "button" && e.name == "Run Action")
        .expect("Run Action button")
        .ref_id
        .clone();

    // Stage upload file and exercise trusted fill, select, upload, click!
    use base64::Engine as _;
    let staged = hub
        .browser()
        .sessions
        .stage_upload(
            sid,
            "sample.txt",
            &base64::engine::general_purpose::STANDARD.encode(b"fixture-body"),
        )
        .await
        .unwrap();
    assert_eq!(staged, "sample.txt");

    hub.browser()
        .sessions
        .act(
            &hub,
            sid,
            BrowserAction::Fill {
                element_ref: name_ref,
                text: "Ada".into(),
                clear_first: Some(true),
                press_enter: Some(false),
            },
            false,
        )
        .await
        .unwrap();

    hub.browser()
        .sessions
        .act(
            &hub,
            sid,
            BrowserAction::SelectOption {
                element_ref: tier_ref,
                value: Some("leader".into()),
                label: None,
            },
            false,
        )
        .await
        .unwrap();

    if let Some(uref) = upload_ref {
        let _ = hub
            .browser()
            .sessions
            .act(
                &hub,
                sid,
                BrowserAction::SetInputFiles {
                    element_ref: uref,
                    staged_filename: "sample.txt".into(),
                },
                false,
            )
            .await;
    }

    hub.browser()
        .sessions
        .act(
            &hub,
            sid,
            BrowserAction::Click {
                element_ref: Some(btn_ref.clone()),
                x: None,
                y: None,
                button: None,
                click_count: None,
            },
            false,
        )
        .await
        .unwrap();

    let after = hub
        .browser()
        .sessions
        .snapshot(&hub, sid, SnapshotOptions::default(), false)
        .await
        .unwrap();
    assert!(
        after.text.contains("trusted=true|name=Ada|tier=leader"),
        "expected trusted click result in snapshot, got:\n{}",
        after.text
    );

    // Screenshot directly into encrypted Evidence Vault + verify masked password pixels & SHA-256!
    let receipt = hub
        .browser()
        .sessions
        .screenshot(
            &hub,
            sid,
            ScreenshotOptions {
                full_page: false,
                label: Some("e2e-check".into()),
                include_som: false,
                attach_to_task_id: None,
                fencing_token: None,
            },
            &human,
        )
        .await
        .unwrap();
    assert!(has_verified_browser_screenshot_sha(&hub, &receipt.sha256).unwrap());
    assert!(!has_verified_browser_screenshot_sha(&hub, &"0".repeat(64)).unwrap());

    let decrypted = vault::get(&hub, &receipt.sha256).unwrap();
    let img = image::load_from_memory(&decrypted).unwrap().to_rgba8();
    let pw_rect = snap.sensitive_rects[0];
    let sample_x = (pw_rect.x + pw_rect.width / 2.0) as u32;
    let sample_y = (pw_rect.y + pw_rect.height / 2.0) as u32;
    assert_eq!(
        *img.get_pixel(sample_x, sample_y),
        Rgba([0, 0, 0, 255]),
        "password input pixels must be masked solid black in vault screenshot"
    );

    // Take Over lock must block agent act until released!
    hub.browser()
        .sessions
        .set_takeover(&hub, sid, true)
        .await
        .unwrap();
    let blocked = hub
        .browser()
        .sessions
        .act(
            &hub,
            sid,
            BrowserAction::Click {
                element_ref: Some(btn_ref),
                x: None,
                y: None,
                button: None,
                click_count: None,
            },
            false,
        )
        .await
        .unwrap_err();
    assert_eq!(blocked.code(), codes::BROWSER_HUMAN_TAKEOVER_ACTIVE);
    hub.browser()
        .sessions
        .set_takeover(&hub, sid, false)
        .await
        .unwrap();

    // Host facts recorded for navigation + actions + screenshot.
    let facts = list_host_facts(&hub, None, Some(sid)).unwrap();
    assert!(facts.total_facts >= 3);
    assert!(facts.verified_screenshot_shas.contains(&receipt.sha256));

    // Close session and clean up.
    hub.browser()
        .sessions
        .close_session(&hub, sid, &human)
        .await
        .unwrap();
    server.abort();

    // Verify project dev_ports helpers round-trip cleanly too.
    let repo_dir = tempfile::tempdir().unwrap();
    let _ = std::process::Command::new("git")
        .arg("-C")
        .arg(repo_dir.path())
        .args(["init", "-q", "-b", "main"])
        .status();
    let proj = project::create(
        &hub,
        NewProject {
            workspace_id: ws,
            name: "DevPortProj".into(),
            repo_path: repo_dir.path().to_string_lossy().into_owned(),
            base_branch: None,
        },
    )
    .unwrap();
    let ports = project::set_dev_ports(&hub, proj.id, vec![3000, 5173, 3000], &human).unwrap();
    assert_eq!(ports, vec![3000, 5173]);
    assert_eq!(
        project::get_dev_ports(&hub, proj.id).unwrap(),
        vec![3000, 5173]
    );

    // Check that unused HashSet / HashMap imports stay clean in tests.
    let _ = (HashMap::<String, String>::new(), HashSet::<String>::new());
}

#[test]
fn hook_rule_require_clean_browser_check_blocks_on_errors_and_passes_when_clean() {
    let dir = tempfile::tempdir().unwrap();
    let hub = test_hub_in(&dir);
    let ws = create_ws(&hub);

    // Seed a task directly so we can insert browser_host_facts against it.
    let proj_id = crate::ids::ProjectId::new();
    let plan_id = crate::ids::PlanVersionId::new();
    let stage_id = crate::ids::StageId::new();
    let phase_id = crate::ids::PhaseId::new();
    let task_id = crate::ids::TaskId::new();
    let sid = crate::ids::BrowserSessionId::new();

    hub.db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO projects (id, workspace_id, name, slug, status, created_at, updated_at)
                 VALUES (?1, ?2, 'p', 'p', 'active', 0, 0)",
                rusqlite::params![proj_id.to_string(), ws.to_string()],
            )?;
            tx.execute(
                "INSERT INTO plan_versions (id, project_id, version, spec_hash, created_at) VALUES (?1, ?2, 1, 'h', 0)",
                rusqlite::params![plan_id.to_string(), proj_id.to_string()],
            )?;
            tx.execute(
                "INSERT INTO stages (id, plan_version_id, ordinal, name) VALUES (?1, ?2, 1, 's')",
                rusqlite::params![stage_id.to_string(), plan_id.to_string()],
            )?;
            tx.execute(
                "INSERT INTO phases (id, stage_id, ordinal, name) VALUES (?1, ?2, 1, 'ph')",
                rusqlite::params![phase_id.to_string(), stage_id.to_string()],
            )?;
            tx.execute(
                "INSERT INTO tasks (id, phase_id, ordinal, title, min_tier, created_at, updated_at)
                 VALUES (?1, ?2, 1, 't', 'worker', 0, 0)",
                rusqlite::params![task_id.to_string(), phase_id.to_string()],
            )?;
            tx.execute(
                "INSERT INTO browser_sessions (id, workspace_id, project_id, task_id, engine, status, created_at, last_active_at)
                 VALUES (?1, ?2, ?3, ?4, 'cdp_chromium', 'idle', 0, 0)",
                rusqlite::params![sid.to_string(), ws.to_string(), proj_id.to_string(), task_id.to_string()],
            )?;
            Ok(())
        })
        .unwrap();

    // Register a global require_clean_browser_check hook.
    crate::hooks::create_hook(
        &hub,
        crate::hooks::HookInput {
            scope: crate::hooks::HookScope::Global,
            scope_ref: None,
            boundary: crate::hooks::HookBoundary::BeforeComplete,
            rule_type: crate::hooks::RuleType::RequireCleanBrowserCheck,
            params: json!({ "max_console_errors": 0, "max_failed_requests": 0, "require_session": true }),
            action: crate::hooks::HookAction::Block,
            severity: crate::hooks::HookSeverity::Critical,
        },
        &Actor::human(),
    )
    .unwrap();

    let task = hub
        .db()
        .read(|c| crate::task::repo::get(c, task_id))
        .unwrap()
        .unwrap();
    // Before any browser fact -> blocked!
    let report = crate::hooks::evaluate_hooks(
        &hub,
        &crate::hooks::EvaluationInput {
            task: &task,
            attempt_id: None,
            boundary: crate::hooks::HookBoundary::BeforeComplete,
            diff: None,
            evidence: &[],
        },
        true,
    )
    .unwrap();
    assert!(report.blocked);

    // Record a clean navigation fact -> passes!
    record_fact(
        &hub,
        RecordFactInput {
            session_id: sid,
            task_id: Some(task_id),
            attempt_id: None,
            step_index: 0,
            event_kind: "navigation",
            origin: Some("http://localhost:3000".into()),
            url: Some("http://localhost:3000/".into()),
            status_code: Some(200),
            block_reason: None,
            vault_artifact_id: None,
            vault_sha256: None,
            console_error_delta: 0,
            failed_request_delta: 0,
            details: json!({}),
        },
    )
    .unwrap();

    let clean_report = crate::hooks::evaluate_hooks(
        &hub,
        &crate::hooks::EvaluationInput {
            task: &task,
            attempt_id: None,
            boundary: crate::hooks::HookBoundary::BeforeComplete,
            diff: None,
            evidence: &[],
        },
        true,
    )
    .unwrap();
    assert!(!clean_report.blocked);

    // Record a console error delta -> blocked again!
    record_fact(
        &hub,
        RecordFactInput {
            session_id: sid,
            task_id: Some(task_id),
            attempt_id: None,
            step_index: 1,
            event_kind: "action",
            origin: Some("http://localhost:3000".into()),
            url: Some("http://localhost:3000/".into()),
            status_code: None,
            block_reason: None,
            vault_artifact_id: None,
            vault_sha256: None,
            console_error_delta: 2,
            failed_request_delta: 0,
            details: json!({}),
        },
    )
    .unwrap();

    let dirty_report = crate::hooks::evaluate_hooks(
        &hub,
        &crate::hooks::EvaluationInput {
            task: &task,
            attempt_id: None,
            boundary: crate::hooks::HookBoundary::BeforeComplete,
            diff: None,
            evidence: &[],
        },
        true,
    )
    .unwrap();
    assert!(dirty_report.blocked);
}
