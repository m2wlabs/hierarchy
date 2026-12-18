//! Provider subsystem integration tests: mock HTTP servers for all four wire
//! protocols, OAuth/Device/OpenRouter/DPoP flows, single-flight refresh, CLI
//! import, fallback and circuit breaker, local-only guard, budget gate, model
//! discovery with price updates, and secret-leak checks.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};
use serde_json::{Value, json};
use url::Url;

use super::auth::{self, RefreshConfig, RefreshStyle, StoredCredential};
use super::catalog::{OAuthConfig, OAuthFlow};
use super::dpop;
use super::models;
use super::router::{self, RouteContext};
use super::service::{self, CustomProviderInput, ManualModelInput, TierRouteEntry};
use super::transport::{ChatMessage, ModelRequest, ModelStreamEvent};
use super::{RouteScope, TierRole};
use crate::Hub;
use crate::clock::{Clock, FakeClock};
use crate::cost::{
    self,
    guard::{self, Budget, BudgetScope, OverLimitAction},
};
use crate::db::Db;
use crate::project::{self, NewProject};
use crate::security::chunked;
use crate::security::{MemoryStore, Secret};
use crate::settings::{self, Scope};
use crate::workspace::{self, CreateWorkspace};

struct MockServer {
    base: String,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

fn assert_no_secret_patterns(label: &str, text: &str) {
    for pattern in [
        r"sk-[A-Za-z0-9_-]{8,}",
        r"Bearer\s+[A-Za-z0-9._-]{8,}",
        r"refresh[-_][A-Za-z0-9_-]{8,}",
    ] {
        let re = regex::Regex::new(pattern).unwrap();
        assert!(
            !re.is_match(text),
            "{label} matched secret pattern {pattern}"
        );
    }
}

async fn serve(router: Router) -> MockServer {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    MockServer {
        base: format!("http://{addr}"),
        handle,
    }
}

#[derive(Default)]
struct Capture {
    calls: AtomicUsize,
    headers: Mutex<Vec<(String, String)>>,
    body: Mutex<String>,
    paths: Mutex<Vec<String>>,
}

impl Capture {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn record(&self, method: &str, path: &str, headers: &HeaderMap, body: &str) {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.paths.lock().unwrap().push(format!("{method} {path}"));
        let mut stored = self.headers.lock().unwrap();
        stored.clear();
        for (name, value) in headers {
            stored.push((
                name.as_str().to_ascii_lowercase(),
                value.to_str().unwrap_or_default().to_string(),
            ));
        }
        *self.body.lock().unwrap() = body.to_string();
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .lock()
            .unwrap()
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    }

    fn body_json(&self) -> Value {
        serde_json::from_str(&self.body.lock().unwrap()).unwrap_or(Value::Null)
    }

    fn body_text(&self) -> String {
        self.body.lock().unwrap().clone()
    }
}

fn json_response(status: u16, value: Value) -> Response {
    Response::builder()
        .status(StatusCode::from_u16(status).unwrap())
        .header("content-type", "application/json")
        .body(Body::from(value.to_string()))
        .unwrap()
}

fn sse_text(text: &str) -> Response {
    Response::builder()
        .status(200)
        .header("content-type", "text/event-stream")
        .body(Body::from(text.to_string()))
        .unwrap()
}

fn sse_data(frames: &[&str]) -> Response {
    let mut body = String::new();
    for frame in frames {
        body.push_str("data: ");
        body.push_str(frame);
        body.push_str("\n\n");
    }
    sse_text(&body)
}

fn post_recording(
    capture: Arc<Capture>,
    path: &'static str,
    respond: impl Fn() -> Response + Send + Sync + 'static,
) -> Router {
    let respond = Arc::new(respond);
    Router::new().route(
        path,
        post(move |headers: HeaderMap, body: String| {
            let capture = capture.clone();
            let respond = respond.clone();
            async move {
                capture.record("POST", path, &headers, &body);
                respond()
            }
        }),
    )
}

fn get_recording(
    capture: Arc<Capture>,
    path: &'static str,
    respond: impl Fn() -> Response + Send + Sync + 'static,
    capture_path: bool,
) -> Router {
    let respond = Arc::new(respond);
    Router::new().route(
        path,
        get(move |headers: HeaderMap| {
            let capture = capture.clone();
            let respond = respond.clone();
            async move {
                if capture_path {
                    capture.record("GET", path, &headers, "");
                }
                respond()
            }
        }),
    )
}

struct TestEnv {
    hub: Arc<Hub>,
    clock: Arc<FakeClock>,
    _dir: tempfile::TempDir,
}

fn test_hub() -> TestEnv {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open_in_memory(&Secret::new([55u8; 32])).unwrap();
    db.migrate(0).unwrap();
    let clock = Arc::new(FakeClock::new(1_000_000));
    let hub = Arc::new(Hub::new(
        db,
        clock.clone(),
        Box::new(MemoryStore::new()),
        dir.path().to_path_buf(),
    ));
    TestEnv {
        hub,
        clock,
        _dir: dir,
    }
}

fn create_workspace(hub: &Hub) -> crate::ids::WorkspaceId {
    workspace::create(
        hub,
        CreateWorkspace {
            name: "Provider Test WS".into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id
}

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

fn create_project(
    hub: &Hub,
    workspace_id: crate::ids::WorkspaceId,
) -> (crate::ids::ProjectId, tempfile::TempDir) {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]);
    git(
        repo.path(),
        &[
            "-c",
            "user.email=t@example.test",
            "-c",
            "user.name=Test",
            "commit",
            "--allow-empty",
            "-q",
            "-m",
            "init",
        ],
    );
    let project = project::create(
        hub,
        NewProject {
            workspace_id,
            name: format!("Provider Project {}", uuid::Uuid::now_v7().simple()),
            repo_path: repo.path().to_string_lossy().into_owned(),
            base_branch: None,
        },
    )
    .unwrap();
    (project.id, repo)
}

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap()
}

fn add_custom(
    hub: &Hub,
    workspace_id: crate::ids::WorkspaceId,
    base_url: String,
    protocol: &str,
    requires_key: bool,
    models: Vec<ManualModelInput>,
) -> String {
    service::custom_upsert(
        hub,
        workspace_id,
        CustomProviderInput {
            id: None,
            display_name: format!("Custom {protocol} {base_url}"),
            protocol: protocol.into(),
            base_url,
            requires_key,
            api_key: None,
            headers: BTreeMap::new(),
            models,
        },
    )
    .unwrap()
    .id
}

fn route_chain(
    hub: &Hub,
    _workspace_id: crate::ids::WorkspaceId,
    scope: RouteScope,
    scope_ref: &str,
    role: TierRole,
    entries: &[(&str, &str)],
) {
    service::tier_route_set(
        hub,
        scope,
        scope_ref,
        role,
        entries
            .iter()
            .map(|(provider_id, model_id)| TierRouteEntry {
                provider_id: (*provider_id).to_string(),
                model_id: (*model_id).to_string(),
                reasoning_effort: None,
                context_override: None,
                allow_cross_provider: true,
            })
            .collect(),
    )
    .unwrap();
}

fn chat_request(model: &str) -> ModelRequest {
    ModelRequest {
        model: model.to_string(),
        system: Some("You are helpful.".into()),
        messages: vec![ChatMessage {
            role: "user".into(),
            content: "Hello".into(),
        }],
        max_output_tokens: Some(256),
        ..Default::default()
    }
}

async fn run_chat(
    hub: &Arc<Hub>,
    ctx: RouteContext,
    request: ModelRequest,
) -> (
    crate::error::HubResult<router::CompletionOutcome>,
    Vec<ModelStreamEvent>,
) {
    let client = http_client();
    let mut events = Vec::new();
    let mut sink = |event: ModelStreamEvent| events.push(event);
    let result = router::stream_completion(hub.clone(), &client, ctx, request, &mut sink).await;
    (result, events)
}

fn drain_events(
    hub: &Hub,
    rx: &mut tokio::sync::broadcast::Receiver<crate::events::HubEvent>,
) -> Vec<crate::events::HubEvent> {
    let _ = hub;
    let mut out = Vec::new();
    while let Ok(event) = rx.try_recv() {
        out.push(event);
    }
    out
}

