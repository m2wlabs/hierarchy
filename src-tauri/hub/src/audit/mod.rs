//! Append-only, hash-chained audit log.
//!
//! Every state mutation writes its audit row inside the same transaction
//! (decision D10). The chain makes silent edits detectable; database triggers
//! make them impossible through SQL.

pub mod chain;

use std::str::FromStr;

use rusqlite::{
    Connection, OptionalExtension, Row, Transaction, params, params_from_iter,
    types::Value as SqlValue,
};
use serde_json::Value;

use crate::error::{HubError, HubResult};
use crate::ids::{AuditId, ProjectId, WorkspaceId};

pub use chain::{CanonicalRecord, GENESIS_PREV_HASH, compute_hash};

/// Who performed the action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorType {
    Human,
    Agent,
    System,
    Policy,
}

impl ActorType {
    pub fn as_str(self) -> &'static str {
        match self {
            ActorType::Human => "human",
            ActorType::Agent => "agent",
            ActorType::System => "system",
            ActorType::Policy => "policy",
        }
    }
}

impl FromStr for ActorType {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "human" => Ok(ActorType::Human),
            "agent" => Ok(ActorType::Agent),
            "system" => Ok(ActorType::System),
            "policy" => Ok(ActorType::Policy),
            other => Err(format!("unknown actor type '{other}'")),
        }
    }
}

/// A row to append. `ts` comes from the caller's [`crate::Clock`].
#[derive(Debug, Clone)]
pub struct AuditEntry {
    pub ts: i64,
    pub actor_type: ActorType,
    pub actor_id: Option<String>,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<String>,
    pub workspace_id: Option<WorkspaceId>,
    pub project_id: Option<ProjectId>,
    pub payload: Value,
}

impl AuditEntry {
    pub fn new(
        ts: i64,
        actor_type: ActorType,
        action: impl Into<String>,
        entity_type: impl Into<String>,
    ) -> Self {
        Self {
            ts,
            actor_type,
            actor_id: None,
            action: action.into(),
            entity_type: entity_type.into(),
            entity_id: None,
            workspace_id: None,
            project_id: None,
            payload: Value::Object(Default::default()),
        }
    }

    pub fn entity_id(mut self, id: impl Into<String>) -> Self {
        self.entity_id = Some(id.into());
        self
    }

    pub fn actor(mut self, id: impl Into<String>) -> Self {
        self.actor_id = Some(id.into());
        self
    }

    pub fn workspace(mut self, id: WorkspaceId) -> Self {
        self.workspace_id = Some(id);
        self
    }

    pub fn project(mut self, id: ProjectId) -> Self {
        self.project_id = Some(id);
        self
    }

    pub fn payload(mut self, payload: Value) -> Self {
        self.payload = payload;
        self
    }
}

/// A stored audit row.
#[derive(Debug, Clone, PartialEq)]
pub struct AuditRecord {
    pub seq: i64,
    pub id: AuditId,
    pub ts: i64,
    pub actor_type: ActorType,
    pub actor_id: Option<String>,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<String>,
    pub workspace_id: Option<WorkspaceId>,
    pub project_id: Option<ProjectId>,
    pub payload: Value,
    pub prev_hash: String,
    pub hash: String,
}

/// Filters for [`list`]. All are combined with AND.
#[derive(Debug, Clone, Default)]
pub struct AuditFilter {
    pub workspace_id: Option<WorkspaceId>,
    pub project_id: Option<ProjectId>,
    pub entity_type: Option<String>,
    pub entity_id: Option<String>,
    pub action: Option<String>,
    pub actor_type: Option<ActorType>,
    pub after_seq: Option<i64>,
    pub before_seq: Option<i64>,
}

/// Offset pagination. `limit` is capped at [`MAX_PAGE_SIZE`].
#[derive(Debug, Clone, Copy)]
pub struct Page {
    pub limit: u32,
    pub offset: u32,
}

