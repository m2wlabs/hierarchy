//! Compounding shared memory: FTS5 search, secret/PII redaction, scope
//! promotion and automatic lesson extraction after task approval.

use std::str::FromStr;
use std::sync::LazyLock;

use regex::Regex;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::json;

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::hooks::secrets;
use crate::ids::{MemoryId, ProjectId, TaskId, WorkspaceId};
use crate::settings::{self, Scope as SettingScope};
use crate::task::repo as task_repo;

pub const MEMORY_AUTO_EXTRACT_KEY: &str = "memory.auto_extract";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryScope {
    Project,
    Workspace,
    Global,
}

impl MemoryScope {
    pub fn as_str(self) -> &'static str {
        match self {
            MemoryScope::Project => "project",
            MemoryScope::Workspace => "workspace",
            MemoryScope::Global => "global",
        }
    }
}

impl FromStr for MemoryScope {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw {
            "project" => Ok(MemoryScope::Project),
            "workspace" => Ok(MemoryScope::Workspace),
            "global" => Ok(MemoryScope::Global),
            other => Err(format!("unknown memory scope '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryKind {
    Lesson,
    Fix,
    FailurePattern,
    VerifiedSolution,
    Risk,
    ArchitecturalDecision,
    ComplianceNote,
    PolicyException,
}

impl MemoryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            MemoryKind::Lesson => "lesson",
            MemoryKind::Fix => "fix",
            MemoryKind::FailurePattern => "failure_pattern",
            MemoryKind::VerifiedSolution => "verified_solution",
            MemoryKind::Risk => "risk",
            MemoryKind::ArchitecturalDecision => "architectural_decision",
            MemoryKind::ComplianceNote => "compliance_note",
            MemoryKind::PolicyException => "policy_exception",
        }
    }
}