#[tokio::test]
async fn openai_chat_transport_streams_text_tool_thinking_and_usage() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let cap = Capture::new();
    let router = post_recording(cap.clone(), "/chat/completions", || {
        sse_data(&[
            r#"{"choices":[{"delta":{"reasoning_content":"think"}}]}"#,
            r#"{"choices":[{"delta":{"content":"Hel"}}]}"#,
            r#"{"choices":[{"delta":{"content":"lo"},"finish_reason":"stop"}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_9","function":{"name":"lookup","arguments":"{\"q\":1}"}}]}}]}"#,
            r#"{"usage":{"prompt_tokens":100,"completion_tokens":20,"prompt_tokens_details":{"cached_tokens":10},"completion_tokens_details":{"reasoning_tokens":5},"cost":0.001234}}"#,
            "[DONE]",
        ])
    });
    let server = serve(router).await;
    let provider = add_custom(
        &env.hub,
        ws,
        server.base.clone(),
        "openai-chat",
        true,
        vec![],
    );
    service::set_api_key(&env.hub, ws, &provider, "sk-chat-test-key", None).unwrap();
    route_chain(
        &env.hub,
        ws,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Leader,
        &[(&provider, "gpt-4o-mini")],
    );

    let ctx = RouteContext::new(ws, TierRole::Leader);
    let (result, events) = run_chat(&env.hub, ctx, chat_request("gpt-4o-mini")).await;
    let outcome = result.expect("chat stream should succeed");
    assert_eq!(outcome.provider_id, provider);
    assert_eq!(outcome.cost_micro_usd, 1234);
    assert_eq!(outcome.usage.input_tokens, 90);
    assert_eq!(outcome.usage.cached_tokens, 10);
    assert_eq!(outcome.usage.output_tokens, 20);
    assert_eq!(outcome.usage.thinking_tokens, 5);
    let text: String = events
        .iter()
        .filter_map(|e| match e {
            ModelStreamEvent::TextDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text, "Hello");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::ThinkingDelta { text } if text == "think"))
    );
    assert!(events.iter().any(|e| matches!(
        e,
        ModelStreamEvent::ToolCallDelta { index: 0, id: Some(id), name: Some(name), arguments: Some(args) }
        if id == "call_9" && name == "lookup" && args == "{\"q\":1}"
    )));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::Done { stop_reason: Some(r) } if r == "stop"))
    );

    assert_eq!(
        cap.header("authorization").as_deref(),
        Some("Bearer sk-chat-test-key")
    );
    let body = cap.body_json();
    assert_eq!(body["stream"], json!(true));
    assert_eq!(body["stream_options"]["include_usage"], json!(true));
    assert_eq!(body["model"], json!("gpt-4o-mini"));
    assert_eq!(body["messages"][0]["role"], json!("system"));
    assert_eq!(body["max_tokens"], json!(256));
}

#[tokio::test]
async fn openai_responses_transport_streams_events() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let cap = Capture::new();
    let router = post_recording(cap.clone(), "/resp/responses", || {
        sse_text(
            "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"Hi\"}\n\n\
             event: response.reasoning_summary_text.delta\ndata: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"hmm\"}\n\n\
             event: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":1,\"item\":{\"type\":\"function_call\",\"call_id\":\"call_1\",\"name\":\"lookup\",\"arguments\":\"\"}}\n\n\
             event: response.function_call_arguments.delta\ndata: {\"type\":\"response.function_call_arguments.delta\",\"output_index\":1,\"delta\":\"{\\\"a\\\":1}\"}\n\n\
             event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":50,\"output_tokens\":8,\"input_tokens_details\":{\"cached_tokens\":5},\"output_tokens_details\":{\"reasoning_tokens\":2}}}}\n\n",
        )
    });
    let server = serve(router).await;
    let provider = add_custom(
        &env.hub,
        ws,
        format!("{}/resp", server.base),
        "openai-responses",
        true,
        vec![],
    );
    service::set_api_key(&env.hub, ws, &provider, "sk-resp-test-key", None).unwrap();
    route_chain(
        &env.hub,
        ws,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Leader,
        &[(&provider, "gpt-4o")],
    );

    let mut request = chat_request("gpt-4o");
    request.previous_response_id = Some("resp_prev".into());
    request.prompt_cache_key = Some("cache-key-1".into());
    request.reasoning_effort = Some("high".into());
    let ctx = RouteContext::new(ws, TierRole::Leader);
    let (result, events) = run_chat(&env.hub, ctx, request).await;
    let outcome = result.expect("responses stream should succeed");
    assert_eq!(outcome.usage.input_tokens, 45);
    assert_eq!(outcome.usage.cached_tokens, 5);
    assert_eq!(outcome.usage.output_tokens, 8);
    assert_eq!(outcome.usage.thinking_tokens, 2);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::TextDelta { text } if text == "Hi"))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::ThinkingDelta { text } if text == "hmm"))
    );
    assert!(events.iter().any(|e| matches!(
        e,
        ModelStreamEvent::ToolCallDelta { id: Some(id), name: Some(name), .. } if id == "call_1" && name == "lookup"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        ModelStreamEvent::ToolCallDelta { arguments: Some(args), .. } if args == "{\"a\":1}"
    )));
    assert!(
        events.iter().any(
            |e| matches!(e, ModelStreamEvent::Done { stop_reason: Some(r) } if r == "completed")
        )
    );

    assert_eq!(
        cap.header("authorization").as_deref(),
        Some("Bearer sk-resp-test-key")
    );
    let body = cap.body_json();
    assert_eq!(body["stream"], json!(true));
    assert_eq!(body["previous_response_id"], json!("resp_prev"));
    assert_eq!(body["prompt_cache_key"], json!("cache-key-1"));
    assert_eq!(body["reasoning"]["effort"], json!("high"));
    assert_eq!(body["input"][0]["role"], json!("system"));
}

#[tokio::test]
async fn anthropic_transport_streams_thinking_tool_and_cache_usage() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let cap = Capture::new();
    let router = post_recording(cap.clone(), "/anthropic/messages", || {
        sse_text(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":30,\"cache_read_input_tokens\":10,\"cache_creation_input_tokens\":2}}}\n\n\
             event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"ponder\"}}\n\n\
             event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig-1\"}}\n\n\
             event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu_1\",\"name\":\"fetch\",\"input\":\"\"}}\n\n\
             event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"x\\\":2}\"}}\n\n\
             event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Done\"}}\n\n\
             event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":12}}\n\n\
             event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        )
    });
    let server = serve(router).await;
    let provider = add_custom(
        &env.hub,
        ws,
        format!("{}/anthropic", server.base),
        "anthropic-messages",
        true,
        vec![],
    );
    service::set_api_key(&env.hub, ws, &provider, "sk-ant-test-key", None).unwrap();
    route_chain(
        &env.hub,
        ws,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Leader,
        &[(&provider, "claude-sonnet-4")],
    );

    let mut request = chat_request("claude-sonnet-4");
    request.reasoning_effort = Some("medium".into());
    let ctx = RouteContext::new(ws, TierRole::Leader);
    let (result, events) = run_chat(&env.hub, ctx, request).await;
    let outcome = result.expect("anthropic stream should succeed");
    assert_eq!(outcome.usage.input_tokens, 30);
    assert_eq!(outcome.usage.cached_tokens, 10);
    assert_eq!(outcome.usage.cache_write_tokens, 2);
    assert_eq!(outcome.usage.output_tokens, 12);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::ThinkingDelta { text } if text == "ponder"))
    );
    assert!(events.iter().any(
        |e| matches!(e, ModelStreamEvent::ThoughtSignature { signature } if signature == "sig-1")
    ));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::TextDelta { text } if text == "Done"))
    );
    assert!(events.iter().any(|e| matches!(
        e,
        ModelStreamEvent::ToolCallDelta { index: 1, id: Some(id), name: Some(name), .. } if id == "tu_1" && name == "fetch"
    )));
    assert!(
        events.iter().any(
            |e| matches!(e, ModelStreamEvent::Done { stop_reason: Some(r) } if r == "end_turn")
        )
    );

    assert_eq!(cap.header("x-api-key").as_deref(), Some("sk-ant-test-key"));
    assert_eq!(
        cap.header("anthropic-version").as_deref(),
        Some("2023-06-01")
    );
    let body = cap.body_json();
    assert_eq!(body["stream"], json!(true));
    assert!(body["max_tokens"].as_i64().unwrap() > 4096);
    assert_eq!(body["thinking"]["type"], json!("enabled"));
    assert_eq!(body["thinking"]["budget_tokens"], json!(4096));
    assert_eq!(
        body["system"][0]["cache_control"]["type"],
        json!("ephemeral")
    );
}