pub const MAX_PAGE_SIZE: u32 = 500;

/// Inclusive sequence range for [`verify_chain`]; `None` means unbounded.
#[derive(Debug, Clone, Copy, Default)]
pub struct AuditRange {
    pub from_seq: Option<i64>,
    pub to_seq: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyReport {
    pub ok: bool,
    /// Number of rows examined, including the first bad one.
    pub checked: i64,
    pub first_bad_seq: Option<i64>,
}

const RECORD_COLUMNS: &str = "seq, id, ts, actor_type, actor_id, action, entity_type, entity_id, \
     workspace_id, project_id, payload_json, prev_hash, hash";

/// Append one record to the chain.
///
/// Must be called with the caller's open transaction (D10); the previous hash
/// is read and the new row inserted under the same `BEGIN IMMEDIATE` lock, so
/// concurrent appends cannot fork the chain.
pub fn append(tx: &Transaction<'_>, entry: AuditEntry) -> HubResult<AuditRecord> {
    let prev_hash: Option<String> = tx
        .query_row(
            "SELECT hash FROM audit_log ORDER BY seq DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let prev_hash = prev_hash.unwrap_or_else(|| GENESIS_PREV_HASH.to_string());

    let id = AuditId::new();
    let payload = redact(entry.payload);
    let workspace_id = entry.workspace_id.map(|id| id.to_string());
    let project_id = entry.project_id.map(|id| id.to_string());

    let canonical = CanonicalRecord {
        id: &id.to_string(),
        ts: entry.ts,
        actor_type: entry.actor_type.as_str(),
        actor_id: entry.actor_id.as_deref(),
        action: &entry.action,
        entity_type: &entry.entity_type,
        entity_id: entry.entity_id.as_deref(),
        workspace_id: workspace_id.as_deref(),
        project_id: project_id.as_deref(),
        payload: &payload,
    };
    let payload_json =
        serde_json::to_string(&payload).map_err(|err| HubError::internal(err.to_string()))?;
    let hash = compute_hash(&prev_hash, &canonical.to_bytes());

    tx.execute(
        "INSERT INTO audit_log
            (id, ts, actor_type, actor_id, action, entity_type, entity_id,
             workspace_id, project_id, payload_json, prev_hash, hash)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            id.to_string(),
            entry.ts,
            entry.actor_type.as_str(),
            entry.actor_id,
            entry.action,
            entry.entity_type,
            entry.entity_id,
            workspace_id,
            project_id,
            payload_json,
            prev_hash,
            hash,
        ],
    )?;

    Ok(AuditRecord {
        seq: tx.last_insert_rowid(),
        id,
        ts: entry.ts,
        actor_type: entry.actor_type,
        actor_id: entry.actor_id,
        action: entry.action,
        entity_type: entry.entity_type,
        entity_id: entry.entity_id,
        workspace_id: entry.workspace_id,
        project_id: entry.project_id,
        payload,
        prev_hash,
        hash,
    })
}

/// List records matching `filter`, newest first, with offset pagination.
pub fn list(conn: &Connection, filter: &AuditFilter, page: Page) -> HubResult<Vec<AuditRecord>> {
    let mut args = Vec::new();
    let where_clause = filter_clause(filter, &mut args);
    let limit = page.limit.min(MAX_PAGE_SIZE);
    args.push(SqlValue::Integer(i64::from(limit)));
    args.push(SqlValue::Integer(i64::from(page.offset)));

    let sql = format!(
        "SELECT {RECORD_COLUMNS} FROM audit_log{where_clause} ORDER BY seq DESC LIMIT ?{} OFFSET ?{}",
        args.len() - 1,
        args.len()
    );
    let mut stmt = conn.prepare(&sql)?;
    let records = stmt
        .query_map(params_from_iter(args), record_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(records)
}

/// Count records matching `filter`.
pub fn count(conn: &Connection, filter: &AuditFilter) -> HubResult<i64> {
    let mut args = Vec::new();
    let where_clause = filter_clause(filter, &mut args);
    let sql = format!("SELECT count(*) FROM audit_log{where_clause}");
    Ok(conn.query_row(&sql, params_from_iter(args), |row| row.get(0))?)
}

/// Verify the hash chain over `range`.
///
/// Linkage is checked even when `from_seq` is set: the hash of the record
/// immediately before the range seeds the expected `prev_hash`.
pub fn verify_chain(conn: &Connection, range: AuditRange) -> HubResult<VerifyReport> {
    let mut expected_prev = match range.from_seq {
        Some(from) => conn
            .query_row(
                "SELECT hash FROM audit_log WHERE seq < ?1 ORDER BY seq DESC LIMIT 1",
                [from],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .unwrap_or_else(|| GENESIS_PREV_HASH.to_string()),
        None => GENESIS_PREV_HASH.to_string(),
    };

    let mut args = Vec::new();
    let mut conditions = Vec::new();
    if let Some(from) = range.from_seq {
        args.push(SqlValue::Integer(from));
        conditions.push(format!("seq >= ?{}", args.len()));
    }
    if let Some(to) = range.to_seq {
        args.push(SqlValue::Integer(to));
        conditions.push(format!("seq <= ?{}", args.len()));
    }
    let where_clause = if conditions.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", conditions.join(" AND "))
    };

    let sql = format!("SELECT {RECORD_COLUMNS} FROM audit_log{where_clause} ORDER BY seq");
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query(params_from_iter(args))?;

    let mut checked = 0i64;
    while let Some(row) = rows.next()? {
        checked += 1;
        let seq: i64 = row.get(0)?;
        let record = record_from_row(row)?;

        let id = record.id.to_string();
        let workspace = record.workspace_id.map(|id| id.to_string());
        let project = record.project_id.map(|id| id.to_string());
        let canonical = CanonicalRecord {
            id: &id,
            ts: record.ts,
            actor_type: record.actor_type.as_str(),
            actor_id: record.actor_id.as_deref(),
            action: &record.action,
            entity_type: &record.entity_type,
            entity_id: record.entity_id.as_deref(),
            workspace_id: workspace.as_deref(),
            project_id: project.as_deref(),
            payload: &record.payload,
        };

        let linked = record.prev_hash == expected_prev;
        let intact = record.hash == compute_hash(&expected_prev, &canonical.to_bytes());
        if !linked || !intact {
            return Ok(VerifyReport {
                ok: false,
                checked,
                first_bad_seq: Some(seq),
            });
        }
        expected_prev = record.hash;
    }

    Ok(VerifyReport {
        ok: true,
        checked,
        first_bad_seq: None,
    })
}

/// Rows checked by [`verify_chain_tail`] at startup.
pub const DEFAULT_TAIL_LEN: i64 = 1_000;

/// Verify the last `limit` records. Used at boot; a full verify is on demand.
pub fn verify_chain_tail(conn: &Connection, limit: i64) -> HubResult<VerifyReport> {
    let max_seq: Option<i64> =
        conn.query_row("SELECT max(seq) FROM audit_log", [], |row| row.get(0))?;
    let from_seq = max_seq.map(|max| (max - limit + 1).max(1));
    verify_chain(
        conn,
        AuditRange {
            from_seq,
            to_seq: None,
        },
    )
}

fn record_from_row(row: &Row<'_>) -> rusqlite::Result<AuditRecord> {
    let payload_json: String = row.get(10)?;
    Ok(AuditRecord {
        seq: row.get(0)?,
        id: parse_id(row.get::<_, String>(1)?, 1)?,
        ts: row.get(2)?,
        actor_type: row
            .get::<_, String>(3)?
            .parse()
            .map_err(|err: String| text_conversion_error(3, err))?,
        actor_id: row.get(4)?,
        action: row.get(5)?,
        entity_type: row.get(6)?,
        entity_id: row.get(7)?,
        workspace_id: row
            .get::<_, Option<String>>(8)?
            .map(|raw| parse_id(raw, 8))
            .transpose()?,
        project_id: row
            .get::<_, Option<String>>(9)?
            .map(|raw| parse_id(raw, 9))
            .transpose()?,
        payload: serde_json::from_str(&payload_json).map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(
                10,
                rusqlite::types::Type::Text,
                Box::new(err),
            )
        })?,
        prev_hash: row.get(11)?,
        hash: row.get(12)?,
    })
}