impl FromStr for MemoryKind {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw {
            "lesson" => Ok(MemoryKind::Lesson),
            "fix" => Ok(MemoryKind::Fix),
            "failure_pattern" => Ok(MemoryKind::FailurePattern),
            "verified_solution" => Ok(MemoryKind::VerifiedSolution),
            "risk" => Ok(MemoryKind::Risk),
            "architectural_decision" => Ok(MemoryKind::ArchitecturalDecision),
            "compliance_note" => Ok(MemoryKind::ComplianceNote),
            "policy_exception" => Ok(MemoryKind::PolicyException),
            other => Err(format!("unknown memory kind '{other}'")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MemoryEntry {
    pub id: MemoryId,
    pub workspace_id: Option<String>,
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    pub scope: MemoryScope,
    pub kind: MemoryKind,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
    pub upvotes: i64,
    pub reuse_count: i64,
    pub created_by: Option<String>,
    pub promoted_by: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl MemoryEntry {
    pub fn workspace(&self) -> Option<&str> {
        self.workspace_id.as_deref()
    }

    pub fn project(&self) -> Option<&str> {
        self.project_id.as_deref()
    }
}

#[derive(Debug, Clone)]
pub struct NewMemory {
    pub workspace_id: Option<WorkspaceId>,
    pub project_id: Option<ProjectId>,
    pub task_id: Option<TaskId>,
    pub scope: MemoryScope,
    pub kind: MemoryKind,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
    pub created_by: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct MemoryQuery {
    pub text: Option<String>,
    pub workspace_id: Option<WorkspaceId>,
    pub project_id: Option<ProjectId>,
    pub scope: Option<MemoryScope>,
    pub kind: Option<MemoryKind>,
    pub limit: Option<usize>,
}

const COLUMNS: &str = "id, workspace_id, project_id, task_id, scope, kind, title, body, \
     tags_json, upvotes, reuse_count, created_by, promoted_by, created_at, updated_at";

static EMAIL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap());
static PHONE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:\+?\d{1,3}[-.\s]?)?\(?\d{3}\)?[-.\s]?\d{3}[-.\s]?\d{4}\b").unwrap()
});
static SSN_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d{3}-\d{2}-\d{4}\b").unwrap());

/// Redact secrets (hooks::secrets patterns) and common PII before storing.
pub fn redact_text(text: &str) -> String {
    let without_secrets = secrets::redact(text);
    let without_ssn = SSN_RE.replace_all(&without_secrets, "[REDACTED_SSN]");
    let without_email = EMAIL_RE.replace_all(&without_ssn, "[REDACTED_EMAIL]");
    PHONE_RE
        .replace_all(&without_email, "[REDACTED_PHONE]")
        .into_owned()
}

fn parse_text<T: FromStr<Err = String>>(raw: String) -> rusqlite::Result<T> {
    raw.parse().map_err(|err: String| {
        rusqlite::Error::FromSqlConversionFailure(
            4,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
        )
    })
}

fn entry_from_row(row: &Row<'_>) -> rusqlite::Result<MemoryEntry> {
    Ok(MemoryEntry {
        id: row.get::<_, String>(0)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?,
        workspace_id: row.get(1)?,
        project_id: row.get(2)?,
        task_id: row.get(3)?,
        scope: parse_text(row.get::<_, String>(4)?)?,
        kind: parse_text(row.get::<_, String>(5)?)?,
        title: row.get(6)?,
        body: row.get(7)?,
        tags: serde_json::from_str(&row.get::<_, String>(8)?).unwrap_or_default(),
        upvotes: row.get(9)?,
        reuse_count: row.get(10)?,
        created_by: row.get(11)?,
        promoted_by: row.get(12)?,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

pub fn get_in_conn(conn: &Connection, id: MemoryId) -> HubResult<Option<MemoryEntry>> {
    let sql = format!("SELECT {COLUMNS} FROM memory_entries WHERE id = ?1");
    Ok(conn
        .query_row(&sql, [id.to_string()], entry_from_row)
        .optional()?)
}

pub fn get(hub: &Hub, id: MemoryId) -> HubResult<MemoryEntry> {
    hub.db()
        .read(|conn| get_in_conn(conn, id))?
        .ok_or_else(|| HubError::MemoryNotFound { id: id.to_string() })
}

pub fn entry_json(entry: &MemoryEntry) -> serde_json::Value {
    json!({
        "id": entry.id.to_string(),
        "workspace_id": entry.workspace_id,
        "project_id": entry.project_id,
        "task_id": entry.task_id,
        "scope": entry.scope.as_str(),
        "kind": entry.kind.as_str(),
        "title": entry.title,
        "body": entry.body,
        "tags": entry.tags,
        "upvotes": entry.upvotes,
        "reuse_count": entry.reuse_count,
        "created_by": entry.created_by,
        "promoted_by": entry.promoted_by,
        "created_at": entry.created_at,
        "updated_at": entry.updated_at,
    })
}

fn fields_match(entry: &MemoryEntry, query: &MemoryQuery) -> bool {
    if let Some(scope) = query.scope
        && entry.scope != scope
    {
        return false;
    }
    if let Some(kind) = query.kind
        && entry.kind != kind
    {
        return false;
    }
    if let Some(ws) = query.workspace_id {
        let ws = ws.to_string();
        if entry.scope != MemoryScope::Global && entry.workspace_id.as_deref() != Some(ws.as_str())
        {
            return false;
        }
    }
    if let Some(project) = query.project_id {
        let project = project.to_string();
        if entry.scope == MemoryScope::Project
            && entry.project_id.as_deref() != Some(project.as_str())
        {
            return false;
        }
    }
    true
}

fn scope_rank(entry: &MemoryEntry) -> f64 {
    match entry.scope {
        MemoryScope::Project => 3.0,
        MemoryScope::Workspace => 2.0,
        MemoryScope::Global => 1.0,
    }
}

fn fts_query_text(raw: &str) -> Option<String> {
    let tokens: Vec<String> = raw
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|token| !token.is_empty())
        .map(|token| format!("\"{}\"", token.replace('"', "\"\"")))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" OR "))
    }
}

