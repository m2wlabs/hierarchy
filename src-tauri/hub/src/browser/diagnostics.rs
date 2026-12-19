//! Redacted browser console, exception, and network diagnostics ring buffers (B7).
//!
//! Captures CDP `Runtime.consoleAPICalled`, `Runtime.exceptionThrown`, `Log.entryAdded`,
//! `Network.requestWillBeSent`, `Network.responseReceived`, and `Network.loadingFailed`.
//!
//! Mandatory Rust-side redaction pipeline:
//! * Strips sensitive headers (`Cookie`, `Set-Cookie`, `Authorization`, `Proxy-Authorization`,
//!   `X-Api-Key`, `X-Auth-Token`).
//! * Redacts sensitive query parameters (`token`, `key`, `secret`, `auth`, `code`, `session`,
//!   `password`, `jwt`, `sig`).
//! * Runs Phase 3's `hooks::secrets::scan` over console messages to scrub leaked credentials
//!   before anything is returned to an agent or UI.

use std::collections::{BTreeMap, HashMap, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::hooks::secrets;

use super::policy::redact_url_query;

pub const MAX_CONSOLE_ENTRIES: usize = 200;
pub const MAX_NETWORK_ENTRIES: usize = 200;

const SENSITIVE_HEADERS: &[&str] = &[
    "cookie",
    "set-cookie",
    "authorization",
    "proxy-authorization",
    "x-api-key",
    "x-auth-token",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConsoleEntry {
    pub level: String,
    pub text: String,
    pub source: String,
    pub ts: i64,
    pub uncaught: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NetworkEntry {
    pub request_id: String,
    pub method: String,
    pub url: String,
    pub status: Option<u16>,
    pub failed: bool,
    pub error_text: Option<String>,
    pub resource_type: Option<String>,
    pub request_headers: BTreeMap<String, String>,
    pub response_headers: BTreeMap<String, String>,
    pub ts: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DiagnosticsFilter {
    pub console_levels: Option<Vec<String>>,
    pub failed_network_only: bool,
    pub clear: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DiagnosticsSnapshot {
    pub console: Vec<ConsoleEntry>,
    pub network: Vec<NetworkEntry>,
    pub console_error_count: u32,
    pub uncaught_exception_count: u32,
    pub failed_request_count: u32,
}

#[derive(Debug, Default)]
pub struct DiagnosticsBuffer {
    console: VecDeque<ConsoleEntry>,
    network: VecDeque<NetworkEntry>,
    network_index: HashMap<String, usize>,
    pub total_console_errors: u32,
    pub total_uncaught_exceptions: u32,
    pub total_failed_requests: u32,
    last_reported_console_errors: u32,
    last_reported_failed_requests: u32,
}

impl DiagnosticsBuffer {
    pub fn push_console(
        &mut self,
        level: &str,
        raw_text: &str,
        source: &str,
        ts: i64,
        uncaught: bool,
    ) {
        let lvl = level.trim().to_ascii_lowercase();
        let text = redact_console_text(raw_text);
        if lvl == "error" || uncaught {
            self.total_console_errors = self.total_console_errors.saturating_add(1);
        }
        if uncaught {
            self.total_uncaught_exceptions = self.total_uncaught_exceptions.saturating_add(1);
        }
        if self.console.len() >= MAX_CONSOLE_ENTRIES {
            self.console.pop_front();
        }
        self.console.push_back(ConsoleEntry {
            level: lvl,
            text,
            source: source.to_string(),
            ts,
            uncaught,
        });
    }

    pub fn record_request(&mut self, params: &Value, ts: i64) {
        let Some(req_id) = params.get("requestId").and_then(Value::as_str) else {
            return;
        };
        let req = params.get("request");
        let method = req
            .and_then(|r| r.get("method"))
            .and_then(Value::as_str)
            .unwrap_or("GET")
            .to_string();
        let raw_url = req
            .and_then(|r| r.get("url"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let url = redact_url_query(raw_url);
        let headers = redact_headers(req.and_then(|r| r.get("headers")));
        let resource_type = params
            .get("type")
            .and_then(Value::as_str)
            .map(str::to_string);

        if self.network.len() >= MAX_NETWORK_ENTRIES
            && let Some(evicted) = self.network.pop_front()
        {
            self.network_index.remove(&evicted.request_id);
            for idx in self.network_index.values_mut() {
                *idx = idx.saturating_sub(1);
            }
        }
        let idx = self.network.len();
        self.network.push_back(NetworkEntry {
            request_id: req_id.to_string(),
            method,
            url,
            status: None,
            failed: false,
            error_text: None,
            resource_type,
            request_headers: headers,
            response_headers: BTreeMap::new(),
            ts,
        });
        self.network_index.insert(req_id.to_string(), idx);
    }

    pub fn record_response(&mut self, params: &Value) {
        let Some(req_id) = params.get("requestId").and_then(Value::as_str) else {
            return;
        };
        let Some(resp) = params.get("response") else {
            return;
        };
        let status = resp
            .get("status")
            .and_then(Value::as_u64)
            .and_then(|v| u16::try_from(v).ok());
        let resp_headers = redact_headers(resp.get("headers"));
        let is_err = status.is_some_and(|s| s >= 400);

        if let Some(&idx) = self.network_index.get(req_id)
            && let Some(entry) = self.network.get_mut(idx)
        {
            let was_failed = entry.failed;
            entry.status = status;
            entry.response_headers = resp_headers;
            if is_err {
                entry.failed = true;
                if !was_failed {
                    self.total_failed_requests = self.total_failed_requests.saturating_add(1);
                }
            }
        }
    }

    pub fn record_loading_failed(&mut self, params: &Value) {
        let Some(req_id) = params.get("requestId").and_then(Value::as_str) else {
            return;
        };
        let error_text = params
            .get("errorText")
            .and_then(Value::as_str)
            .unwrap_or("net::ERR_FAILED")
            .to_string();
        let canceled = params
            .get("canceled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if canceled {
            return;
        }
        if let Some(&idx) = self.network_index.get(req_id)
            && let Some(entry) = self.network.get_mut(idx)
        {
            let was_failed = entry.failed;
            entry.failed = true;
            entry.error_text = Some(error_text);
            if !was_failed {
                self.total_failed_requests = self.total_failed_requests.saturating_add(1);
            }
        }
    }

    /// Consume incremental error counts since the last host-fact step checkpoint.
    pub fn take_error_deltas(&mut self) -> (i64, i64) {
        let c_delta = self
            .total_console_errors
            .saturating_sub(self.last_reported_console_errors) as i64;
        let n_delta = self
            .total_failed_requests
            .saturating_sub(self.last_reported_failed_requests) as i64;
        self.last_reported_console_errors = self.total_console_errors;
        self.last_reported_failed_requests = self.total_failed_requests;
        (c_delta, n_delta)
    }

    pub fn snapshot(&mut self, filter: &DiagnosticsFilter) -> DiagnosticsSnapshot {
        let levels: Option<Vec<String>> = filter
            .console_levels
            .as_ref()
            .map(|lvls| lvls.iter().map(|l| l.trim().to_ascii_lowercase()).collect());
        let console: Vec<ConsoleEntry> = self
            .console
            .iter()
            .filter(|entry| {
                levels
                    .as_ref()
                    .is_none_or(|allowed| allowed.iter().any(|l| l == &entry.level))
            })
            .cloned()
            .collect();
        let network: Vec<NetworkEntry> = self
            .network
            .iter()
            .filter(|entry| !filter.failed_network_only || entry.failed)
            .cloned()
            .collect();

        let out = DiagnosticsSnapshot {
            console,
            network,
            console_error_count: self.total_console_errors,
            uncaught_exception_count: self.total_uncaught_exceptions,
            failed_request_count: self.total_failed_requests,
        };
        if filter.clear {
            self.console.clear();
            self.network.clear();
            self.network_index.clear();
        }
        out
    }

    /// Ingest a raw CDP event into the diagnostics ring buffers.
    pub fn ingest_cdp_event(&mut self, method: &str, params: &Value, ts: i64) {
        match method {
            "Runtime.consoleAPICalled" => {
                let level = params.get("type").and_then(Value::as_str).unwrap_or("log");
                let text = params
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|args| {
                        args.iter()
                            .filter_map(|a| {
                                a.get("value")
                                    .map(|v| match v {
                                        Value::String(s) => s.clone(),
                                        Value::Null => "null".into(),
                                        other => other.to_string(),
                                    })
                                    .or_else(|| {
                                        a.get("description")
                                            .and_then(Value::as_str)
                                            .map(str::to_string)
                                    })
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                self.push_console(level, &text, "console", ts, false);
            }
            "Runtime.exceptionThrown" => {
                let details = params.get("exceptionDetails");
                let text = details
                    .and_then(|d| {
                        d.get("exception")
                            .and_then(|e| e.get("description"))
                            .and_then(Value::as_str)
                            .or_else(|| d.get("text").and_then(Value::as_str))
                    })
                    .unwrap_or("Uncaught exception");
                self.push_console("error", text, "exception", ts, true);
            }
            "Log.entryAdded" => {
                if let Some(entry) = params.get("entry") {
                    let level = entry.get("level").and_then(Value::as_str).unwrap_or("info");
                    let text = entry.get("text").and_then(Value::as_str).unwrap_or("");
                    let source = entry
                        .get("source")
                        .and_then(Value::as_str)
                        .unwrap_or("browser");
                    self.push_console(level, text, source, ts, false);
                }
            }
            "Network.requestWillBeSent" => self.record_request(params, ts),
            "Network.responseReceived" => self.record_response(params),
            "Network.loadingFailed" => self.record_loading_failed(params),
            _ => {}
        }
    }
}

/// Strip sensitive headers (`Cookie`, `Authorization`, `X-Api-Key`, etc.) from a CDP header map.
pub fn redact_headers(value: Option<&Value>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(obj) = value.and_then(Value::as_object) else {
        return out;
    };
    for (k, v) in obj {
        let lower = k.to_ascii_lowercase();
        if SENSITIVE_HEADERS.contains(&lower.as_str()) {
            continue;
        }
        if let Some(s) = v.as_str() {
            out.insert(k.clone(), s.chars().take(512).collect());
        }
    }
    out
}

/// Scrub any secret patterns (bearer tokens, API keys, passwords, and Phase 3's
/// `hooks::secrets::scan` signatures) from console text unconditionally.
pub fn redact_console_text(raw: &str) -> String {
    let mut text: String = raw.chars().take(2048).collect();
    for pattern in [
        r"(?i)(bearer\s+)[A-Za-z0-9._\-+/=]{8,}",
        r"(?i)((?:api[_-]?key|token|secret|password|authorization)\s*[:=]\s*)[^\s,;'\x22]{4,}",
        r"\bsk-[A-Za-z0-9_\-]{12,}\b",
        r"\bgh[pousr]_[A-Za-z0-9]{16,}\b",
        r"\bAIza[0-9A-Za-z\-_]{20,}\b",
    ] {
        if let Ok(re) = regex::Regex::new(pattern) {
            text = re.replace_all(&text, "[REDACTED_SECRET]").into_owned();
        }
    }
    // Fail closed if Phase 3's scanner still finds a secret pattern.
    if !secrets::scan(&text).is_empty() {
        return "[REDACTED: console message contained a detected secret]".to_string();
    }
    text
}