fn parse_id<T>(raw: String, column: usize) -> rusqlite::Result<T>
where
    T: FromStr<Err = uuid::Error>,
{
    raw.parse().map_err(|err| conversion_error(column, err))
}

fn conversion_error(
    column: usize,
    err: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(err))
}

fn text_conversion_error(column: usize, err: String) -> rusqlite::Error {
    conversion_error(
        column,
        std::io::Error::new(std::io::ErrorKind::InvalidData, err),
    )
}

fn filter_clause(filter: &AuditFilter, args: &mut Vec<SqlValue>) -> String {
    let mut conditions = Vec::new();
    let mut push = |column: &str, value: SqlValue| {
        args.push(value);
        conditions.push(format!("{column} = ?{}", args.len()));
    };

    if let Some(id) = filter.workspace_id {
        push("workspace_id", id.to_string().into());
    }
    if let Some(id) = filter.project_id {
        push("project_id", id.to_string().into());
    }
    if let Some(value) = &filter.entity_type {
        push("entity_type", SqlValue::Text(value.clone()));
    }
    if let Some(value) = &filter.entity_id {
        push("entity_id", SqlValue::Text(value.clone()));
    }
    if let Some(value) = &filter.action {
        push("action", SqlValue::Text(value.clone()));
    }
    if let Some(value) = filter.actor_type {
        push("actor_type", SqlValue::Text(value.as_str().to_string()));
    }
    if let Some(seq) = filter.after_seq {
        args.push(SqlValue::Integer(seq));
        conditions.push(format!("seq > ?{}", args.len()));
    }
    if let Some(seq) = filter.before_seq {
        args.push(SqlValue::Integer(seq));
        conditions.push(format!("seq < ?{}", args.len()));
    }

    if conditions.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", conditions.join(" AND "))
    }
}