fn ranked_search(hub: &Hub, query: &MemoryQuery) -> HubResult<Vec<MemoryEntry>> {
    let limit = query.limit.unwrap_or(25).clamp(1, 100) as i64;
    let text = query
        .text
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let fts = text.and_then(fts_query_text);

    let mut entries: Vec<(MemoryEntry, f64)> = if let Some(match_expr) = fts {
        hub.db()
            .read(|conn| {
                let sql = "SELECT m.id, m.workspace_id, m.project_id, m.task_id, m.scope, m.kind,
                        m.title, m.body, m.tags_json, m.upvotes, m.reuse_count, m.created_by,
                        m.promoted_by, m.created_at, m.updated_at, bm25(memory_fts)
                 FROM memory_entries m
                 JOIN memory_fts ON memory_fts.rowid = m.rowid
                 WHERE memory_fts MATCH ?1
                 ORDER BY bm25(memory_fts) LIMIT 500";
                let mut stmt = conn.prepare(sql)?;
                let rows = stmt.query_map([match_expr.as_str()], |row| {
                    let entry = entry_from_row(row)?;
                    let bm25: f64 = row.get(15)?;
                    Ok((entry, bm25))
                })?;
                let collected = rows.collect::<Result<Vec<_>, rusqlite::Error>>()?;
                Ok(collected)
            })?
            .into_iter()
            .filter(|(entry, _)| fields_match(entry, query))
            .map(|(entry, bm25)| {
                let score = -bm25
                    + entry.upvotes as f64 * 0.75
                    + entry.reuse_count as f64 * 0.35
                    + scope_rank(&entry);
                (entry, score)
            })
            .collect()
    } else {
        let sql = format!(
            "SELECT {COLUMNS} FROM memory_entries ORDER BY updated_at DESC, id DESC LIMIT 500"
        );
        hub.db()
            .read(|conn| {
                let mut stmt = conn.prepare(&sql)?;
                let rows = stmt.query_map([], entry_from_row)?;
                let collected = rows.collect::<Result<Vec<_>, rusqlite::Error>>()?;
                Ok(collected)
            })?
            .into_iter()
            .filter(|entry| fields_match(entry, query))
            .map(|entry| {
                let score = entry.upvotes as f64 * 0.75
                    + entry.reuse_count as f64 * 0.35
                    + scope_rank(&entry);
                (entry, score)
            })
            .collect()
    };

    entries.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.0.updated_at.cmp(&a.0.updated_at))
            .then_with(|| a.0.id.to_string().cmp(&b.0.id.to_string()))
    });
    Ok(entries
        .into_iter()
        .take(limit as usize)
        .map(|(entry, _)| entry)
        .collect())
}

/// List memory entries without incrementing reuse counts.
pub fn list_memory(hub: &Hub, query: &MemoryQuery) -> HubResult<Vec<MemoryEntry>> {
    let mut query = query.clone();
    query.text = None;
    ranked_search(hub, &query)
}

/// Search memory ranked by BM25, upvotes, reuse and scope priority. Returning a
/// result marks it as reused so promotion heuristics have real usage data.
pub fn query_memory(hub: &Hub, query: &MemoryQuery) -> HubResult<Vec<MemoryEntry>> {
    let entries = ranked_search(hub, query)?;
    if entries.is_empty() {
        return Ok(entries);
    }
    let ids: Vec<String> = entries.iter().map(|entry| entry.id.to_string()).collect();
    let now = hub.clock().now_ms();
    let first_ws = entries.iter().find_map(|entry| entry.workspace_id.clone());
    hub.db().write(|tx| {
        for id in &ids {
            tx.execute(
                "UPDATE memory_entries SET reuse_count = reuse_count + 1, updated_at = ?2 WHERE id = ?1",
                params![id, now],
            )?;
        }
        let mut entry = AuditEntry::new(now, crate::audit::ActorType::System, "memory.reused", "memory")
            .entity_id(ids[0].clone())
            .payload(json!({ "count": ids.len(), "ids": ids }));
        if let Some(ws) = first_ws.as_deref().and_then(|value| value.parse::<WorkspaceId>().ok()) {
            entry = entry.workspace(ws);
        }
        audit::append(tx, entry)?;
        Ok(())
    })?;
    // Reflect the increment in the returned DTOs.
    let mut entries = entries;
    for entry in &mut entries {
        entry.reuse_count += 1;
    }
    Ok(entries)
}

