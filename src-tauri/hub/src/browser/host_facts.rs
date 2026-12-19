//! Host-verified provenance (`BrowserHostFacts`) & Phase 3 Evidence Vault integration (B7).
//!
//! Written EXCLUSIVELY by the Rust Hub into the append-only `browser_host_facts` table
//! (protected by `BEFORE UPDATE`/`BEFORE DELETE` SQLite abort triggers). Agents can
//! never forge or edit these facts.

use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::HubResult;
use crate::events::{EntityRef, HubEvent};
use crate::evidence::vault;
use crate::evidence::{EvidenceKind, store as evidence_store};
use crate::ids::{ArtifactId, BrowserFactId, BrowserSessionId, TaskId};

use super::policy::redact_url_query;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BrowserHostFactRow {
    pub id: BrowserFactId,
    pub session_id: BrowserSessionId,
    pub task_id: Option<TaskId>,
    pub attempt_id: Option<String>,
    pub step_index: i64,
    pub event_kind: String,
    pub origin: Option<String>,
    pub url_redacted: Option<String>,
    pub status_code: Option<i64>,
    pub block_reason: Option<String>,
    pub vault_artifact_id: Option<String>,
    pub vault_sha256: Option<String>,
    pub console_error_delta: i64,
    pub failed_request_delta: i64,
    pub details_json: String,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
pub struct RecordFactInput {
    pub session_id: BrowserSessionId,
    pub task_id: Option<TaskId>,
    pub attempt_id: Option<String>,
    pub step_index: i64,
    pub event_kind: &'static str,
    pub origin: Option<String>,
    pub url: Option<String>,
    pub status_code: Option<i64>,
    pub block_reason: Option<String>,
    pub vault_artifact_id: Option<String>,
    pub vault_sha256: Option<String>,
    pub console_error_delta: i64,
    pub failed_request_delta: i64,
    pub details: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BrowserHostFactsSummary {
    pub total_facts: usize,
    pub visited_origins: Vec<String>,
    pub blocked_origins: Vec<String>,
    pub declined_origins: Vec<String>,
    pub console_error_count: i64,
    pub failed_request_count: i64,
    pub verified_screenshot_shas: Vec<String>,
    pub facts: Vec<BrowserHostFactRow>,
}

/// Append a tamper-evident host fact row and broadcast `browser.host_facts_recorded`.
pub fn record_fact(hub: &Hub, input: RecordFactInput) -> HubResult<BrowserHostFactRow> {
    let id = BrowserFactId::new();
    let now = hub.clock().now_ms();
    let url_redacted = input.url.as_deref().map(redact_url_query);
    let details_json = serde_json::to_string(&input.details).unwrap_or_else(|_| "{}".to_string());

    let row = BrowserHostFactRow {
        id,
        session_id: input.session_id,
        task_id: input.task_id,
        attempt_id: input.attempt_id,
        step_index: input.step_index,
        event_kind: input.event_kind.to_string(),
        origin: input.origin,
        url_redacted,
        status_code: input.status_code,
        block_reason: input.block_reason,
        vault_artifact_id: input.vault_artifact_id,
        vault_sha256: input.vault_sha256,
        console_error_delta: input.console_error_delta,
        failed_request_delta: input.failed_request_delta,
        details_json,
        created_at: now,
    };

    hub.db().write(|tx| {
        tx.execute(
            "INSERT INTO browser_host_facts
                (id, session_id, task_id, attempt_id, step_index, event_kind, origin,
                 url_redacted, status_code, block_reason, vault_artifact_id, vault_sha256,
                 console_error_delta, failed_request_delta, details_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                row.id.to_string(),
                row.session_id.to_string(),
                row.task_id.map(|t| t.to_string()),
                row.attempt_id,
                row.step_index,
                row.event_kind,
                row.origin,
                row.url_redacted,
                row.status_code,
                row.block_reason,
                row.vault_artifact_id,
                row.vault_sha256,
                row.console_error_delta,
                row.failed_request_delta,
                row.details_json,
                row.created_at,
            ],
        )?;
        audit::append(
            tx,
            AuditEntry::new(
                now,
                ActorType::System,
                "browser.host_fact_recorded",
                "browser_session",
            )
            .entity_id(row.session_id.to_string())
            .payload(json!({
                "factId": row.id.to_string(),
                "eventKind": row.event_kind,
                "origin": row.origin,
                "blockReason": row.block_reason,
                "vaultSha256": row.vault_sha256,
            })),
        )?;
        Ok(())
    })?;

    hub.events().publish(HubEvent::new(
        now,
        "browser.host_facts_recorded",
        EntityRef::new("browser_session", row.session_id.to_string()),
        json!({
            "factId": row.id.to_string(),
            "sessionId": row.session_id.to_string(),
            "taskId": row.task_id.map(|t| t.to_string()),
            "eventKind": row.event_kind,
            "origin": row.origin,
            "url": row.url_redacted,
            "vaultArtifactId": row.vault_artifact_id,
            "vaultSha256": row.vault_sha256,
            "consoleErrorDelta": row.console_error_delta,
            "failedRequestDelta": row.failed_request_delta,
        }),
    ));

    Ok(row)
}

/// Store a masked screenshot directly into Phase 3's encrypted Evidence Vault
/// (`AES-256-GCM` with `vault-key`), record a `browser_host_facts` provenance row,
/// and optionally post a verified `EvidenceKind::Screenshot` onto `task_id` when
/// `attach_to_task_id` + valid `fencing_token` are provided.
#[allow(clippy::too_many_arguments)]
pub fn store_verified_screenshot(
    hub: &Hub,
    session_id: BrowserSessionId,
    step_index: i64,
    url: &str,
    origin: Option<String>,
    width: u32,
    height: u32,
    masked_png: &[u8],
    label: Option<&str>,
    console_error_delta: i64,
    failed_request_delta: i64,
    total_console_errors: u32,
    total_failed_requests: u32,
    attach_to_task: Option<(TaskId, &Actor, i64)>,
) -> HubResult<VerifiedScreenshotReceipt> {
    let stored = vault::put(hub, masked_png)?;
    let now = hub.clock().now_ms();
    let redacted_url = redact_url_query(url);
    let safe_label = label
        .map(|s| s.trim().chars().take(80).collect::<String>())
        .filter(|s| !s.is_empty());
    let filename = Some(format!(
        "browser-{}.png",
        safe_label
            .as_deref()
            .unwrap_or("screenshot")
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
    ));

    let mut artifact_id: Option<ArtifactId> = None;
    let mut evidence_id: Option<String> = None;
    let task_id = attach_to_task.map(|(tid, _, _)| tid);

    if let Some((tid, actor, fencing_token)) = attach_to_task {
        // First record the tamper-evident host provenance row so the Phase 3 anti-fake
        // validator sees `hub_browser_verified` immediately when `post_evidence` runs!
        let _fact = record_fact(
            hub,
            RecordFactInput {
                session_id,
                task_id: Some(tid),
                attempt_id: None,
                step_index,
                event_kind: "screenshot",
                origin: origin.clone(),
                url: Some(redacted_url.clone()),
                status_code: None,
                block_reason: None,
                vault_artifact_id: None,
                vault_sha256: Some(stored.sha256.clone()),
                console_error_delta,
                failed_request_delta,
                details: json!({
                    "width": width,
                    "height": height,
                    "label": safe_label,
                    "provenance": "hub_browser_verified",
                    "consoleErrors": total_console_errors,
                    "failedRequests": total_failed_requests,
                }),
            },
        )?;

        use base64::Engine as _;
        let payload = json!({
            "provenance": "hub_browser_verified",
            "session_id": session_id.to_string(),
            "url": redacted_url,
            "viewport": { "width": width, "height": height },
            "label": safe_label,
            "console_error_count": total_console_errors,
            "failed_request_count": total_failed_requests,
        });
        let ev = evidence_store::post_evidence_with_artifact(
            hub,
            tid,
            actor,
            fencing_token,
            EvidenceKind::Screenshot,
            payload,
            Some(evidence_store::EvidenceArtifactInput {
                filename: filename.clone(),
                mime: "image/png".into(),
                data_base64: base64::engine::general_purpose::STANDARD.encode(masked_png),
            }),
        )?;
        evidence_id = Some(ev.id.to_string());
        if let Ok(Some(art)) = hub
            .db()
            .read(|conn| vault::artifact_for_evidence(conn, &ev.id.to_string()))
        {
            artifact_id = Some(art.id);
        }
    } else {
        // Record provenance even when not yet attached to a task.
        let _fact = record_fact(
            hub,
            RecordFactInput {
                session_id,
                task_id,
                attempt_id: None,
                step_index,
                event_kind: "screenshot",
                origin: origin.clone(),
                url: Some(redacted_url.clone()),
                status_code: None,
                block_reason: None,
                vault_artifact_id: None,
                vault_sha256: Some(stored.sha256.clone()),
                console_error_delta,
                failed_request_delta,
                details: json!({
                    "width": width,
                    "height": height,
                    "label": safe_label,
                    "provenance": "hub_browser_verified",
                    "consoleErrors": total_console_errors,
                    "failedRequests": total_failed_requests,
                }),
            },
        )?;
    }

    Ok(VerifiedScreenshotReceipt {
        artifact_id: artifact_id.map(|id| id.to_string()),
        evidence_id,
        sha256: stored.sha256,
        size_bytes: stored.size_bytes,
        width,
        height,
        url: redacted_url,
        provenance: "hub_browser_verified".into(),
        created_at: now,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifiedScreenshotReceipt {
    pub artifact_id: Option<String>,
    pub evidence_id: Option<String>,
    pub sha256: String,
    pub size_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub url: String,
    pub provenance: String,
    pub created_at: i64,
}

/// Verify whether a screenshot SHA-256 was genuinely produced by the Hub's browser
/// screenshot pipeline (`browser_host_facts`). Used by Phase 3 Anti-Fake Validator!
pub fn has_verified_browser_screenshot_sha(hub: &Hub, sha256: &str) -> HubResult<bool> {
    hub.db().read(|conn| {
        let count: i64 = conn.query_row(
            "SELECT count(*) FROM browser_host_facts
             WHERE event_kind = 'screenshot' AND vault_sha256 = ?1",
            [sha256],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    })
}

/// Summarize all tamper-evident host facts for a session or task (used by UI and
/// `require_clean_browser_check` Phase 3 hook rule).
pub fn list_host_facts(
    hub: &Hub,
    task_id: Option<TaskId>,
    session_id: Option<BrowserSessionId>,
) -> HubResult<BrowserHostFactsSummary> {
    let rows = hub.db().read(|conn| {
        let mut sql = String::from(
            "SELECT id, session_id, task_id, attempt_id, step_index, event_kind, origin,
                    url_redacted, status_code, block_reason, vault_artifact_id, vault_sha256,
                    console_error_delta, failed_request_delta, details_json, created_at
             FROM browser_host_facts WHERE 1=1",
        );
        let mut params_vec: Vec<String> = Vec::new();
        if let Some(tid) = task_id {
            params_vec.push(tid.to_string());
            sql.push_str(&format!(" AND task_id = ?{}", params_vec.len()));
        }
        if let Some(sid) = session_id {
            params_vec.push(sid.to_string());
            sql.push_str(&format!(" AND session_id = ?{}", params_vec.len()));
        }
        sql.push_str(" ORDER BY created_at ASC, step_index ASC");
        let mut stmt = conn.prepare(&sql)?;
        let out = stmt
            .query_map(rusqlite::params_from_iter(params_vec.iter()), fact_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(out)
    })?;

    Ok(summarize_facts(rows))
}

/// Query browser cleanliness for a task directly inside an open SQLite connection
/// (used by the deterministic Phase 3 hook `require_clean_browser_check`).
pub fn task_browser_health_in_conn(
    conn: &rusqlite::Connection,
    task_id: TaskId,
) -> HubResult<(
    i64, /* fact_count */
    i64, /* console_errors */
    i64, /* failed_requests */
)> {
    let row: Option<(i64, i64, i64)> = conn
        .query_row(
            "SELECT count(*),
                    coalesce(sum(console_error_delta), 0),
                    coalesce(sum(failed_request_delta), 0)
             FROM browser_host_facts
             WHERE task_id = ?1",
            [task_id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(row.unwrap_or((0, 0, 0)))
}

fn summarize_facts(facts: Vec<BrowserHostFactRow>) -> BrowserHostFactsSummary {
    let mut visited = Vec::new();
    let mut blocked = Vec::new();
    let mut declined = Vec::new();
    let mut shas = Vec::new();
    let mut console_errors = 0i64;
    let mut failed_requests = 0i64;

    for row in &facts {
        console_errors += row.console_error_delta;
        failed_requests += row.failed_request_delta;
        if let Some(origin) = &row.origin {
            match row.event_kind.as_str() {
                "navigation" | "action" | "screenshot" if !visited.contains(origin) => {
                    visited.push(origin.clone());
                }
                "blocked" if !blocked.contains(origin) => {
                    blocked.push(origin.clone());
                }
                "permission_declined" if !declined.contains(origin) => {
                    declined.push(origin.clone());
                }
                _ => {}
            }
        }
        if let Some(sha) = &row.vault_sha256
            && !shas.contains(sha)
        {
            shas.push(sha.clone());
        }
    }

    BrowserHostFactsSummary {
        total_facts: facts.len(),
        visited_origins: visited,
        blocked_origins: blocked,
        declined_origins: declined,
        console_error_count: console_errors,
        failed_request_count: failed_requests,
        verified_screenshot_shas: shas,
        facts,
    }
}

fn fact_from_row(row: &Row<'_>) -> rusqlite::Result<BrowserHostFactRow> {
    let parse_id = |col: usize, err: uuid::Error| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, Box::new(err))
    };
    Ok(BrowserHostFactRow {
        id: row
            .get::<_, String>(0)?
            .parse()
            .map_err(|e| parse_id(0, e))?,
        session_id: row
            .get::<_, String>(1)?
            .parse()
            .map_err(|e| parse_id(1, e))?,
        task_id: row
            .get::<_, Option<String>>(2)?
            .map(|s| s.parse())
            .transpose()
            .map_err(|e| parse_id(2, e))?,
        attempt_id: row.get(3)?,
        step_index: row.get(4)?,
        event_kind: row.get(5)?,
        origin: row.get(6)?,
        url_redacted: row.get(7)?,
        status_code: row.get(8)?,
        block_reason: row.get(9)?,
        vault_artifact_id: row.get(10)?,
        vault_sha256: row.get(11)?,
        console_error_delta: row.get(12)?,
        failed_request_delta: row.get(13)?,
        details_json: row.get(14)?,
        created_at: row.get(15)?,
    })
}