#[tokio::test]
async fn gemini_transport_streams_thought_signature_and_usage() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let cap = Capture::new();
    let router = post_recording(
        cap.clone(),
        "/gemini/models/gemini-2.5-flash:streamGenerateContent",
        || {
            sse_data(&[
                r#"{"candidates":[{"content":{"parts":[{"text":"reason","thought":true},{"text":"Answer","thoughtSignature":"gsig-1"}]}}],"usageMetadata":{"promptTokenCount":20,"candidatesTokenCount":6,"cachedContentTokenCount":4,"thoughtsTokenCount":3}}"#,
                r#"{"candidates":[{"content":{"parts":[{"functionCall":{"name":"run","args":{"k":1}}}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":20,"candidatesTokenCount":6,"cachedContentTokenCount":4,"thoughtsTokenCount":3}}"#,
            ])
        },
    );
    let server = serve(router).await;
    let provider = add_custom(
        &env.hub,
        ws,
        format!("{}/gemini", server.base),
        "gemini-interactions",
        true,
        vec![],
    );
    service::set_api_key(&env.hub, ws, &provider, "gm-test-key", None).unwrap();
    route_chain(
        &env.hub,
        ws,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Leader,
        &[(&provider, "gemini-2.5-flash")],
    );

    let mut request = chat_request("gemini-2.5-flash");
    request.reasoning_effort = Some("low".into());
    let ctx = RouteContext::new(ws, TierRole::Leader);
    let (result, events) = run_chat(&env.hub, ctx, request).await;
    let outcome = result.expect("gemini stream should succeed");
    assert_eq!(outcome.usage.input_tokens, 16);
    assert_eq!(outcome.usage.cached_tokens, 4);
    assert_eq!(outcome.usage.output_tokens, 6);
    assert_eq!(outcome.usage.thinking_tokens, 3);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::ThinkingDelta { text } if text == "reason"))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::TextDelta { text } if text == "Answer"))
    );
    assert!(events.iter().any(
        |e| matches!(e, ModelStreamEvent::ThoughtSignature { signature } if signature == "gsig-1")
    ));
    assert!(events.iter().any(|e| matches!(
        e,
        ModelStreamEvent::ToolCallDelta { name: Some(name), arguments: Some(args), .. } if name == "run" && args == "{\"k\":1}"
    )));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::Done { stop_reason: Some(r) } if r == "STOP"))
    );

    assert_eq!(cap.header("x-goog-api-key").as_deref(), Some("gm-test-key"));
    let body = cap.body_json();
    assert_eq!(
        body["generationConfig"]["thinkingConfig"]["includeThoughts"],
        json!(true)
    );
    assert_eq!(
        body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
        json!(1024)
    );
    assert_eq!(
        body["systemInstruction"]["parts"][0]["text"],
        json!("You are helpful.")
    );
}

#[tokio::test]
async fn fallback_on_429_and_5xx_emits_event() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let cap_a = Capture::new();
    let cap_b = Capture::new();
    let cap_c = Capture::new();
    let router = Router::new()
        .merge(post_recording(cap_a.clone(), "/a/chat/completions", || {
            json_response(429, json!({ "error": { "message": "rate limit" } }))
        }))
        .merge(post_recording(cap_b.clone(), "/b/chat/completions", || {
            sse_data(&[
                r#"{"choices":[{"delta":{"content":"from B"},"finish_reason":"stop"}]}"#,
                "[DONE]",
            ])
        }))
        .merge(post_recording(cap_c.clone(), "/c/chat/completions", || {
            json_response(500, json!({ "error": { "message": "server exploded" } }))
        }));
    let server = serve(router).await;
    let provider_a = add_custom(
        &env.hub,
        ws,
        format!("{}/a", server.base),
        "openai-chat",
        true,
        vec![],
    );
    let provider_b = add_custom(
        &env.hub,
        ws,
        format!("{}/b", server.base),
        "openai-chat",
        true,
        vec![],
    );
    let provider_c = add_custom(
        &env.hub,
        ws,
        format!("{}/c", server.base),
        "openai-chat",
        true,
        vec![],
    );
    for (id, key) in [
        (&provider_a, "sk-a-test-key"),
        (&provider_b, "sk-b-test-key"),
        (&provider_c, "sk-c-test-key"),
    ] {
        service::set_api_key(&env.hub, ws, id, key, None).unwrap();
    }
    route_chain(
        &env.hub,
        ws,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Leader,
        &[(&provider_c, "m"), (&provider_a, "m"), (&provider_b, "m")],
    );
    let mut rx = env.hub.events().subscribe();
    let ctx = RouteContext::new(ws, TierRole::Leader);
    let (result, events) = run_chat(&env.hub, ctx, chat_request("m")).await;
    let outcome = result.expect("third provider should succeed");
    assert_eq!(outcome.provider_id, provider_b);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::TextDelta { text } if text == "from B"))
    );
    assert_eq!(cap_c.calls(), 1);
    assert_eq!(cap_a.calls(), 1);
    assert_eq!(cap_b.calls(), 1);
    let published = drain_events(&env.hub, &mut rx);
    let fallbacks: Vec<_> = published
        .iter()
        .filter(|event| event.kind == "provider.fallback_triggered")
        .collect();
    assert_eq!(fallbacks.len(), 2);
    assert_eq!(fallbacks[0].data["from_provider"], json!(provider_c));
    assert_eq!(fallbacks[0].data["to_provider"], json!(provider_a));
    assert_eq!(
        fallbacks[0].data["reason"],
        json!("provider.upstream_failed")
    );
    assert_eq!(fallbacks[1].data["from_provider"], json!(provider_a));
    assert_eq!(fallbacks[1].data["to_provider"], json!(provider_b));
    assert_eq!(fallbacks[1].data["reason"], json!("provider.rate_limited"));
}

#[tokio::test]
async fn auth_and_request_errors_hard_stop_without_fallback() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let cap_a = Capture::new();
    let cap_b = Capture::new();
    let cap_d = Capture::new();
    let router = Router::new()
        .merge(post_recording(cap_a.clone(), "/a/chat/completions", || {
            json_response(401, json!({ "error": { "message": "bad key" } }))
        }))
        .merge(post_recording(cap_b.clone(), "/b/chat/completions", || {
            sse_data(&[
                r#"{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}"#,
                "[DONE]",
            ])
        }))
        .merge(post_recording(cap_d.clone(), "/d/chat/completions", || {
            json_response(400, json!({ "error": { "message": "invalid model" } }))
        }));
    let server = serve(router).await;
    let provider_a = add_custom(
        &env.hub,
        ws,
        format!("{}/a", server.base),
        "openai-chat",
        true,
        vec![],
    );
    let provider_b = add_custom(
        &env.hub,
        ws,
        format!("{}/b", server.base),
        "openai-chat",
        true,
        vec![],
    );
    let provider_d = add_custom(
        &env.hub,
        ws,
        format!("{}/d", server.base),
        "openai-chat",
        true,
        vec![],
    );
    for (id, key) in [
        (&provider_a, "sk-a-test-key"),
        (&provider_b, "sk-b-test-key"),
        (&provider_d, "sk-d-test-key"),
    ] {
        service::set_api_key(&env.hub, ws, id, key, None).unwrap();
    }
    let mut rx = env.hub.events().subscribe();
    route_chain(
        &env.hub,
        ws,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Leader,
        &[(&provider_a, "m"), (&provider_b, "m")],
    );
    let (result, _) = run_chat(
        &env.hub,
        RouteContext::new(ws, TierRole::Leader),
        chat_request("m"),
    )
    .await;
    let err = result.expect_err("401 must hard stop");
    assert_eq!(err.code(), "provider.auth_expired");
    assert_eq!(cap_b.calls(), 0, "fallback must not run after 401");
    let published = drain_events(&env.hub, &mut rx);
    assert!(
        published
            .iter()
            .any(|event| event.kind == "provider.auth_expired" && event.entity.id == provider_a)
    );
    let audit_rows: i64 = env
        .hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM audit_log WHERE action = 'provider.auth_expired'",
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert!(audit_rows >= 1);

    route_chain(
        &env.hub,
        ws,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Leader,
        &[(&provider_d, "m"), (&provider_b, "m")],
    );
    let (result, _) = run_chat(
        &env.hub,
        RouteContext::new(ws, TierRole::Leader),
        chat_request("m"),
    )
    .await;
    let err = result.expect_err("400 must hard stop");
    assert_eq!(err.code(), "provider.request_invalid");
    assert_eq!(cap_b.calls(), 0, "fallback must not run after 400");
    let _ = env.clock;
}