pub fn create_memory(hub: &Hub, input: NewMemory, actor: &Actor) -> HubResult<MemoryEntry> {
    let title = redact_text(input.title.trim());
    let body = redact_text(input.body.trim());
    if title.is_empty() || title.chars().count() > 240 {
        return Err(HubError::InvalidInput {
            field: Some("title".into()),
            message: "memory title must be 1-240 characters".into(),
        });
    }
    if body.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("body".into()),
            message: "memory body must not be empty".into(),
        });
    }
    if body.chars().count() > 20_000 {
        return Err(HubError::InvalidInput {
            field: Some("body".into()),
            message: "memory body must be 20,000 characters or less".into(),
        });
    }
    let tags: Vec<String> = input
        .tags
        .into_iter()
        .map(|tag| redact_text(tag.trim()))
        .filter(|tag| !tag.is_empty())
        .collect();

    // Resolve scope references and fail closed when required references are missing.
    let mut workspace_id = input.workspace_id.map(|id| id.to_string());
    let mut project_id = input.project_id.map(|id| id.to_string());
    if let Some(project) = &project_id {
        let project_id_typed: ProjectId = project.parse().map_err(|_| HubError::InvalidInput {
            field: Some("project_id".into()),
            message: "not a valid project id".into(),
        })?;
        let ws: Option<Option<String>> = hub.db().read(|conn| {
            Ok(conn
                .query_row(
                    "SELECT workspace_id FROM projects WHERE id = ?1",
                    [project_id_typed.to_string()],
                    |row| row.get::<_, Option<String>>(0),
                )
                .optional()?)
        })?;
        let Some(Some(ws)) = ws else {
            return Err(HubError::ProjectNotFound {
                id: project_id_typed.to_string(),
            });
        };
        workspace_id = Some(ws);
    }
    match input.scope {
        MemoryScope::Project => {
            if project_id.is_none() {
                return Err(HubError::InvalidInput {
                    field: Some("project_id".into()),
                    message: "project-scoped memory needs a project_id".into(),
                });
            }
        }
        MemoryScope::Workspace => {
            if workspace_id.is_none() {
                return Err(HubError::InvalidInput {
                    field: Some("workspace_id".into()),
                    message: "workspace-scoped memory needs a workspace_id".into(),
                });
            }
            project_id = None;
        }
        MemoryScope::Global => {
            workspace_id = None;
            project_id = None;
        }
    }
    if let Some(ws) = &workspace_id {
        let ws_typed: WorkspaceId = ws.parse().map_err(|_| HubError::InvalidInput {
            field: Some("workspace_id".into()),
            message: "not a valid workspace id".into(),
        })?;
        let exists: Option<i64> = hub.db().read(|conn| {
            Ok(conn
                .query_row(
                    "SELECT 1 FROM workspaces WHERE id = ?1",
                    [ws_typed.to_string()],
                    |row| row.get(0),
                )
                .optional()?)
        })?;
        if exists.is_none() {
            return Err(HubError::WorkspaceNotFound {
                id: ws_typed.to_string(),
            });
        }
    }
    let task_id = input.task_id.map(|id| id.to_string());
    let created_by = input
        .created_by
        .filter(|value| !value.trim().is_empty())
        .or_else(|| actor.id_str().map(str::to_string));
    let id = MemoryId::new();
    let now = hub.clock().now_ms();
    let tags_json =
        serde_json::to_string(&tags).map_err(|err| HubError::internal(err.to_string()))?;
    let tags_json_for_audit = tags_json.clone();

    let entry = hub.db().write(|tx| {
        tx.execute(
            "INSERT INTO memory_entries
                (id, workspace_id, project_id, task_id, scope, kind, title, body, tags_json,
                 upvotes, reuse_count, created_by, promoted_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, 0, ?10, NULL, ?11, ?11)",
            params![
                id.to_string(),
                workspace_id,
                project_id,
                task_id,
                input.scope.as_str(),
                input.kind.as_str(),
                title,
                body,
                tags_json,
                created_by,
                now
            ],
        )?;
        let mut audit_entry = AuditEntry::new(
            now,
            actor.kind.audit_type(),
            "memory.created",
            "memory",
        )
        .entity_id(id.to_string())
        .payload(json!({
            "scope": input.scope.as_str(),
            "kind": input.kind.as_str(),
            "title": title,
            "tags": serde_json::from_str::<serde_json::Value>(&tags_json_for_audit).unwrap_or(json!([])),
        }));
        if let Some(actor_id) = actor.id_str() {
            audit_entry = audit_entry.actor(actor_id);
        }
        if let Some(ws) = workspace_id
            .as_deref()
            .and_then(|value| value.parse::<WorkspaceId>().ok())
        {
            audit_entry = audit_entry.workspace(ws);
        }
        if let Some(project) = project_id
            .as_deref()
            .and_then(|value| value.parse::<ProjectId>().ok())
        {
            audit_entry = audit_entry.project(project);
        }
        audit::append(tx, audit_entry)?;
        get_in_conn(tx, id)?.ok_or_else(|| HubError::MemoryNotFound { id: id.to_string() })
    })?;

    let mut event = HubEvent::new(
        now,
        "memory.created",
        EntityRef::new("memory", id.to_string()),
        entry_json(&entry),
    );
    if let Some(ws) = &entry.workspace_id {
        event = event.workspace(ws.clone());
    }
    if let Some(project) = &entry.project_id {
        event = event.project(project.clone());
    }
    hub.events().publish(event);
    Ok(entry)
}

