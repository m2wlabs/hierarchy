//! Minimal MCP server (Phase 2 stub with real plumbing).
//!
//! Streamable HTTP on `127.0.0.1` only. Every request passes through
//! [`auth::middleware`] (Host/Origin checks, bearer token, rate limit) before
//! any tool runs. Start/stop is controlled by [`McpManager`]; the desktop shell
//! auto-starts it at boot and exposes `mcp_status`/`mcp_start`/`mcp_stop`.

pub mod auth;
pub mod browser_tools;
pub mod tools;

use std::sync::{Arc, Mutex as StdMutex};

use axum::Router;
use axum::middleware;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use serde_json::json;
use tokio::sync::{Mutex, oneshot};
use tokio_util::sync::CancellationToken;

use crate::Hub;
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::settings::{self, Scope};

/// Settings key holding the loopback MCP port.
pub const PORT_SETTING_KEY: &str = "hub.port";
/// Requests per minute allowed per agent token.
pub const RATE_LIMIT_PER_MINUTE: usize = 240;

/// Lifecycle status of the loopback MCP server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpStatus {
    pub running: bool,
    pub port: Option<u16>,
    pub url: Option<String>,
    pub error: Option<String>,
}

struct RunningServer {
    port: u16,
    token: CancellationToken,
    shutdown: Option<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
}

/// Owns the running MCP server (if any). Managed once by the desktop shell.
#[derive(Default)]
pub struct McpManager {
    inner: Mutex<Option<RunningServer>>,
    last_error: StdMutex<Option<String>>,
}

impl McpStatus {
    fn running(port: u16) -> Self {
        Self {
            running: true,
            port: Some(port),
            url: Some(mcp_url(port)),
            error: None,
        }
    }
}

/// The endpoint URL for a given port (always loopback).
pub fn mcp_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

fn configured_port(hub: &Hub) -> Option<u16> {
    match settings::get(hub, Scope::Computer, None, PORT_SETTING_KEY) {
        Ok(Some(serde_json::Value::Number(number))) => number
            .as_u64()
            .and_then(|raw| u16::try_from(raw).ok())
            .filter(|port| *port != 0),
        _ => None,
    }
}

fn publish_status(hub: &Hub, status: &McpStatus) {
    hub.events().publish(HubEvent::new(
        hub.clock().now_ms(),
        "mcp.status",
        EntityRef::new("hub", "mcp"),
        json!({
            "running": status.running,
            "port": status.port,
            "url": status.url,
            "error": status.error,
        }),
    ));
}

async fn bind_loopback(preferred: Option<u16>) -> HubResult<tokio::net::TcpListener> {
    if let Some(port) = preferred {
        match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            Ok(listener) => return Ok(listener),
            Err(err) => {
                tracing::warn!(
                    port,
                    error = %err,
                    "preferred MCP port is unavailable; picking an ephemeral port"
                );
            }
        }
    }
    // Port 0: the OS picks a free port on the loopback interface.
    tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|err| HubError::internal(format!("cannot bind loopback MCP port: {err}")))
}

impl McpManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn status(&self, hub: &Arc<Hub>) -> McpStatus {
        let running = self.inner.lock().await;
        if let Some(server) = running.as_ref() {
            return McpStatus::running(server.port);
        }
        let port = crate::blocking(hub.clone(), |hub| Ok(configured_port(hub)))
            .await
            .ok()
            .flatten();
        McpStatus {
            running: false,
            port,
            url: None,
            error: self
                .last_error
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone(),
        }
    }

    /// Start the loopback MCP server if it is not running yet. The chosen
    /// port is persisted in the `hub.port` computer setting.
    pub async fn start(&self, hub: Arc<Hub>) -> HubResult<McpStatus> {
        let mut guard = self.inner.lock().await;
        if let Some(server) = guard.as_ref() {
            return Ok(McpStatus::running(server.port));
        }

        let preferred = crate::blocking(hub.clone(), |hub| Ok(configured_port(hub)))
            .await
            .ok()
            .flatten();
        let listener = match bind_loopback(preferred).await {
            Ok(listener) => listener,
            Err(err) => {
                {
                    let mut last = self
                        .last_error
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    *last = Some(err.to_string());
                }
                let status = McpStatus {
                    running: false,
                    port: preferred,
                    url: None,
                    error: Some(err.to_string()),
                };
                publish_status(&hub, &status);
                return Err(err);
            }
        };
        let addr = listener.local_addr().map_err(|err| {
            HubError::internal(format!("MCP listener has no local address: {err}"))
        })?;
        let port = addr.port();
        if let Err(err) = crate::blocking(hub.clone(), move |hub| {
            settings::set(hub, Scope::Computer, None, PORT_SETTING_KEY, json!(port))
        })
        .await
        {
            tracing::warn!(error = %err, "could not persist the MCP port setting");
        }

        let token = CancellationToken::new();
        let hub_for_service = hub.clone();
        let config = StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true)
            .with_cancellation_token(token.child_token())
            .with_allowed_hosts(["127.0.0.1", "localhost", "[::1]"])
            .with_allowed_origins([
                format!("http://127.0.0.1:{port}"),
                format!("http://localhost:{port}"),
                format!("http://[::1]:{port}"),
            ]);
        let service = StreamableHttpService::new(
            move || Ok(tools::HierarchyMcp::new(hub_for_service.clone())),
            LocalSessionManager::default().into(),
            config,
        );

        let auth_state = auth::AuthState {
            hub: hub.clone(),
            port,
            rate: Arc::new(auth::RateLimiter::new(RATE_LIMIT_PER_MINUTE)),
        };
        let router = Router::new()
            .route_service("/mcp", service)
            .layer(middleware::from_fn_with_state(auth_state, auth::middleware));

        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let result = axum::serve(listener, router)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await;
            if let Err(err) = result {
                tracing::warn!(error = %err, "MCP server stopped with an error");
            }
        });

        *guard = Some(RunningServer {
            port,
            token,
            shutdown: Some(shutdown_tx),
            task,
        });
        {
            let mut last = self
                .last_error
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *last = None;
        }
        let status = McpStatus::running(port);
        tracing::info!(%addr, "MCP server listening");
        publish_status(&hub, &status);
        Ok(status)
    }

    /// Stop the loopback MCP server if it is running.
    pub async fn stop(&self, hub: &Arc<Hub>) -> HubResult<McpStatus> {
        let mut guard = self.inner.lock().await;
        let server = guard.take();
        if let Some(mut server) = server {
            server.token.cancel();
            if let Some(shutdown) = server.shutdown.take() {
                let _ = shutdown.send(());
            }
            if tokio::time::timeout(std::time::Duration::from_secs(3), &mut server.task)
                .await
                .is_err()
            {
                server.task.abort();
            }
            tracing::info!(port = server.port, "MCP server stopped");
        }
        let port = crate::blocking(hub.clone(), |hub| Ok(configured_port(hub)))
            .await
            .ok()
            .flatten();
        let status = McpStatus {
            running: false,
            port,
            url: None,
            error: None,
        };
        publish_status(hub, &status);
        Ok(status)
    }
}