#[tokio::test]
async fn budget_pre_call_blocks_before_transport() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let (project_id, _repo) = create_project(&env.hub, ws);
    let cap = Capture::new();
    let server = serve(post_recording(cap.clone(), "/chat/completions", || {
        sse_data(&[r#"{"choices":[{"delta":{"content":"never"}}]}"#, "[DONE]"])
    }))
    .await;
    let provider = add_custom(
        &env.hub,
        ws,
        server.base.clone(),
        "openai-chat",
        false,
        vec![],
    );
    route_chain(
        &env.hub,
        ws,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Worker,
        &[(&provider, "local-model")],
    );
    guard::budget_set(
        &env.hub,
        Budget {
            id: crate::ids::BudgetId::new().to_string(),
            scope: BudgetScope::Project,
            scope_id: project_id.to_string(),
            token_limit: None,
            cost_limit_micro_usd: Some(0),
            warn_threshold_pct: 80,
            over_limit_action: OverLimitAction::Notify,
        },
    )
    .unwrap();
    let ctx = RouteContext::new(ws, TierRole::Worker).for_project(project_id);
    let (result, _) = run_chat(&env.hub, ctx, chat_request("local-model")).await;
    let err = result.expect_err("budget gate must block");
    assert_eq!(err.code(), "budget.exhausted");
    assert_eq!(
        cap.calls(),
        0,
        "no transport call may happen when budget is exhausted"
    );
}

#[tokio::test]
async fn local_only_blocks_cloud_and_allows_loopback() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let (project_id, _repo) = create_project(&env.hub, ws);
    settings::set(
        &env.hub,
        Scope::Project,
        Some(&project_id.to_string()),
        "project.local_only",
        json!(true),
    )
    .unwrap();
    assert!(router::project_local_only(&env.hub, project_id).unwrap());
    let cap = Capture::new();
    let server = serve(post_recording(cap.clone(), "/chat/completions", || {
        sse_data(&[
            r#"{"choices":[{"delta":{"content":"local answer"},"finish_reason":"stop"}]}"#,
            "[DONE]",
        ])
    }))
    .await;
    let cloud = add_custom(
        &env.hub,
        ws,
        "https://api.example.test/v1".into(),
        "openai-chat",
        false,
        vec![],
    );
    let local = add_custom(
        &env.hub,
        ws,
        server.base.clone(),
        "openai-chat",
        false,
        vec![],
    );
    cost::price_table_set(
        &env.hub,
        cost::PriceRow {
            provider: local.clone(),
            model: "local-model".into(),
            input_micro_usd_per_mtok: 0,
            output_micro_usd_per_mtok: 0,
            cached_input_micro_usd_per_mtok: None,
            effective_from: 0,
        },
    )
    .unwrap();
    route_chain(
        &env.hub,
        ws,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Worker,
        &[(&cloud, "cloud-model")],
    );
    let ctx = RouteContext::new(ws, TierRole::Worker)
        .for_project(project_id)
        .with_local_only(true);
    let (result, _) = run_chat(&env.hub, ctx.clone(), chat_request("cloud-model")).await;
    let err = result.expect_err("cloud-only route must be blocked");
    assert_eq!(err.code(), "provider.local_only_blocked");
    assert_eq!(cap.calls(), 0);

    route_chain(
        &env.hub,
        ws,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Worker,
        &[(&cloud, "cloud-model"), (&local, "local-model")],
    );
    let chain = router::resolve_chain(&env.hub, &ctx).unwrap();
    assert_eq!(chain.len(), 1);
    assert_eq!(chain[0].provider.id, local);
    let (result, _) = run_chat(&env.hub, ctx, chat_request("local-model")).await;
    let outcome = result.expect("loopback provider allowed under local_only");
    assert_eq!(outcome.provider_id, local);
    assert_eq!(cap.calls(), 1);
    assert_eq!(cap.header("authorization"), None);
}

#[test]
fn circuit_breaker_opens_after_three_failures_and_cools_down() {
    let runtime = super::ProviderRuntime::default();
    assert!(!runtime.is_circuit_open("p", 1_000));
    runtime.record_failure("p", 1_000);
    runtime.record_failure("p", 1_001);
    assert!(
        !runtime.is_circuit_open("p", 1_002),
        "two failures do not open the circuit"
    );
    runtime.record_failure("p", 1_003);
    assert!(
        runtime.is_circuit_open("p", 1_003),
        "third failure opens the circuit"
    );
    assert!(
        runtime.is_circuit_open("p", 60_000),
        "still open before 60 s cooldown"
    );
    assert!(
        runtime.is_circuit_open("p", 61_002),
        "still open just before 60 s elapsed"
    );
    assert!(
        !runtime.is_circuit_open("p", 61_003),
        "half-open after 60 s"
    );
    runtime.record_failure("p", 61_004);
    assert!(
        runtime.is_circuit_open("p", 61_005),
        "half-open failure re-opens"
    );
    assert!(!runtime.is_circuit_open("p", 121_004));
    runtime.record_success("p");
    runtime.record_failure("p", 130_000);
    runtime.record_failure("p", 130_001);
    assert!(
        !runtime.is_circuit_open("p", 130_002),
        "success resets failure count"
    );
}

#[test]
fn circuit_breaker_skips_provider_in_chain() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let a = add_custom(
        &env.hub,
        ws,
        "https://api.example.test/a".into(),
        "openai-chat",
        false,
        vec![],
    );
    let b = add_custom(
        &env.hub,
        ws,
        "https://api.example.test/b".into(),
        "openai-chat",
        false,
        vec![],
    );
    route_chain(
        &env.hub,
        ws,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Leader,
        &[(&a, "m1"), (&b, "m2")],
    );
    let now = env.hub.clock().now_ms();
    for _ in 0..3 {
        env.hub.providers().record_failure(&a, now);
    }
    let chain = router::resolve_chain(&env.hub, &RouteContext::new(ws, TierRole::Leader)).unwrap();
    assert_eq!(chain.len(), 1);
    assert_eq!(chain[0].provider.id, b);
    let err = router::resolve_chain(
        &env.hub,
        &RouteContext::new(ws, TierRole::Leader).with_local_only(true),
    )
    .unwrap_err();
    assert_eq!(err.code(), "provider.local_only_blocked");
}

#[tokio::test]
async fn set_api_key_masks_and_never_leaks_secret() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let mut rx = env.hub.events().subscribe();
    let secret = "sk-ant-api03-SUPERSECRETKEY0123456789abcd";
    let summary = service::set_api_key(&env.hub, ws, "anthropic", secret, None).unwrap();
    assert!(summary.connected);
    assert_eq!(summary.status, "key_set");
    assert_eq!(summary.credential_kind.as_deref(), Some("api_key"));
    assert_eq!(summary.key_preview.as_deref(), Some("sk-••••abcd"));
    let summary_json = format!("{:?}", summary);
    assert!(!summary_json.contains("SUPERSECRETKEY"));
    let list = service::provider_list(&env.hub, ws).unwrap();
    assert!(!format!("{:?}", list).contains("SUPERSECRETKEY"));

    // Whole database: no secret anywhere.
    let dump: String = env
        .hub
        .db()
        .read(|conn| {
            let mut out = String::new();
            for table in [
                "provider_configs",
                "provider_models",
                "tier_routes",
                "audit_log",
                "settings",
                "workspaces",
                "projects",
            ] {
                let mut stmt = conn.prepare(&format!("SELECT * FROM {table}"))?;
                let columns = stmt.column_count();
                let rows = stmt.query_map([], |row| {
                    let mut line = String::new();
                    for index in 0..columns {
                        let value: rusqlite::types::Value = row.get(index)?;
                        line.push_str(&format!("{value:?} "));
                    }
                    Ok(line)
                })?;
                for row in rows {
                    out.push_str(&row?);
                    out.push('\n');
                }
            }
            Ok(out)
        })
        .unwrap();
    assert!(
        !dump.contains("SUPERSECRETKEY"),
        "raw secret leaked into the database"
    );
    assert_no_secret_patterns("summary", &summary_json);
    assert_no_secret_patterns("provider_list", &format!("{:?}", list));
    assert_no_secret_patterns("database/audit", &dump);

    let events = drain_events(&env.hub, &mut rx);
    let events_json = serde_json::to_string(&events).unwrap();
    assert!(
        !events_json.contains("SUPERSECRETKEY"),
        "raw secret leaked into events"
    );
    assert_no_secret_patterns("events", &events_json);
    assert!(
        events
            .iter()
            .any(|event| event.kind == "provider.connected")
    );

    // Invalid keys are rejected and error messages never echo the key.
    for bad in [
        "",
        "   ",
        "sk with space",
        "line\nbreak",
        "sk-LEAKEDKEY0123456789\nsecond",
    ] {
        let err = service::set_api_key(&env.hub, ws, "anthropic", bad, None).unwrap_err();
        assert_eq!(err.code(), "input.invalid");
        assert_no_secret_patterns("error message", &err.to_string());
    }
}