pub fn upvote_memory(hub: &Hub, id: MemoryId, actor: &Actor) -> HubResult<MemoryEntry> {
    let now = hub.clock().now_ms();
    let entry = hub.db().write(|tx| {
        let changed = tx.execute(
            "UPDATE memory_entries SET upvotes = upvotes + 1, updated_at = ?2 WHERE id = ?1",
            params![id.to_string(), now],
        )?;
        if changed == 0 {
            return Err(HubError::MemoryNotFound { id: id.to_string() });
        }
        let mut audit_entry =
            AuditEntry::new(now, actor.kind.audit_type(), "memory.upvoted", "memory")
                .entity_id(id.to_string())
                .payload(json!({ "memory_id": id.to_string() }));
        if let Some(actor_id) = actor.id_str() {
            audit_entry = audit_entry.actor(actor_id);
        }
        audit::append(tx, audit_entry)?;
        get_in_conn(tx, id)?.ok_or_else(|| HubError::MemoryNotFound { id: id.to_string() })
    })?;
    let mut event = HubEvent::new(
        now,
        "memory.upvoted",
        EntityRef::new("memory", id.to_string()),
        json!({ "id": id.to_string(), "upvotes": entry.upvotes }),
    );
    if let Some(ws) = &entry.workspace_id {
        event = event.workspace(ws.clone());
    }
    if let Some(project) = &entry.project_id {
        event = event.project(project.clone());
    }
    hub.events().publish(event);
    Ok(entry)
}

pub fn promote_memory(hub: &Hub, id: MemoryId, actor: &Actor) -> HubResult<MemoryEntry> {
    let now = hub.clock().now_ms();
    let entry = hub.db().write(|tx| {
        let existing = get_in_conn(tx, id)?.ok_or_else(|| HubError::MemoryNotFound {
            id: id.to_string(),
        })?;
        let (from, to) = match existing.scope {
            MemoryScope::Project => (MemoryScope::Project, MemoryScope::Workspace),
            MemoryScope::Workspace => (MemoryScope::Workspace, MemoryScope::Global),
            MemoryScope::Global => {
                return Err(HubError::InvalidInput {
                    field: Some("scope".into()),
                    message: "global memory cannot be promoted further".into(),
                });
            }
        };
        let title = redact_text(&existing.title);
        let body = redact_text(&existing.body);
        let promoted_by = actor.id_str().map(str::to_string);
        tx.execute(
            "UPDATE memory_entries
             SET scope = ?2, project_id = CASE WHEN ?2 = 'workspace' THEN NULL ELSE project_id END,
                 task_id = NULL, workspace_id = CASE WHEN ?2 = 'global' THEN NULL ELSE workspace_id END,
                 title = ?3, body = ?4, promoted_by = ?5, updated_at = ?6
             WHERE id = ?1",
            params![
                id.to_string(),
                to.as_str(),
                title,
                body,
                promoted_by,
                now
            ],
        )?;
        let mut audit_entry = AuditEntry::new(
            now,
            actor.kind.audit_type(),
            "memory.promoted",
            "memory",
        )
        .entity_id(id.to_string())
        .payload(json!({
            "memory_id": id.to_string(),
            "from": from.as_str(),
            "to": to.as_str(),
        }));
        if let Some(actor_id) = actor.id_str() {
            audit_entry = audit_entry.actor(actor_id);
        }
        if let Some(ws) = existing
            .workspace_id
            .as_deref()
            .and_then(|value| value.parse::<WorkspaceId>().ok())
        {
            audit_entry = audit_entry.workspace(ws);
        }
        if let Some(project) = existing
            .project_id
            .as_deref()
            .and_then(|value| value.parse::<ProjectId>().ok())
        {
            audit_entry = audit_entry.project(project);
        }
        audit::append(tx, audit_entry)?;
        get_in_conn(tx, id)?.ok_or_else(|| HubError::MemoryNotFound { id: id.to_string() })
    })?;
    let mut event = HubEvent::new(
        now,
        "memory.promoted",
        EntityRef::new("memory", id.to_string()),
        entry_json(&entry),
    );
    if let Some(ws) = &entry.workspace_id {
        event = event.workspace(ws.clone());
    }
    if let Some(project) = &entry.project_id {
        event = event.project(project.clone());
    }
    hub.events().publish(event);
    Ok(entry)
}

