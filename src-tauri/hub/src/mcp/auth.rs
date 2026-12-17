//! MCP authentication: bearer token, Host/Origin checks and a light rate limit.
//!
//! Everything here runs in an axum middleware *before* any MCP tool executes.
//! Missing, malformed or revoked tokens are rejected with `401`; non-loopback
//! `Host` or foreign `Origin` headers with `403`; excessive requests with `429`.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::Hub;
use crate::actor::Actor;
use crate::agents::{self, Agent};
use crate::error::HubError;
use crate::ids::AgentId;

/// The authenticated caller of one MCP request, inserted into request
/// extensions by [`middleware`] and read back from `RequestContext` by tools.
#[derive(Debug, Clone)]
pub struct AuthedAgent {
    pub agent: Agent,
    pub actor: Actor,
}

/// Shared state for the auth middleware.
#[derive(Clone)]
pub struct AuthState {
    pub hub: Arc<Hub>,
    pub port: u16,
    pub rate: Arc<RateLimiter>,
}

/// Light fixed-window (sliding log) rate limiter, per agent id.
pub struct RateLimiter {
    limit_per_minute: usize,
    window: Duration,
    hits: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl RateLimiter {
    pub fn new(limit_per_minute: usize) -> Self {
        Self {
            limit_per_minute: limit_per_minute.max(1),
            window: Duration::from_secs(60),
            hits: Mutex::new(HashMap::new()),
        }
    }

    /// Record one request for `key`; false when the window is full.
    pub fn check(&self, key: &str) -> bool {
        let now = Instant::now();
        let mut hits = self
            .hits
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let queue = hits.entry(key.to_string()).or_default();
        while let Some(first) = queue.front() {
            if now.duration_since(*first) >= self.window {
                queue.pop_front();
            } else {
                break;
            }
        }
        if queue.len() >= self.limit_per_minute {
            return false;
        }
        queue.push_back(now);
        true
    }
}

/// Loopback-only `Host` validation (defends against DNS rebinding). Accepts
/// `127.0.0.1`, `localhost` and `[::1]`, with or without the server's port.
pub fn host_allowed(host: Option<&str>, port: u16) -> bool {
    let Some(host) = host.map(str::trim) else {
        return false;
    };
    let port = port.to_string();
    let host = host
        .strip_suffix(&format!(":{port}"))
        .unwrap_or(host)
        .to_ascii_lowercase();
    matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]" | "::1")
}

/// `Origin` validation: no `Origin` (non-browser client) is fine; a present
/// `Origin` must be this exact loopback server.
pub fn origin_allowed(origin: Option<&str>, port: u16) -> bool {
    let Some(origin) = origin.map(str::trim) else {
        return true;
    };
    let origin = origin.to_ascii_lowercase();
    let allowed = [
        format!("http://127.0.0.1:{port}"),
        format!("http://localhost:{port}"),
        format!("http://[::1]:{port}"),
    ];
    allowed.iter().any(|candidate| candidate == &origin)
}

/// Extract the token from an `Authorization: Bearer <token>` header value.
pub fn parse_bearer(value: Option<&str>) -> Option<&str> {
    let value = value?.trim();
    let (scheme, token) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    if token.is_empty() { None } else { Some(token) }
}

/// Authenticate a bearer token against the agent registry. Rejects missing,
/// malformed, unknown and revoked tokens before any tool can run.
pub fn authenticate(hub: &Hub, header_value: Option<&str>) -> Result<(Agent, Actor), HubError> {
    let token = parse_bearer(header_value).ok_or(HubError::InvalidToken)?;
    let actor = agents::authenticate(hub, token)?;
    let agent_id: AgentId = actor
        .id
        .as_deref()
        .and_then(|raw| raw.parse().ok())
        .ok_or(HubError::InvalidToken)?;
    let agent = agents::get(hub, agent_id)?;
    Ok((agent, actor))
}

fn error_response(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({ "error": { "code": code, "message": message } })),
    )
        .into_response()
}

/// Axum middleware guarding `/mcp`.
pub async fn middleware(
    State(state): State<AuthState>,
    mut request: Request,
    next: Next,
) -> Response {
    let headers = request.headers();

    let host_header = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
        .or_else(|| request.uri().host().map(str::to_string));
    if !host_allowed(host_header.as_deref(), state.port) {
        return error_response(
            StatusCode::FORBIDDEN,
            "origin.forbidden",
            "Host is not allowed: the MCP server accepts loopback hosts only",
        );
    }

    let origin_header = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    if !origin_allowed(origin_header.as_deref(), state.port) {
        return error_response(
            StatusCode::FORBIDDEN,
            "origin.forbidden",
            "Origin is not allowed for this MCP server",
        );
    }

    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let auth = crate::blocking(state.hub.clone(), move |hub| {
        authenticate(hub, auth_header.as_deref())
    })
    .await;
    let (agent, actor) = match auth {
        Ok(pair) => pair,
        Err(err) => {
            let mut response =
                error_response(StatusCode::UNAUTHORIZED, err.code(), &err.to_string());
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
            return response;
        }
    };

    if !state.rate.check(&agent.id.to_string()) {
        return error_response(
            StatusCode::TOO_MANY_REQUESTS,
            "rate.limited",
            "Too many requests; slow down",
        );
    }

    request
        .extensions_mut()
        .insert(AuthedAgent { agent, actor });
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_and_origin_checks_accept_only_loopback() {
        assert!(host_allowed(Some("127.0.0.1:7777"), 7777));
        assert!(host_allowed(Some("localhost:7777"), 7777));
        assert!(host_allowed(Some("[::1]:7777"), 7777));
        assert!(!host_allowed(Some("evil.example:7777"), 7777));
        assert!(!host_allowed(Some("127.0.0.1:9999"), 7777));
        assert!(!host_allowed(None, 7777));

        assert!(origin_allowed(None, 7777));
        assert!(origin_allowed(Some("http://127.0.0.1:7777"), 7777));
        assert!(origin_allowed(Some("http://localhost:7777"), 7777));
        assert!(!origin_allowed(Some("http://evil.example"), 7777));
        assert!(!origin_allowed(Some("null"), 7777));
        assert!(!origin_allowed(Some("http://127.0.0.1:9999"), 7777));
    }

    #[test]
    fn bearer_parsing_requires_bearer_scheme() {
        assert_eq!(parse_bearer(Some("Bearer abc")), Some("abc"));
        assert_eq!(parse_bearer(Some("bearer abc")), Some("abc"));
        assert_eq!(parse_bearer(Some("Basic abc")), None);
        assert_eq!(parse_bearer(Some("Bearer ")), None);
        assert_eq!(parse_bearer(None), None);
    }

    #[test]
    fn rate_limiter_blocks_after_limit() {
        let limiter = RateLimiter::new(3);
        assert!(limiter.check("a"));
        assert!(limiter.check("a"));
        assert!(limiter.check("a"));
        assert!(!limiter.check("a"));
        assert!(limiter.check("b"));
    }
}