#[test]
fn large_oauth_credential_round_trips_through_chunked_store() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let huge_access = format!(
        "eyJhbGciOiJSUzI1NiJ9.{}.sig-{}",
        "x".repeat(2_200),
        "y".repeat(1_200)
    );
    let huge_refresh = format!("refresh-{}", "z".repeat(1_500));
    let credential = StoredCredential {
        kind: "oauth".into(),
        access_token: Some(huge_access.clone()),
        refresh_token: Some(huge_refresh.clone()),
        expires_at: Some(9_999_999_999_999),
        token_type: Some("Bearer".into()),
        account_label: Some("user@example.test".into()),
        dpop_secret_b64: Some("A".repeat(43)),
        dpop_jwk: Some(json!({ "kty": "EC", "crv": "P-256", "x": "x", "y": "y" })),
        updated_at: 1_000,
        ..Default::default()
    };
    auth::store_credential(
        &env.hub,
        ws,
        "anthropic",
        &credential,
        "provider.oauth_connected",
    )
    .unwrap();
    let loaded = auth::load_credential(env.hub.secrets(), "anthropic")
        .unwrap()
        .expect("credential should load");
    assert_eq!(loaded.access_token.as_deref(), Some(huge_access.as_str()));
    assert_eq!(loaded.refresh_token.as_deref(), Some(huge_refresh.as_str()));
    assert_eq!(loaded.expires_at, Some(9_999_999_999_999));
    assert_eq!(loaded.account_label.as_deref(), Some("user@example.test"));
    assert!(loaded.dpop_jwk.is_some());

    let raw = chunked::get_chunked(env.hub.secrets(), &auth::credential_entry_name("anthropic"))
        .unwrap()
        .unwrap();
    let serialized = String::from_utf8(raw.expose_secret().clone()).unwrap();
    assert!(serialized.len() > 4_000);
    assert!(!auth::credential_entry_name("anthropic").contains("token"));
}

#[test]
fn custom_provider_rejects_insecure_urls_and_secret_headers() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let base = CustomProviderInput {
        id: None,
        display_name: "Bad".into(),
        protocol: "openai-chat".into(),
        base_url: "http://api.example.test/v1".into(),
        requires_key: true,
        api_key: None,
        headers: BTreeMap::new(),
        models: vec![],
    };
    let err = service::custom_upsert(&env.hub, ws, base.clone()).unwrap_err();
    assert_eq!(err.code(), "input.invalid");
    let err = service::custom_upsert(
        &env.hub,
        ws,
        CustomProviderInput {
            base_url: "file:///etc/passwd".into(),
            ..base.clone()
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "input.invalid");
    let mut headers = BTreeMap::new();
    headers.insert("Authorization".into(), "Bearer nope".into());
    let err = service::custom_upsert(
        &env.hub,
        ws,
        CustomProviderInput {
            base_url: "https://api.example.test/v1".into(),
            headers,
            ..base.clone()
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "input.invalid");
    let mut headers = BTreeMap::new();
    headers.insert("X-Custom".into(), "safe".into());
    let summary = service::custom_upsert(
        &env.hub,
        ws,
        CustomProviderInput {
            base_url: "https://api.example.test/v1".into(),
            headers,
            ..base.clone()
        },
    )
    .unwrap();
    assert_eq!(summary.kind, "custom");
    assert!(!summary.connected);
    assert!(!summary.local_only_safe);
}

#[tokio::test]
async fn oauth_loopback_pkce_with_dpop_exchanges_and_stores_credential() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let token_cap = Capture::new();
    let router = post_recording(token_cap.clone(), "/token", || {
        json_response(
            200,
            json!({
                "access_token": "oauth-access-token-123",
                "refresh_token": "oauth-refresh-token-456",
                "expires_in": 3600,
                "token_type": "Bearer",
                "account": { "email": "user@example.test" }
            }),
        )
    });
    let server = serve(router).await;
    let client = http_client();
    let config = OAuthConfig {
        flow: OAuthFlow::PkceLoopback,
        client_id: "test-client".into(),
        authorize_url: "https://auth.example.test/authorize".into(),
        token_url: format!("{}/token", server.base),
        device_url: None,
        scopes: vec!["openid".into(), "email".into()],
        use_dpop: true,
    };
    let start = auth::oauth_start(env.hub.as_ref(), ws, "google", config, &client)
        .await
        .unwrap();
    assert_eq!(start.flow_kind, "pkce_loopback");
    assert!(start.user_code.is_none());
    let authorize = Url::parse(&start.authorize_url).unwrap();
    let params: BTreeMap<String, String> = authorize.query_pairs().into_owned().collect();
    assert_eq!(
        params.get("response_type").map(String::as_str),
        Some("code")
    );
    assert_eq!(
        params.get("code_challenge_method").map(String::as_str),
        Some("S256")
    );
    assert_eq!(
        params.get("client_id").map(String::as_str),
        Some("test-client")
    );
    let state = params.get("state").unwrap().clone();
    let redirect_uri = params.get("redirect_uri").unwrap().clone();
    assert!(redirect_uri.starts_with("http://127.0.0.1:"));

    let callback = client
        .get(format!("{redirect_uri}?code=auth-code-789&state={state}"))
        .send()
        .await
        .unwrap();
    assert!(callback.status().is_success());

    let completion =
        auth::oauth_complete_exchange(env.hub.as_ref(), &client, &start.session_id, None)
            .await
            .unwrap();
    assert_eq!(completion.provider_id, "google");
    assert_eq!(completion.credential.kind, "oauth");
    assert_eq!(
        completion.credential.account_label.as_deref(),
        Some("user@example.test")
    );
    assert!(completion.credential.dpop_secret_b64.is_some());
    assert!(completion.credential.dpop_jwk.is_some());

    // DPoP proof header is present and verifies with its embedded JWK.
    let dpop_header = token_cap.header("dpop").expect("DPoP header must be sent");
    dpop::verify_proof(&dpop_header).unwrap();
    let form = token_cap.body_text();
    assert!(form.contains("code=auth-code-789"));
    assert!(form.contains("grant_type=authorization_code"));
    assert!(form.contains("code_verifier="));
    assert!(form.contains("redirect_uri="));
    assert_eq!(token_cap.header("authorization"), None);

    // Store and check summary/leaks.
    auth::store_credential(
        &env.hub,
        completion.workspace_id,
        &completion.provider_id,
        &completion.credential,
        "provider.oauth_connected",
    )
    .unwrap();
    assert_eq!(env.hub.providers().peek_oauth_session_count(), 0);
    let summary = service::provider_summary(&env.hub, ws, "google").unwrap();
    assert!(summary.connected);
    assert_eq!(summary.status, "signed_in");
    assert_eq!(summary.account_label.as_deref(), Some("user@example.test"));
    let preview = summary.key_preview.as_deref().unwrap();
    assert!(preview.contains("••••"));
    assert!(!preview.contains("oauth-access-token-123"));
    assert!(!preview.contains("456"));
    assert_no_secret_patterns("oauth summary", &format!("{:?}", summary));
    let audit_dump: String = env
        .hub
        .db()
        .read(|conn| {
            let mut stmt = conn.prepare("SELECT payload_json FROM audit_log")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            let mut out = String::new();
            for row in rows {
                out.push_str(&row?);
                out.push('\n');
            }
            Ok(out)
        })
        .unwrap();
    assert!(!audit_dump.contains("oauth-access-token-123"));
    assert!(!audit_dump.contains("oauth-refresh-token-456"));
    assert_no_secret_patterns("oauth audit", &audit_dump);

    // Manual code path for a loopback provider (no callback hit).
    let config_manual = OAuthConfig {
        flow: OAuthFlow::PkceLoopback,
        client_id: "claude-client".into(),
        authorize_url: "https://auth.example.test/authorize".into(),
        token_url: format!("{}/token", server.base),
        device_url: None,
        scopes: vec!["user:inference".into()],
        use_dpop: false,
    };
    let start2 = auth::oauth_start(env.hub.as_ref(), ws, "anthropic", config_manual, &client)
        .await
        .unwrap();
    let authorize2 = Url::parse(&start2.authorize_url).unwrap();
    let params2: BTreeMap<String, String> = authorize2.query_pairs().into_owned().collect();
    let state2 = params2.get("state").unwrap();
    let redirect2 = params2.get("redirect_uri").unwrap();
    let manual = format!("{redirect2}?code=manual-code-1&state={state2}");
    let completion2 =
        auth::oauth_complete_exchange(env.hub.as_ref(), &client, &start2.session_id, Some(&manual))
            .await
            .unwrap();
    assert_eq!(completion2.credential.kind, "oauth");
    assert!(token_cap.body_text().contains("code=manual-code-1"));

    // Cancel stops and removes the pending session.
    let config3 = OAuthConfig {
        flow: OAuthFlow::PkceLoopback,
        client_id: "cancel-client".into(),
        authorize_url: "https://auth.example.test/authorize".into(),
        token_url: format!("{}/token", server.base),
        device_url: None,
        scopes: vec![],
        use_dpop: false,
    };
    let start3 = auth::oauth_start(env.hub.as_ref(), ws, "anthropic", config3, &client)
        .await
        .unwrap();
    service::oauth_cancel(env.hub.as_ref(), &start3.session_id).unwrap();
    let err = service::oauth_cancel(env.hub.as_ref(), &start3.session_id).unwrap_err();
    assert_eq!(err.code(), "provider.oauth_session_not_found");
    let _ = ws;
}