pub fn delete_memory(hub: &Hub, id: MemoryId, actor: &Actor) -> HubResult<()> {
    let now = hub.clock().now_ms();
    let existing = hub.db().write(|tx| {
        let existing =
            get_in_conn(tx, id)?.ok_or_else(|| HubError::MemoryNotFound { id: id.to_string() })?;
        tx.execute("DELETE FROM memory_entries WHERE id = ?1", [id.to_string()])?;
        let mut audit_entry =
            AuditEntry::new(now, actor.kind.audit_type(), "memory.deleted", "memory")
                .entity_id(id.to_string())
                .payload(json!({ "memory_id": id.to_string(), "title": existing.title }));
        if let Some(actor_id) = actor.id_str() {
            audit_entry = audit_entry.actor(actor_id);
        }
        if let Some(ws) = existing
            .workspace_id
            .as_deref()
            .and_then(|value| value.parse::<WorkspaceId>().ok())
        {
            audit_entry = audit_entry.workspace(ws);
        }
        if let Some(project) = existing
            .project_id
            .as_deref()
            .and_then(|value| value.parse::<ProjectId>().ok())
        {
            audit_entry = audit_entry.project(project);
        }
        audit::append(tx, audit_entry)?;
        Ok(existing)
    })?;
    let mut event = HubEvent::new(
        now,
        "memory.deleted",
        EntityRef::new("memory", id.to_string()),
        json!({ "id": id.to_string() }),
    );
    if let Some(ws) = &existing.workspace_id {
        event = event.workspace(ws.clone());
    }
    if let Some(project) = &existing.project_id {
        event = event.project(project.clone());
    }
    hub.events().publish(event);
    Ok(())
}