const REDACTED: &str = "***";

/// Conservative secret redaction for audit payloads.
///
/// Key names that suggest credentials are replaced wholesale, and string
/// values that look like common key formats are replaced. This is
/// defence-in-depth: secrets should never be put in an audit payload at all.
pub fn redact(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| {
                    if is_sensitive_key(&key) {
                        (key, Value::String(REDACTED.to_string()))
                    } else {
                        (key, redact(value))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(redact).collect()),
        Value::String(text) if looks_like_secret(&text) => Value::String(REDACTED.to_string()),
        other => other,
    }
}

fn is_sensitive_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    const MARKERS: &[&str] = &[
        "token",
        "secret",
        "password",
        "passwd",
        "api_key",
        "apikey",
        "api-key",
        "authorization",
        "private_key",
        "credential",
    ];
    MARKERS.iter().any(|marker| key.contains(marker))
}

fn looks_like_secret(text: &str) -> bool {
    let text = text.trim();
    const PREFIXES: &[&str] = &[
        "sk-", "sk_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "xoxb-", "xoxp-", "xoxa-", "xoxr-",
        "xoxs-", "AKIA", "Bearer ",
    ];
    if PREFIXES.iter().any(|prefix| text.starts_with(prefix)) {
        return true;
    }
    // PEM private key blocks.
    if text.contains("BEGIN ") && text.contains("PRIVATE KEY-----") {
        return true;
    }
    // Compact JWT: three dot-separated base64url segments starting with eyJ.
    text.starts_with("eyJ") && text.matches('.').count() == 2
}

#[cfg(test)]
mod coverage_tests;
#[cfg(test)]
mod tests;