#[tokio::test]
async fn oauth_openrouter_pkce_exchanges_code_for_api_key() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let cap = Capture::new();
    let router = post_recording(cap.clone(), "/auth/keys", || {
        json_response(200, json!({ "key": "sk-or-v1-SUPERSECRET-0123456789wxyz" }))
    });
    let server = serve(router).await;
    let client = http_client();
    let config = OAuthConfig {
        flow: OAuthFlow::OpenRouterPkce,
        client_id: String::new(),
        authorize_url: "https://openrouter.ai/auth".into(),
        token_url: format!("{}/auth/keys", server.base),
        device_url: None,
        scopes: vec![],
        use_dpop: false,
    };
    let start = auth::oauth_start(env.hub.as_ref(), ws, "openrouter", config, &client)
        .await
        .unwrap();
    assert_eq!(start.flow_kind, "openrouter_pkce");
    let authorize = Url::parse(&start.authorize_url).unwrap();
    let params: BTreeMap<String, String> = authorize.query_pairs().into_owned().collect();
    assert!(params.contains_key("callback_url"));
    assert!(params.contains_key("code_challenge"));
    assert!(!params.contains_key("client_id"));
    assert!(!params.contains_key("state"));
    let callback_url = params.get("callback_url").unwrap();
    client
        .get(format!("{callback_url}?code=openrouter-code"))
        .send()
        .await
        .unwrap();
    let completion =
        auth::oauth_complete_exchange(env.hub.as_ref(), &client, &start.session_id, None)
            .await
            .unwrap();
    assert_eq!(completion.credential.kind, "api_key");
    assert!(
        completion
            .credential
            .api_key
            .as_deref()
            .unwrap()
            .starts_with("sk-or-v1-")
    );
    let body = cap.body_json();
    assert_eq!(body["code"], json!("openrouter-code"));
    assert!(
        body["code_verifier"]
            .as_str()
            .is_some_and(|v| !v.is_empty())
    );
    assert_eq!(body.get("client_id"), None);

    auth::store_credential(
        &env.hub,
        ws,
        "openrouter",
        &completion.credential,
        "provider.oauth_connected",
    )
    .unwrap();
    let summary = service::provider_summary(&env.hub, ws, "openrouter").unwrap();
    assert_eq!(summary.status, "key_set");
    assert_eq!(summary.credential_kind.as_deref(), Some("api_key"));
    let preview = summary.key_preview.as_deref().unwrap();
    assert_eq!(preview, "sk-••••wxyz");
    assert!(!preview.contains("SUPERSECRET"));
}

#[tokio::test]
async fn oauth_device_code_polls_until_token() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let device_cap = Capture::new();
    let token_cap = Capture::new();
    let device_resp = json!({
        "device_code": "dev-code-123",
        "user_code": "WXYZ-1234",
        "verification_uri": "https://verify.example.test/device",
        "expires_in": 60,
        "interval": 1
    });
    TOKEN_CALLS.store(0, Ordering::SeqCst);
    let router = Router::new()
        .merge(post_recording(device_cap.clone(), "/device", move || {
            json_response(200, device_resp.clone())
        }))
        .merge(post_recording(token_cap.clone(), "/token", || {
            let call = TOKEN_CALLS.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                json_response(400, json!({ "error": "authorization_pending" }))
            } else {
                json_response(
                    200,
                    json!({
                        "access_token": "device-access-token",
                        "refresh_token": "device-refresh-token",
                        "expires_in": 1800,
                        "token_type": "Bearer"
                    }),
                )
            }
        }));
    let server = serve(router).await;
    let client = http_client();
    let config = OAuthConfig {
        flow: OAuthFlow::DeviceCodeOpenAi,
        client_id: "device-client".into(),
        authorize_url: "https://auth.example.test/device".into(),
        token_url: format!("{}/token", server.base),
        device_url: Some(format!("{}/device", server.base)),
        scopes: vec!["openid".into(), "profile".into()],
        use_dpop: false,
    };
    let start = auth::oauth_start(env.hub.as_ref(), ws, "openai", config, &client)
        .await
        .unwrap();
    assert_eq!(start.flow_kind, "device_code");
    assert_eq!(start.user_code.as_deref(), Some("WXYZ-1234"));
    assert_eq!(
        start.verification_uri.as_deref(),
        Some("https://verify.example.test/device")
    );
    assert_eq!(device_cap.body_json()["client_id"], json!("device-client"));
    assert_eq!(device_cap.body_json()["scope"], json!("openid profile"));

    let completion =
        auth::oauth_complete_exchange(env.hub.as_ref(), &client, &start.session_id, None)
            .await
            .unwrap();
    assert_eq!(completion.flow_kind, "device_code");
    assert_eq!(completion.credential.kind, "oauth");
    assert_eq!(
        completion.credential.access_token.as_deref(),
        Some("device-access-token")
    );
    assert_eq!(
        completion.credential.refresh_token.as_deref(),
        Some("device-refresh-token")
    );
    assert_eq!(TOKEN_CALLS.load(Ordering::SeqCst), 2);
    let token_body = token_cap.body_json();
    assert_eq!(token_body["device_code"], json!("dev-code-123"));
    assert_eq!(
        token_body["grant_type"],
        json!("urn:ietf:params:oauth:grant-type:device_code")
    );
    let _ = ws;
}

// Tiny process-wide counter for the device-code mock closure.
static TOKEN_CALLS: AtomicUsize = AtomicUsize::new(0);

#[test]
fn cli_detect_and_import_explicit_local_sessions() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join(".codex")).unwrap();
    std::fs::write(
        home.path().join(".codex/auth.json"),
        r#"{"tokens":{"access_token":"cx-access-token","refresh_token":"cx-refresh-token","account_id":"acct-1"}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(home.path().join(".claude")).unwrap();
    std::fs::write(
        home.path().join(".claude/.credentials.json"),
        r#"{"claudeAiOauth":{"accessToken":"cl-access-token","refreshToken":"cl-refresh-token","expiresAt":9999999999999}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(home.path().join(".gemini")).unwrap();
    std::fs::write(
        home.path().join(".gemini/oauth_creds.json"),
        r#"{"access_token":"gm-access-token","refresh_token":"gm-refresh-token","expiry_date":9999999999999,"token_type":"Bearer"}"#,
    )
    .unwrap();

    let hints = auth::cli_hints(Some(home.path()));
    assert_eq!(hints.len(), 3);
    assert!(hints.iter().all(|hint| hint.available));
    assert!(
        hints
            .iter()
            .any(|hint| hint.provider_id == "openai" && hint.kind == "codex")
    );
    assert!(
        hints
            .iter()
            .any(|hint| hint.provider_id == "anthropic" && hint.kind == "claude")
    );
    assert!(
        hints
            .iter()
            .any(|hint| hint.provider_id == "google" && hint.kind == "gemini")
    );

    let codex = auth::cli_import(&env.hub, ws, "openai", Some(home.path())).unwrap();
    assert_eq!(codex.kind, "cli_import");
    assert_eq!(codex.access_token.as_deref(), Some("cx-access-token"));
    assert_eq!(codex.account_label.as_deref(), Some("acct-1"));
    assert!(codex.imported_from.as_deref().unwrap().contains(".codex"));

    let claude = auth::cli_import(&env.hub, ws, "anthropic", Some(home.path())).unwrap();
    assert_eq!(claude.access_token.as_deref(), Some("cl-access-token"));
    let gemini = auth::cli_import(&env.hub, ws, "google", Some(home.path())).unwrap();
    assert_eq!(gemini.access_token.as_deref(), Some("gm-access-token"));
    assert_eq!(gemini.token_type.as_deref(), Some("Bearer"));

    let summary = service::provider_summary(&env.hub, ws, "openai").unwrap();
    assert!(summary.connected);
    assert_eq!(summary.credential_kind.as_deref(), Some("cli_import"));
    let audit_rows: i64 = env
        .hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM audit_log WHERE action = 'provider.cli_imported'",
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(audit_rows, 3);

    // Unsupported provider and missing file are rejected.
    assert!(auth::cli_import(&env.hub, ws, "deepseek", Some(home.path())).is_err());
    let empty_home = tempfile::tempdir().unwrap();
    assert!(
        auth::cli_hints(Some(empty_home.path()))
            .iter()
            .all(|hint| !hint.available)
    );
    assert!(auth::cli_import(&env.hub, ws, "anthropic", Some(empty_home.path())).is_err());
}

#[tokio::test]
async fn refreshes_expired_oauth_token_single_flight() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let refresh_cap = Capture::new();
    let router = post_recording(refresh_cap.clone(), "/refresh", || {
        std::thread::sleep(Duration::from_millis(50));
        json_response(
            200,
            json!({
                "access_token": "fresh-token",
                "refresh_token": "fresh-refresh",
                "expires_in": 3600,
                "token_type": "Bearer"
            }),
        )
    });
    let server = serve(router).await;
    let client = http_client();
    let now = env.hub.clock().now_ms();
    let credential = StoredCredential {
        kind: "oauth".into(),
        access_token: Some("stale-token".into()),
        refresh_token: Some("refresh-1".into()),
        expires_at: Some(now + 10_000),
        token_type: Some("Bearer".into()),
        updated_at: now,
        ..Default::default()
    };
    auth::save_credential(env.hub.secrets(), "anthropic", &credential).unwrap();
    let config = RefreshConfig {
        token_url: format!("{}/refresh", server.base),
        client_id: "refresh-client".into(),
        scopes: vec![],
        style: RefreshStyle::Form,
        use_dpop: false,
    };

    let mut handles = Vec::new();
    for _ in 0..10 {
        let hub = env.hub.clone();
        let client = client.clone();
        let config = config.clone();
        handles.push(tokio::spawn(async move {
            auth::ensure_fresh_access_token(hub, &client, "anthropic", &config).await
        }));
    }
    for handle in handles {
        let token = handle.await.unwrap().unwrap();
        assert_eq!(token, "fresh-token");
    }
    assert_eq!(
        refresh_cap.calls(),
        1,
        "10 concurrent refreshes must share one token call"
    );
    let form = refresh_cap.body_text();
    assert!(form.contains("grant_type=refresh_token"));
    assert!(form.contains("refresh_token=refresh-1"));
    let stored = auth::load_credential(env.hub.secrets(), "anthropic")
        .unwrap()
        .unwrap();
    assert_eq!(stored.access_token.as_deref(), Some("fresh-token"));
    assert_eq!(stored.refresh_token.as_deref(), Some("fresh-refresh"));
    assert_eq!(stored.expires_at, Some(now + 3_600_000));
    let audit_rows: i64 = env
        .hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM audit_log WHERE action = 'provider.token_refreshed'",
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(audit_rows, 1);

    // A still-fresh token returns from the keychain without an HTTP call.
    let again = auth::ensure_fresh_access_token(env.hub.clone(), &client, "anthropic", &config)
        .await
        .unwrap();
    assert_eq!(again, "fresh-token");
    assert_eq!(refresh_cap.calls(), 1);
    let _ = ws;
}