/// Automatic lesson extraction after `task.approved`. Respects the workspace
/// `memory.auto_extract` setting (default on) and never duplicates a lesson.
pub fn extract_lesson_for_approved_task(
    hub: &Hub,
    task_id: TaskId,
) -> HubResult<Option<MemoryEntry>> {
    let (project_id, _status) = hub
        .db()
        .read(|conn| task_repo::project_of_task(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    let workspace_id = hub
        .db()
        .read(|conn| {
            Ok(conn
                .query_row(
                    "SELECT workspace_id FROM projects WHERE id = ?1",
                    [project_id.to_string()],
                    |row| row.get::<_, String>(0),
                )
                .optional()?)
        })?
        .ok_or_else(|| HubError::ProjectNotFound {
            id: project_id.to_string(),
        })?;
    let enabled = settings::get(
        hub,
        SettingScope::Workspace,
        Some(&workspace_id),
        MEMORY_AUTO_EXTRACT_KEY,
    )?
    .and_then(|value| value.as_bool())
    .unwrap_or(true);
    if !enabled {
        return Ok(None);
    }
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    let existing: Option<String> = hub.db().read(|conn| {
        Ok(conn
            .query_row(
                "SELECT id FROM memory_entries WHERE task_id = ?1 AND kind = 'lesson' LIMIT 1",
                [task_id.to_string()],
                |row| row.get(0),
            )
            .optional()?)
    })?;
    if existing.is_some() {
        return Ok(None);
    }
    let workspace_uuid: WorkspaceId = workspace_id
        .parse()
        .map_err(|_| HubError::internal("project workspace id is not a valid workspace id"))?;
    let summary = task
        .description
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("Task \"{}\" was approved and merged.", task.title));
    let entry = create_memory(
        hub,
        NewMemory {
            workspace_id: Some(workspace_uuid),
            project_id: Some(project_id),
            task_id: Some(task_id),
            scope: MemoryScope::Project,
            kind: MemoryKind::Lesson,
            title: format!("Lesson: {}", task.title),
            body: format!(
                "Verified outcome for \"{}\". {}\n\nReview history and evidence are stored in the Evidence Vault.",
                task.title, summary
            ),
            tags: vec!["auto-extracted".into(), "approved-task".into()],
            created_by: Some("hub".into()),
        },
        &Actor::system(),
    )?;
    Ok(Some(entry))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::FakeClock;
    use crate::db::Db;
    use crate::plan;
    use crate::project::{self, NewProject};
    use crate::security::{MemoryStore, Secret};
    use crate::workspace::{self, CreateWorkspace};
    use std::sync::Arc;

    fn test_hub() -> (tempfile::TempDir, Hub) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open_in_memory(&Secret::new([31u8; 32])).unwrap();
        db.migrate(1_000).unwrap();
        (
            dir,
            Hub::new(
                db,
                Arc::new(FakeClock::new(10_000)),
                Box::new(MemoryStore::new()),
                std::env::temp_dir(),
            ),
        )
    }

    fn setup_project(hub: &Hub) -> (WorkspaceId, ProjectId) {
        let ws = workspace::create(
            hub,
            CreateWorkspace {
                name: "ws".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let repo = tempfile::tempdir().unwrap();
        let out = std::process::Command::new("git")
            .current_dir(repo.path())
            .args(["init", "-q", "-b", "main"])
            .output()
            .unwrap();
        assert!(out.status.success());
        let out = std::process::Command::new("git")
            .current_dir(repo.path())
            .args([
                "-c",
                "user.email=t@example.com",
                "-c",
                "user.name=T",
                "commit",
                "--allow-empty",
                "-m",
                "init",
            ])
            .output()
            .unwrap();
        assert!(out.status.success());
        let project = project::create(
            hub,
            NewProject {
                workspace_id: ws.id,
                name: "proj".into(),
                repo_path: repo.path().to_string_lossy().into_owned(),
                base_branch: None,
            },
        )
        .unwrap();
        std::mem::forget(repo);
        (ws.id, project.id)
    }

    #[test]
    fn redacts_secrets_and_pii_before_storing() {
        let (_tmp, hub) = test_hub();
        let (ws_id, project_id) = setup_project(&hub);
        let entry = create_memory(
            &hub,
            NewMemory {
                workspace_id: Some(ws_id),
                project_id: Some(project_id),
                task_id: None,
                scope: MemoryScope::Project,
                kind: MemoryKind::Fix,
                title: "Fix token leak AKIAIOSFODNN7EXAMPLE".into(),
                body: "Contact alice@example.com or 555-123-4567; key api_key = \"supersecretvalue123456\"".into(),
                tags: vec!["secret".into()],
                created_by: None,
            },
            &Actor::human(),
        )
        .unwrap();
        assert!(!entry.title.contains("AKIAIOSFODNN7EXAMPLE"));
        assert!(entry.title.contains("[REDACTED]"));
        assert!(!entry.body.contains("alice@example.com"));
        assert!(!entry.body.contains("555-123-4567"));
        assert!(!entry.body.contains("supersecretvalue123456"));
        assert!(entry.body.contains("[REDACTED_EMAIL]"));
        assert!(entry.body.contains("[REDACTED_PHONE]"));
        let raw: String = hub
            .db()
            .read(|conn| {
                Ok(conn.query_row(
                    "SELECT title || body FROM memory_entries WHERE id = ?1",
                    [entry.id.to_string()],
                    |row| row.get(0),
                )?)
            })
            .unwrap();
        assert!(!raw.contains("alice@example.com"));
        assert!(!raw.contains("AKIAIOSFODNN7EXAMPLE"));
    }

    #[test]
    fn fts_search_scope_priority_and_promotion() {
        let (_tmp, hub) = test_hub();
        let (ws_id, project_id) = setup_project(&hub);
        let project_entry = create_memory(
            &hub,
            NewMemory {
                workspace_id: Some(ws_id),
                project_id: Some(project_id),
                task_id: None,
                scope: MemoryScope::Project,
                kind: MemoryKind::Risk,
                title: "Postgres migration pitfall".into(),
                body: "Always run migrations inside a transaction.".into(),
                tags: vec!["db".into()],
                created_by: None,
            },
            &Actor::human(),
        )
        .unwrap();
        let global_entry = create_memory(
            &hub,
            NewMemory {
                workspace_id: None,
                project_id: None,
                task_id: None,
                scope: MemoryScope::Global,
                kind: MemoryKind::Lesson,
                title: "Postgres pitfalls".into(),
                body: "Check locks before altering tables.".into(),
                tags: vec!["db".into()],
                created_by: None,
            },
            &Actor::human(),
        )
        .unwrap();

        let results = query_memory(
            &hub,
            &MemoryQuery {
                text: Some("Postgres pitfall".into()),
                workspace_id: Some(ws_id),
                project_id: Some(project_id),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].id, project_entry.id);
        assert_eq!(results[0].reuse_count, 1);
        assert_eq!(results[1].id, global_entry.id);

        let upvoted = upvote_memory(&hub, global_entry.id, &Actor::human()).unwrap();
        assert_eq!(upvoted.upvotes, 1);

        let promoted = promote_memory(&hub, project_entry.id, &Actor::human()).unwrap();
        assert_eq!(promoted.scope, MemoryScope::Workspace);
        assert!(promoted.project_id.is_none());
        assert_eq!(promoted.promoted_by.as_deref(), Some("local-owner"));
        let promoted = promote_memory(&hub, project_entry.id, &Actor::human()).unwrap();
        assert_eq!(promoted.scope, MemoryScope::Global);
        assert!(promoted.workspace_id.is_none());
        assert!(promote_memory(&hub, project_entry.id, &Actor::human()).is_err());

        delete_memory(&hub, global_entry.id, &Actor::human()).unwrap();
        let remaining = list_memory(&hub, &MemoryQuery::default()).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, project_entry.id);
    }

    #[test]
    fn auto_extract_respects_workspace_setting_and_dedupes() {
        let (_tmp, hub) = test_hub();
        let (ws_id, project_id) = setup_project(&hub);
        settings::set(
            &hub,
            SettingScope::Workspace,
            Some(&ws_id.to_string()),
            MEMORY_AUTO_EXTRACT_KEY,
            json!(false),
        )
        .unwrap();
        let draft: plan::PlanDraft =
            serde_json::from_str(include_str!("../fixtures/plan-v1.json")).unwrap();
        let imported = plan::import(&hub, project_id, draft).unwrap();
        plan::lock(&hub, imported.plan_version_id, "owner").unwrap();
        let task: TaskId = hub
            .db()
            .read(|conn| {
                Ok(
                    conn.query_row("SELECT id FROM tasks ORDER BY ordinal LIMIT 1", [], |row| {
                        row.get::<_, String>(0)
                    })?,
                )
            })
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            extract_lesson_for_approved_task(&hub, task)
                .unwrap()
                .is_none()
        );

        settings::set(
            &hub,
            SettingScope::Workspace,
            Some(&ws_id.to_string()),
            MEMORY_AUTO_EXTRACT_KEY,
            json!(true),
        )
        .unwrap();
        let first = extract_lesson_for_approved_task(&hub, task)
            .unwrap()
            .unwrap();
        assert_eq!(first.kind, MemoryKind::Lesson);
        assert!(
            extract_lesson_for_approved_task(&hub, task)
                .unwrap()
                .is_none()
        );
    }
}