#[tokio::test]
async fn refresh_models_discovery_updates_models_and_prices() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let cap = Capture::new();
    let models_body = json!({
        "data": [
            {
                "id": "openai/gpt-4o-mini",
                "name": "GPT-4o mini",
                "context_length": 128000,
                "architecture": { "input_modalities": ["text", "image"] },
                "pricing": { "prompt": "0.00000015", "completion": "0.0000006", "input_cache_read": "0.000000075" }
            },
            {
                "id": "anthropic/claude-sonnet-4",
                "name": "Claude Sonnet 4",
                "protocol": "anthropic-messages",
                "base_url": "https://gateway.example.test/anthropic",
                "api_base_url": "https://gateway.example.test/anthropic",
                "pricing": { "prompt": "0.000003", "completion": "0.000015" }
            },
            { "id": "text-embedding-3-small", "pricing": {} }
        ]
    });
    let router = get_recording(
        cap.clone(),
        "/openrouter/models",
        move || json_response(200, models_body.clone()),
        true,
    );
    let server = serve(router).await;
    let provider = add_custom(
        &env.hub,
        ws,
        format!("{}/openrouter", server.base),
        "openai-chat",
        true,
        vec![],
    );
    service::set_api_key(&env.hub, ws, &provider, "sk-or-discovery-key", None).unwrap();
    let refresh = service::refresh_models(env.hub.clone(), &http_client(), ws, &provider)
        .await
        .unwrap();
    assert_eq!(refresh.added, 2);
    assert_eq!(refresh.updated, 0);
    assert_eq!(refresh.total, 2);
    assert_eq!(
        cap.header("authorization").as_deref(),
        Some("Bearer sk-or-discovery-key")
    );

    let rows = cost::price_table_rows(&env.hub).unwrap();
    let mini = rows
        .iter()
        .find(|row| row.provider == provider && row.model == "openai/gpt-4o-mini")
        .expect("discovered model price row");
    assert_eq!(mini.input_micro_usd_per_mtok, 150_000);
    assert_eq!(mini.output_micro_usd_per_mtok, 600_000);
    assert_eq!(mini.cached_input_micro_usd_per_mtok, Some(75_000));
    let sonnet = rows
        .iter()
        .find(|row| row.provider == provider && row.model == "anthropic/claude-sonnet-4")
        .expect("discovered model price row");
    assert_eq!(sonnet.input_micro_usd_per_mtok, 3_000_000);

    let summary = service::provider_summary(&env.hub, ws, &provider).unwrap();
    assert_eq!(summary.model_count, 2);
    let model = summary
        .models
        .iter()
        .find(|m| m.model_id == "openai/gpt-4o-mini")
        .unwrap();
    assert_eq!(model.source, "discovered");
    assert!(model.supports_vision);
    let sonnet_model = summary
        .models
        .iter()
        .find(|m| m.model_id == "anthropic/claude-sonnet-4")
        .unwrap();
    assert_eq!(
        sonnet_model.protocol_override.as_deref(),
        Some("anthropic-messages")
    );
    assert_eq!(
        sonnet_model.api_base_url_override.as_deref(),
        Some("https://gateway.example.test/anthropic")
    );
    // Unsafe model base URL override is dropped.
    assert!(
        summary
            .models
            .iter()
            .all(|m| m.model_id != "text-embedding-3-small")
    );

    let refresh2 = service::refresh_models(env.hub.clone(), &http_client(), ws, &provider)
        .await
        .unwrap();
    assert_eq!(refresh2.added, 0);
    assert_eq!(refresh2.updated, 2);
    assert_eq!(refresh2.total, 2);
}

#[tokio::test]
async fn test_connection_records_health_and_emits_event() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let cap = Capture::new();
    let router = get_recording(
        cap.clone(),
        "/ok/models",
        || json_response(200, json!({ "data": [] })),
        true,
    )
    .merge(get_recording(
        Capture::new(),
        "/bad/models",
        || json_response(404, json!({})),
        false,
    ));
    let mut rx = env.hub.events().subscribe();
    let server = serve(router).await;
    let good = add_custom(
        &env.hub,
        ws,
        format!("{}/ok", server.base),
        "openai-chat",
        false,
        vec![],
    );
    let bad = add_custom(
        &env.hub,
        ws,
        format!("{}/bad", server.base),
        "openai-chat",
        false,
        vec![],
    );
    let client = http_client();
    let result = service::test_connection(env.hub.clone(), &client, ws, &good)
        .await
        .unwrap();
    assert!(result.ok);
    assert!(result.message.contains("200"));
    assert_eq!(cap.header("authorization"), None);
    let summary = service::provider_summary(&env.hub, ws, &good).unwrap();
    assert_eq!(summary.last_health_ok, Some(true));
    assert_eq!(summary.last_health_at, Some(env.clock.now_ms()));
    let events = drain_events(&env.hub, &mut rx);
    assert!(
        events
            .iter()
            .any(|event| event.kind == "provider.health_changed"
                && event.entity.id == good
                && event.data["ok"] == json!(true))
    );
    let failed = service::test_connection(env.hub.clone(), &client, ws, &bad)
        .await
        .unwrap();
    assert!(!failed.ok);
    assert_eq!(failed.message, "HTTP 404");
    let summary = service::provider_summary(&env.hub, ws, &bad).unwrap();
    assert_eq!(summary.last_health_ok, Some(false));
    let audit_rows: i64 = env
        .hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM audit_log WHERE action = 'provider.health_changed'",
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(audit_rows, 2);
}

#[test]
fn custom_provider_crud_routes_and_project_override() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let (project_a, _repo_a) = create_project(&env.hub, ws);
    let (project_b, _repo_b) = create_project(&env.hub, ws);

    let created = service::custom_upsert(
        &env.hub,
        ws,
        CustomProviderInput {
            id: None,
            display_name: "My Gateway".into(),
            protocol: "openai-chat".into(),
            base_url: "https://gateway.example.test/v1/".into(),
            requires_key: true,
            api_key: Some("sk-gateway-secret-0000".into()),
            headers: BTreeMap::new(),
            models: vec![ManualModelInput {
                model_id: "glm-4.6".into(),
                label: Some("GLM 4.6".into()),
                context_window: Some(200_000),
                max_output_tokens: Some(32_000),
                supports_vision: Some(true),
                supports_reasoning: Some(true),
                supports_prompt_cache: Some(true),
                reasoning_efforts: None,
                input_price_micro_usd_per_mtok: Some(1_000_000),
                output_price_micro_usd_per_mtok: Some(2_000_000),
                cached_price_micro_usd_per_mtok: None,
            }],
        },
    )
    .unwrap();
    assert!(created.id.starts_with("custom_"));
    assert_eq!(created.display_name, "My Gateway");
    assert_eq!(created.base_url, "https://gateway.example.test/v1");
    assert!(created.connected);
    assert_eq!(created.key_preview.as_deref(), Some("sk-••••0000"));
    assert_eq!(created.model_count, 1);
    let model = &created.models[0];
    assert_eq!(model.model_id, "glm-4.6");
    assert_eq!(model.label, "GLM 4.6");
    assert!(model.supports_vision && model.supports_reasoning && model.supports_prompt_cache);
    assert_eq!(model.reasoning_efforts, vec!["low", "medium", "high"]);
    let rows = cost::price_table_rows(&env.hub).unwrap();
    let price = rows
        .iter()
        .find(|row| row.provider == created.id && row.model == "glm-4.6")
        .unwrap();
    assert_eq!(price.input_micro_usd_per_mtok, 1_000_000);
    assert_eq!(price.output_micro_usd_per_mtok, 2_000_000);

    let list = service::provider_list(&env.hub, ws).unwrap();
    assert!(
        list.iter()
            .any(|p| p.id == created.id && p.kind == "custom")
    );

    // Update keeps the same id and replaces manual models.
    let updated = service::custom_upsert(
        &env.hub,
        ws,
        CustomProviderInput {
            id: Some(created.id.clone()),
            display_name: "My Gateway v2".into(),
            protocol: "openai-chat".into(),
            base_url: "https://gateway.example.test/v1".into(),
            requires_key: true,
            api_key: None,
            headers: BTreeMap::new(),
            models: vec![ManualModelInput {
                model_id: "glm-4.6".into(),
                label: None,
                context_window: None,
                max_output_tokens: None,
                supports_vision: None,
                supports_reasoning: None,
                supports_prompt_cache: None,
                reasoning_efforts: None,
                input_price_micro_usd_per_mtok: None,
                output_price_micro_usd_per_mtok: None,
                cached_price_micro_usd_per_mtok: None,
            }],
        },
    )
    .unwrap();
    assert_eq!(updated.id, created.id);
    assert_eq!(updated.display_name, "My Gateway v2");
    assert!(updated.connected, "existing key must survive update");

    // Built-in providers cannot be overwritten or deleted.
    let err = service::custom_upsert(
        &env.hub,
        ws,
        CustomProviderInput {
            id: Some("anthropic".into()),
            display_name: "Fake".into(),
            protocol: "openai-chat".into(),
            base_url: "https://api.example.test".into(),
            requires_key: false,
            api_key: None,
            headers: BTreeMap::new(),
            models: vec![],
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "input.invalid");
    assert!(service::custom_delete(&env.hub, ws, "anthropic").is_err());

    // Routes: project override wins over workspace default; empty project
    // route falls back to the workspace route.
    route_chain(
        &env.hub,
        ws,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Leader,
        &[(&created.id, "glm-4.6")],
    );
    route_chain(
        &env.hub,
        ws,
        RouteScope::Project,
        &project_a.to_string(),
        TierRole::Leader,
        &[("anthropic", "claude-sonnet-4")],
    );
    let project_chain = router::resolve_chain(
        &env.hub,
        &RouteContext::new(ws, TierRole::Leader).for_project(project_a),
    )
    .unwrap();
    assert_eq!(project_chain[0].provider.id, "anthropic");
    let fallback_chain = router::resolve_chain(
        &env.hub,
        &RouteContext::new(ws, TierRole::Leader).for_project(project_b),
    )
    .unwrap();
    assert_eq!(fallback_chain[0].provider.id, created.id);
    let workspace_rows =
        service::tier_route_list(&env.hub, RouteScope::Workspace, &ws.to_string()).unwrap();
    assert_eq!(workspace_rows.len(), 1);
    assert_eq!(workspace_rows[0].priority, 0);
    let project_rows =
        service::tier_route_list(&env.hub, RouteScope::Project, &project_a.to_string()).unwrap();
    assert_eq!(project_rows.len(), 1);
    assert_eq!(project_rows[0].model_id, "claude-sonnet-4");

    // Capability filters: vision skips a non-vision manual model.
    service::custom_upsert(
        &env.hub,
        ws,
        CustomProviderInput {
            id: Some(created.id.clone()),
            display_name: "My Gateway v2".into(),
            protocol: "openai-chat".into(),
            base_url: "https://gateway.example.test/v1".into(),
            requires_key: true,
            api_key: None,
            headers: BTreeMap::new(),
            models: vec![ManualModelInput {
                model_id: "text-only".into(),
                label: None,
                context_window: None,
                max_output_tokens: None,
                supports_vision: Some(false),
                supports_reasoning: None,
                supports_prompt_cache: None,
                reasoning_efforts: None,
                input_price_micro_usd_per_mtok: None,
                output_price_micro_usd_per_mtok: None,
                cached_price_micro_usd_per_mtok: None,
            }],
        },
    )
    .unwrap();
    route_chain(
        &env.hub,
        ws,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Leader,
        &[(&created.id, "text-only"), ("openai", "gpt-4o")],
    );
    let vision_chain = router::resolve_chain(
        &env.hub,
        &RouteContext::new(ws, TierRole::Leader).with_vision(true),
    )
    .unwrap();
    assert_eq!(vision_chain[0].provider.id, "openai");

    // Invalid route payloads are rejected.
    let err = service::tier_route_set(
        &env.hub,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Leader,
        vec![],
    )
    .unwrap_err();
    assert_eq!(err.code(), "input.invalid");
    let err = service::tier_route_set(
        &env.hub,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Leader,
        vec![TierRouteEntry {
            provider_id: "does-not-exist".into(),
            model_id: "m".into(),
            reasoning_effort: None,
            context_override: None,
            allow_cross_provider: true,
        }],
    )
    .unwrap_err();
    assert_eq!(err.code(), "input.invalid");
    let err = service::tier_route_set(
        &env.hub,
        RouteScope::Workspace,
        &ws.to_string(),
        TierRole::Leader,
        vec![TierRouteEntry {
            provider_id: created.id.clone(),
            model_id: "glm-4.6".into(),
            reasoning_effort: Some("turbo".into()),
            context_override: None,
            allow_cross_provider: true,
        }],
    )
    .unwrap_err();
    assert_eq!(err.code(), "input.invalid");

    // Delete removes the provider, its keychain credential and route rows.
    service::custom_delete(&env.hub, ws, &created.id).unwrap();
    assert!(service::provider_summary(&env.hub, ws, &created.id).is_err());
    assert!(
        auth::credential_summary(env.hub.secrets(), &created.id)
            .unwrap()
            .is_none()
    );
    let workspace_rows =
        service::tier_route_list(&env.hub, RouteScope::Workspace, &ws.to_string()).unwrap();
    assert!(
        workspace_rows
            .iter()
            .all(|row| row.provider_id != created.id),
        "routes referencing deleted provider must be removed"
    );
    assert!(workspace_rows.iter().any(|row| row.provider_id == "openai"));
    let audit_rows: i64 = env
        .hub
        .db()
        .read(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM audit_log WHERE action = 'provider.custom_deleted'",
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(audit_rows, 1);
}

#[test]
fn provider_list_includes_catalog_and_local_presets() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let list = service::provider_list(&env.hub, ws).unwrap();
    assert!(list.len() >= 15);
    let anthropic = list.iter().find(|p| p.id == "anthropic").unwrap();
    assert_eq!(anthropic.kind, "builtin");
    assert!(!anthropic.connected);
    assert_eq!(anthropic.status, "disconnected");
    assert!(anthropic.auth_kinds.contains(&"oauth_pkce".to_string()));
    assert!(
        anthropic
            .models
            .iter()
            .any(|m| m.model_id == "claude-sonnet-4")
    );
    let openai = list.iter().find(|p| p.id == "openai").unwrap();
    assert!(
        openai
            .presets
            .iter()
            .any(|preset| preset.preset_id == "openai-chat")
    );
    let ollama = list.iter().find(|p| p.id == "ollama").unwrap();
    assert_eq!(ollama.kind, "local");
    assert!(ollama.connected);
    assert_eq!(ollama.status, "local");
    assert!(ollama.local_only_safe);
    let zai = list.iter().find(|p| p.id == "zai").unwrap();
    assert_eq!(zai.presets.len(), 2);
    assert!(models::is_chat_model("gpt-4o"));
}

#[test]
fn provider_not_found_and_workspace_errors() {
    let env = test_hub();
    let ws = create_workspace(&env.hub);
    let err = service::provider_summary(&env.hub, ws, "nope").unwrap_err();
    assert_eq!(err.code(), "provider.not_found");
    let err = service::set_api_key(&env.hub, ws, "nope", "sk-1234567890", None).unwrap_err();
    assert_eq!(err.code(), "provider.not_found");
    let err =
        service::tier_route_list(&env.hub, RouteScope::Workspace, "not-a-workspace").unwrap_err();
    assert_eq!(err.code(), "input.invalid");
    let summary = service::disconnect(&env.hub, ws, "anthropic").unwrap();
    assert_eq!(summary.status, "disconnected");
}
