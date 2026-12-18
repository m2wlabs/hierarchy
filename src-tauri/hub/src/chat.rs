//! Isolated-context chat engine and streaming replies for Group Chat and
//! Side Questions. Every message mirrors into the human-visible conversation,
//! while each agent context only receives messages targeted at it.

use std::str::FromStr;
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Value, json};

use crate::Hub;
use crate::actor::Actor;
use crate::agents::{self, Agent, AgentStatus};
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::hooks::secrets;
use crate::ids::{AgentId, ConversationId, MessageId, ProjectId, TaskId, WorkspaceId};
use crate::memory::{self, MemoryQuery};
use crate::providers::TierRole;
use crate::providers::router::{self, RouteContext};
use crate::providers::transport::{ChatMessage, ModelRequest, ModelStreamEvent};
use crate::tier::Tier;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationKind {
    GroupChat,
    SideQuestion,
    Direct,
}

impl ConversationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ConversationKind::GroupChat => "group_chat",
            ConversationKind::SideQuestion => "side_question",
            ConversationKind::Direct => "direct",
        }
    }
}

impl FromStr for ConversationKind {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw {
            "group_chat" => Ok(ConversationKind::GroupChat),
            "side_question" => Ok(ConversationKind::SideQuestion),
            "direct" => Ok(ConversationKind::Direct),
            other => Err(format!("unknown conversation kind '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderKind {
    Human,
    Agent,
    System,
}

impl SenderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SenderKind::Human => "human",
            SenderKind::Agent => "agent",
            SenderKind::System => "system",
        }
    }
}

impl FromStr for SenderKind {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw {
            "human" => Ok(SenderKind::Human),
            "agent" => Ok(SenderKind::Agent),
            "system" => Ok(SenderKind::System),
            other => Err(format!("unknown sender kind '{other}'")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Conversation {
    pub id: ConversationId,
    pub project_id: ProjectId,
    pub title: String,
    pub kind: ConversationKind,
    pub task_id: Option<TaskId>,
    pub status: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct Message {
    pub id: MessageId,
    pub conversation_id: ConversationId,
    pub sender_kind: SenderKind,
    pub sender_id: Option<String>,
    pub sender_name: String,
    pub sender_tier: Option<String>,
    pub target_agent_id: Option<String>,
    pub body: String,
    pub workflow: Value,
    pub attachments: Vec<Value>,
    pub model_used: Option<String>,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewMessage {
    pub conversation_id: ConversationId,
    pub body: String,
    pub sender_name: Option<String>,
    pub target_agent_id: Option<String>,
    pub workflow: Option<Value>,
    pub attachments: Option<Vec<Value>>,
    pub model_used: Option<String>,
    pub tokens_in: i64,
    pub tokens_out: i64,
}

impl NewMessage {
    pub fn new(conversation_id: ConversationId, body: impl Into<String>) -> Self {
        Self {
            conversation_id,
            body: body.into(),
            sender_name: None,
            target_agent_id: None,
            workflow: None,
            attachments: None,
            model_used: None,
            tokens_in: 0,
            tokens_out: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GenerateReplyInput {
    pub conversation_id: ConversationId,
    pub agent_id: AgentId,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AgentContext {
    pub conversation_id: ConversationId,
    pub agent_id: AgentId,
    pub agent_name: String,
    pub system: String,
    pub messages: Vec<ChatMessage>,
}

const CONVERSATION_COLUMNS: &str =
    "id, project_id, title, kind, task_id, status, created_at, updated_at";
const MESSAGE_COLUMNS: &str = "id, conversation_id, sender_kind, sender_id, sender_name, \
     sender_tier, target_agent_id, body, workflow_json, attachments_json, model_used, tokens_in, \
     tokens_out, created_at";

fn parse_enum<T: FromStr<Err = String>>(raw: String, column: usize) -> rusqlite::Result<T> {
    raw.parse().map_err(|err: String| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
        )
    })
}

fn conversation_from_row(row: &Row<'_>) -> rusqlite::Result<Conversation> {
    Ok(Conversation {
        id: row.get::<_, String>(0)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?,
        project_id: row.get::<_, String>(1)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(err))
        })?,
        title: row.get(2)?,
        kind: parse_enum(row.get::<_, String>(3)?, 3)?,
        task_id: match row.get::<_, Option<String>>(4)? {
            Some(raw) => Some(raw.parse().map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    4,
                    rusqlite::types::Type::Text,
                    Box::new(err),
                )
            })?),
            None => None,
        },
        status: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn message_from_row(row: &Row<'_>) -> rusqlite::Result<Message> {
    let workflow_raw: String = row.get(8)?;
    let attachments_raw: String = row.get(9)?;
    Ok(Message {
        id: row.get::<_, String>(0)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?,
        conversation_id: row.get::<_, String>(1)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(err))
        })?,
        sender_kind: parse_enum(row.get::<_, String>(2)?, 2)?,
        sender_id: row.get(3)?,
        sender_name: row.get(4)?,
        sender_tier: row.get(5)?,
        target_agent_id: row.get(6)?,
        body: row.get(7)?,
        workflow: serde_json::from_str(&workflow_raw).unwrap_or_else(|_| json!({})),
        attachments: serde_json::from_str(&attachments_raw).unwrap_or_default(),
        model_used: row.get(10)?,
        tokens_in: row.get(11)?,
        tokens_out: row.get(12)?,
        created_at: row.get(13)?,
    })
}

pub fn conversation_json(conversation: &Conversation) -> Value {
    json!({
        "id": conversation.id.to_string(),
        "project_id": conversation.project_id.to_string(),
        "title": conversation.title,
        "kind": conversation.kind.as_str(),
        "task_id": conversation.task_id.map(|id| id.to_string()),
        "status": conversation.status,
        "created_at": conversation.created_at,
        "updated_at": conversation.updated_at,
    })
}

pub fn message_json(message: &Message) -> Value {
    json!({
        "id": message.id.to_string(),
        "conversation_id": message.conversation_id.to_string(),
        "sender_kind": message.sender_kind.as_str(),
        "sender_id": message.sender_id,
        "sender_name": message.sender_name,
        "sender_tier": message.sender_tier,
        "target_agent_id": message.target_agent_id,
        "body": message.body,
        "workflow": message.workflow,
        "attachments": message.attachments,
        "model_used": message.model_used,
        "tokens_in": message.tokens_in,
        "tokens_out": message.tokens_out,
        "created_at": message.created_at,
    })
}

fn get_conversation_in_conn(
    conn: &Connection,
    id: ConversationId,
) -> HubResult<Option<Conversation>> {
    let sql = format!("SELECT {CONVERSATION_COLUMNS} FROM conversations WHERE id = ?1");
    Ok(conn
        .query_row(&sql, [id.to_string()], conversation_from_row)
        .optional()?)
}

pub fn get_conversation(hub: &Hub, id: ConversationId) -> HubResult<Conversation> {
    hub.db()
        .read(|conn| get_conversation_in_conn(conn, id))?
        .ok_or_else(|| HubError::ConversationNotFound { id: id.to_string() })
}

fn get_message_in_conn(conn: &Connection, id: MessageId) -> HubResult<Option<Message>> {
    let sql = format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE id = ?1");
    Ok(conn
        .query_row(&sql, [id.to_string()], message_from_row)
        .optional()?)
}

fn project_workspace(hub: &Hub, project_id: ProjectId) -> HubResult<WorkspaceId> {
    let raw: Option<String> = hub.db().read(|conn| {
        Ok(conn
            .query_row(
                "SELECT workspace_id FROM projects WHERE id = ?1",
                [project_id.to_string()],
                |row| row.get(0),
            )
            .optional()?)
    })?;
    let raw = raw.ok_or_else(|| HubError::ProjectNotFound {
        id: project_id.to_string(),
    })?;
    raw.parse::<WorkspaceId>()
        .map_err(|_| HubError::internal("project workspace id is invalid"))
}

pub fn list_conversations(hub: &Hub, project_id: ProjectId) -> HubResult<Vec<Conversation>> {
    hub.db().read(|conn| {
        let sql = format!(
            "SELECT {CONVERSATION_COLUMNS} FROM conversations
             WHERE project_id = ?1 AND status = 'active'
             ORDER BY updated_at DESC, created_at DESC, id DESC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map([project_id.to_string()], conversation_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
}

pub fn create_conversation(
    hub: &Hub,
    project_id: ProjectId,
    kind: ConversationKind,
    title: Option<&str>,
    task_id: Option<TaskId>,
    actor: &Actor,
) -> HubResult<Conversation> {
    let workspace_id = project_workspace(hub, project_id)?;
    let default_title = match kind {
        ConversationKind::GroupChat => "Chat",
        ConversationKind::SideQuestion => "Side Question",
        ConversationKind::Direct => "Direct Chat",
    };
    let title = title
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(default_title)
        .to_string();
    if title.chars().count() > 200 {
        return Err(HubError::InvalidInput {
            field: Some("title".into()),
            message: "conversation title must be 200 characters or less".into(),
        });
    }
    if let Some(task_id) = task_id {
        let exists: Option<i64> = hub.db().read(|conn| {
            Ok(conn
                .query_row(
                    "SELECT 1 FROM tasks WHERE id = ?1",
                    [task_id.to_string()],
                    |row| row.get(0),
                )
                .optional()?)
        })?;
        if exists.is_none() {
            return Err(HubError::TaskNotFound {
                id: task_id.to_string(),
            });
        }
    }
    let id = ConversationId::new();
    let now = hub.clock().now_ms();
    let conversation = hub.db().write(|tx| {
        tx.execute(
            "INSERT INTO conversations (id, project_id, title, kind, task_id, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'active', ?6, ?6)",
            params![
                id.to_string(),
                project_id.to_string(),
                title,
                kind.as_str(),
                task_id.map(|value| value.to_string()),
                now
            ],
        )?;
        let mut audit_entry = AuditEntry::new(
            now,
            actor.kind.audit_type(),
            "chat.conversation_created",
            "conversation",
        )
        .entity_id(id.to_string())
        .workspace(workspace_id)
        .project(project_id)
        .payload(json!({
            "conversation_id": id.to_string(),
            "kind": kind.as_str(),
            "title": title,
        }));
        if let Some(actor_id) = actor.id_str() {
            audit_entry = audit_entry.actor(actor_id);
        }
        audit::append(tx, audit_entry)?;
        get_conversation_in_conn(tx, id)?
            .ok_or_else(|| HubError::ConversationNotFound { id: id.to_string() })
    })?;
    hub.events().publish(
        HubEvent::new(
            now,
            "chat.conversation_created",
            EntityRef::new("conversation", id.to_string()),
            conversation_json(&conversation),
        )
        .workspace(workspace_id.to_string())
        .project(project_id.to_string()),
    );
    Ok(conversation)
}

pub fn rename_conversation(
    hub: &Hub,
    conversation_id: ConversationId,
    title: &str,
    actor: &Actor,
) -> HubResult<Conversation> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "rename conversation".into(),
            actor: actor.kind.as_str().into(),
        });
    }
    let clean = title.trim();
    if clean.is_empty() || clean.chars().count() > 200 {
        return Err(HubError::InvalidInput {
            field: Some("title".into()),
            message: "conversation title must be 1–200 characters".into(),
        });
    }
    let existing = get_conversation(hub, conversation_id)?;
    let workspace_id = project_workspace(hub, existing.project_id)?;
    let now = hub.clock().now_ms();
    let cid = conversation_id.to_string();

    let updated = hub.db().write(|tx| {
        tx.execute(
            "UPDATE conversations SET title = ?2, updated_at = ?3 WHERE id = ?1",
            params![&cid, clean, now],
        )?;
        let mut audit_entry = AuditEntry::new(
            now,
            actor.kind.audit_type(),
            "chat.conversation_renamed",
            "conversation",
        )
        .entity_id(cid.clone())
        .workspace(workspace_id)
        .project(existing.project_id)
        .payload(json!({
            "conversation_id": cid,
            "previous_title": existing.title,
            "title": clean,
        }));
        if let Some(actor_id) = actor.id_str() {
            audit_entry = audit_entry.actor(actor_id);
        }
        audit::append(tx, audit_entry)?;
        get_conversation_in_conn(tx, conversation_id)?
            .ok_or(HubError::ConversationNotFound { id: cid })
    })?;

    hub.events().publish(
        HubEvent::new(
            now,
            "chat.conversation_renamed",
            EntityRef::new("conversation", conversation_id.to_string()),
            conversation_json(&updated),
        )
        .workspace(workspace_id.to_string())
        .project(existing.project_id.to_string()),
    );
    Ok(updated)
}

pub fn archive_conversation(
    hub: &Hub,
    conversation_id: ConversationId,
    actor: &Actor,
) -> HubResult<Conversation> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "archive conversation".into(),
            actor: actor.kind.as_str().into(),
        });
    }
    let existing = get_conversation(hub, conversation_id)?;
    let workspace_id = project_workspace(hub, existing.project_id)?;
    let now = hub.clock().now_ms();
    let cid = conversation_id.to_string();

    let updated = hub.db().write(|tx| {
        tx.execute(
            "UPDATE conversations SET status = 'archived', updated_at = ?2 WHERE id = ?1",
            params![&cid, now],
        )?;
        let mut audit_entry = AuditEntry::new(
            now,
            actor.kind.audit_type(),
            "chat.conversation_archived",
            "conversation",
        )
        .entity_id(cid.clone())
        .workspace(workspace_id)
        .project(existing.project_id)
        .payload(json!({
            "conversation_id": cid,
            "title": existing.title,
        }));
        if let Some(actor_id) = actor.id_str() {
            audit_entry = audit_entry.actor(actor_id);
        }
        audit::append(tx, audit_entry)?;
        get_conversation_in_conn(tx, conversation_id)?
            .ok_or(HubError::ConversationNotFound { id: cid })
    })?;

    hub.events().publish(
        HubEvent::new(
            now,
            "chat.conversation_archived",
            EntityRef::new("conversation", conversation_id.to_string()),
            conversation_json(&updated),
        )
        .workspace(workspace_id.to_string())
        .project(existing.project_id.to_string()),
    );
    Ok(updated)
}

pub fn fork_conversation(
    hub: &Hub,
    conversation_id: ConversationId,
    title: Option<&str>,
    actor: &Actor,
) -> HubResult<Conversation> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "fork conversation".into(),
            actor: actor.kind.as_str().into(),
        });
    }
    let source = get_conversation(hub, conversation_id)?;
    let workspace_id = project_workspace(hub, source.project_id)?;
    let source_messages = list_messages(hub, conversation_id)?;
    let forked_title = title
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let suffix = " (Fork)";
            let max_base = 200 - suffix.len();
            let base: String = source.title.chars().take(max_base).collect();
            format!("{base}{suffix}")
        });
    let new_id = ConversationId::new();
    let now = hub.clock().now_ms();
    let new_cid = new_id.to_string();

    let forked = hub.db().write(|tx| {
        tx.execute(
            "INSERT INTO conversations (id, project_id, title, kind, task_id, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'active', ?6, ?6)",
            params![
                &new_cid,
                source.project_id.to_string(),
                &forked_title,
                source.kind.as_str(),
                source.task_id.map(|id| id.to_string()),
                now,
            ],
        )?;
        for msg in &source_messages {
            let msg_id = MessageId::new().to_string();
            let workflow_json = serde_json::to_string(&msg.workflow).unwrap_or_else(|_| "{}".into());
            let attachments_json =
                serde_json::to_string(&msg.attachments).unwrap_or_else(|_| "[]".into());
            tx.execute(
                "INSERT INTO messages
                    (id, conversation_id, sender_kind, sender_id, sender_name, sender_tier,
                     target_agent_id, body, workflow_json, attachments_json, model_used,
                     tokens_in, tokens_out, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    msg_id,
                    &new_cid,
                    msg.sender_kind.as_str(),
                    msg.sender_id.as_deref(),
                    &msg.sender_name,
                    msg.sender_tier.as_deref(),
                    msg.target_agent_id.as_deref(),
                    &msg.body,
                    workflow_json,
                    attachments_json,
                    msg.model_used.as_deref(),
                    msg.tokens_in,
                    msg.tokens_out,
                    msg.created_at,
                ],
            )?;
        }
        let mut audit_entry = AuditEntry::new(
            now,
            actor.kind.audit_type(),
            "chat.conversation_forked",
            "conversation",
        )
        .entity_id(new_cid.clone())
        .workspace(workspace_id)
        .project(source.project_id)
        .payload(json!({
            "source_conversation_id": conversation_id.to_string(),
            "conversation_id": new_cid,
            "title": forked_title,
            "copied_messages": source_messages.len(),
        }));
        if let Some(actor_id) = actor.id_str() {
            audit_entry = audit_entry.actor(actor_id);
        }
        audit::append(tx, audit_entry)?;
        get_conversation_in_conn(tx, new_id)?
            .ok_or(HubError::ConversationNotFound { id: new_cid })
    })?;

    hub.events().publish(
        HubEvent::new(
            now,
            "chat.conversation_forked",
            EntityRef::new("conversation", new_id.to_string()),
            conversation_json(&forked),
        )
        .workspace(workspace_id.to_string())
        .project(source.project_id.to_string()),
    );
    Ok(forked)
}

pub fn delete_conversation(
    hub: &Hub,
    conversation_id: ConversationId,
    actor: &Actor,
) -> HubResult<()> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "delete conversation".into(),
            actor: actor.kind.as_str().into(),
        });
    }
    let conversation = get_conversation(hub, conversation_id)?;
    let workspace_id = project_workspace(hub, conversation.project_id)?;
    let now = hub.clock().now_ms();
    let cid = conversation_id.to_string();

    hub.db().write(|tx| {
        tx.execute("DELETE FROM conversations WHERE id = ?1", [&cid])?;
        let mut audit_entry = AuditEntry::new(
            now,
            actor.kind.audit_type(),
            "chat.conversation_deleted",
            "conversation",
        )
        .entity_id(cid.clone())
        .workspace(workspace_id)
        .project(conversation.project_id)
        .payload(json!({
            "conversation_id": cid,
            "title": conversation.title,
        }));
        if let Some(actor_id) = actor.id_str() {
            audit_entry = audit_entry.actor(actor_id);
        }
        audit::append(tx, audit_entry)?;
        Ok(())
    })?;

    hub.events().publish(
        HubEvent::new(
            now,
            "chat.conversation_deleted",
            EntityRef::new("conversation", conversation_id.to_string()),
            json!({
                "conversation_id": conversation_id.to_string(),
                "project_id": conversation.project_id.to_string(),
            }),
        )
        .workspace(workspace_id.to_string())
        .project(conversation.project_id.to_string()),
    );
    Ok(())
}

pub fn list_messages(hub: &Hub, conversation_id: ConversationId) -> HubResult<Vec<Message>> {
    hub.db().read(|conn| {
        let _ = get_conversation_in_conn(conn, conversation_id)?.ok_or_else(|| {
            HubError::ConversationNotFound {
                id: conversation_id.to_string(),
            }
        })?;
        let sql = format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages WHERE conversation_id = ?1
             ORDER BY created_at, id"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map([conversation_id.to_string()], message_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
}

/// Extract lowercase `@mention` tokens from a message body.
pub fn parse_mentions(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in body.split_whitespace() {
        let Some(rest) = raw.strip_prefix('@') else {
            continue;
        };
        let handle: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if handle.is_empty() {
            continue;
        }
        let key = mention_key(&handle);
        if !key.is_empty() && !out.contains(&key) {
            out.push(key);
        }
    }
    out
}

fn mention_key(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Resolve an explicit agent or the first `@mention` in the body to an active agent.
pub fn resolve_target_agent(
    hub: &Hub,
    explicit: Option<&str>,
    body: &str,
) -> HubResult<Option<AgentId>> {
    let agents = agents::list(hub)?;
    if let Some(raw) = explicit.map(str::trim).filter(|value| !value.is_empty()) {
        let id: AgentId = raw.parse().map_err(|_| HubError::InvalidInput {
            field: Some("target_agent_id".into()),
            message: "not a valid agent id".into(),
        })?;
        let agent = agents
            .iter()
            .find(|agent| agent.id == id && agent.status == AgentStatus::Active);
        return Ok(agent.map(|agent| agent.id));
    }
    let mentions = parse_mentions(body);
    if mentions.is_empty() {
        return Ok(None);
    }
    for mention in mentions {
        if let Some(agent) = agents.iter().find(|agent| {
            agent.status == AgentStatus::Active && mention_key(&agent.name) == mention
        }) {
            return Ok(Some(agent.id));
        }
    }
    Ok(None)
}

/// Default reply agent when a human message has no explicit target: prefer the
/// highest active tier (Leader, then Reviewer, Specialist, Worker).
pub fn default_agent(hub: &Hub) -> HubResult<Option<Agent>> {
    let mut agents = agents::list(hub)?;
    agents.retain(|agent| agent.status == AgentStatus::Active);
    agents.sort_by(|a, b| {
        b.tier
            .rank()
            .cmp(&a.tier.rank())
            .then_with(|| a.created_at.cmp(&b.created_at))
    });
    Ok(agents.into_iter().next())
}

/// Ensure at least one active reply agent exists for Group Chat / Side
/// Questions so fresh workspaces respond immediately without requiring manual
/// agent token provisioning first.
pub fn ensure_reply_agent(hub: &Hub, project_id: ProjectId) -> HubResult<Agent> {
    if let Some(existing) = default_agent(hub)? {
        return Ok(existing);
    }
    let workspace_id = project_workspace(hub, project_id)?;
    let profile_name = crate::settings::get(
        hub,
        crate::settings::Scope::Project,
        Some(&project_id.to_string()),
        "hierarchy.profile",
    )?
    .or_else(|| {
        crate::settings::get(
            hub,
            crate::settings::Scope::Workspace,
            Some(&workspace_id.to_string()),
            "hierarchy.profile",
        )
        .ok()
        .flatten()
    })
    .and_then(|val| {
        val.get("agents")?.as_array()?.iter().find_map(|slot| {
            let enabled = slot
                .get("enabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let tier = slot.get("tier").and_then(|v| v.as_str()).unwrap_or("");
            if enabled && tier == "leader" {
                slot.get("name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            } else {
                None
            }
        })
    })
    .unwrap_or_else(|| "Leader".to_string());

    let issued = agents::issue_token(
        hub,
        agents::NewAgent {
            name: profile_name,
            provider: "hub".into(),
            model: "auto".into(),
            tier: Tier::Leader,
            declared_capabilities: vec!["planning".into(), "review".into()],
        },
    )?;
    Ok(issued.agent)
}

fn sender_fields(
    hub: &Hub,
    actor: &Actor,
    input: &NewMessage,
) -> HubResult<(String, Option<String>, Option<String>)> {
    let sender_id = actor.id_str().map(str::to_string);
    let name = match actor.kind {
        crate::actor::ActorKind::Human => input.sender_name.clone().unwrap_or_else(|| "You".into()),
        crate::actor::ActorKind::System => "Hub".into(),
        crate::actor::ActorKind::Agent => {
            if let Some(name) = input.sender_name.clone() {
                name
            } else if let Some(raw) = actor.id_str() {
                raw.parse::<AgentId>()
                    .ok()
                    .and_then(|id| agents::get(hub, id).ok())
                    .map(|agent| agent.name)
                    .unwrap_or_else(|| "Agent".into())
            } else {
                "Agent".into()
            }
        }
    };
    let tier = actor.tier.map(|tier| tier.as_str().to_string());
    Ok((name, sender_id, tier))
}

pub fn send_message(hub: &Hub, input: NewMessage, actor: &Actor) -> HubResult<Message> {
    let conversation = get_conversation(hub, input.conversation_id)?;
    let workspace_id = project_workspace(hub, conversation.project_id)?;
    let body = secrets::redact(input.body.trim());
    if body.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("body".into()),
            message: "message body must not be empty".into(),
        });
    }
    if body.chars().count() > 32_000 {
        return Err(HubError::InvalidInput {
            field: Some("body".into()),
            message: "message body must be 32,000 characters or less".into(),
        });
    }
    let (sender_name, sender_id, sender_tier) = sender_fields(hub, actor, &input)?;
    let target_agent_id = match input.target_agent_id.as_deref() {
        Some(raw) => resolve_target_agent(hub, Some(raw), &body)?.map(|id| id.to_string()),
        None => resolve_target_agent(hub, None, &body)?.map(|id| id.to_string()),
    };
    let workflow = input.workflow.unwrap_or_else(|| json!({}));
    let attachments = input.attachments.unwrap_or_default();
    let workflow_json =
        serde_json::to_string(&workflow).map_err(|err| HubError::internal(err.to_string()))?;
    let attachments_json =
        serde_json::to_string(&attachments).map_err(|err| HubError::internal(err.to_string()))?;
    let id = MessageId::new();
    let now = hub.clock().now_ms();
    let message = hub.db().write(|tx| {
        tx.execute(
            "INSERT INTO messages
                (id, conversation_id, sender_kind, sender_id, sender_name, sender_tier,
                 target_agent_id, body, workflow_json, attachments_json, model_used,
                 tokens_in, tokens_out, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                id.to_string(),
                conversation.id.to_string(),
                actor.kind.as_str(),
                sender_id,
                sender_name,
                sender_tier,
                target_agent_id,
                body,
                workflow_json,
                attachments_json,
                input.model_used,
                input.tokens_in,
                input.tokens_out,
                now
            ],
        )?;
        tx.execute(
            "UPDATE conversations SET updated_at = ?2 WHERE id = ?1",
            params![conversation.id.to_string(), now],
        )?;
        let mut audit_entry = AuditEntry::new(
            now,
            actor.kind.audit_type(),
            "chat.message_created",
            "conversation",
        )
        .entity_id(conversation.id.to_string())
        .workspace(workspace_id)
        .project(conversation.project_id)
        .payload(json!({
            "message_id": id.to_string(),
            "conversation_id": conversation.id.to_string(),
            "sender_kind": actor.kind.as_str(),
            "target_agent_id": target_agent_id,
        }));
        if let Some(actor_id) = actor.id_str() {
            audit_entry = audit_entry.actor(actor_id);
        }
        audit::append(tx, audit_entry)?;
        get_message_in_conn(tx, id)?.ok_or_else(|| HubError::MessageNotFound { id: id.to_string() })
    })?;
    hub.events().publish(
        HubEvent::new(
            now,
            "chat.message_created",
            EntityRef::new("conversation", conversation.id.to_string()),
            message_json(&message),
        )
        .workspace(workspace_id.to_string())
        .project(conversation.project_id.to_string()),
    );
    Ok(message)
}

pub fn side_question_promote(
    hub: &Hub,
    conversation_id: ConversationId,
    message_id: MessageId,
    actor: &Actor,
) -> HubResult<Message> {
    let source = get_conversation(hub, conversation_id)?;
    if source.kind != ConversationKind::SideQuestion {
        return Err(HubError::InvalidInput {
            field: Some("conversation_id".into()),
            message: "only side question messages can be promoted".into(),
        });
    }
    let original = hub
        .db()
        .read(|conn| get_message_in_conn(conn, message_id))?
        .ok_or(HubError::MessageNotFound {
            id: message_id.to_string(),
        })?;
    if original.conversation_id != conversation_id {
        return Err(HubError::MessageNotFound {
            id: message_id.to_string(),
        });
    }
    let workspace_id = project_workspace(hub, source.project_id)?;
    let target = hub.db().read(|conn| {
        let sql = format!(
            "SELECT {CONVERSATION_COLUMNS} FROM conversations
             WHERE project_id = ?1 AND kind = 'group_chat' AND status = 'active'
             ORDER BY updated_at DESC, id DESC LIMIT 1"
        );
        Ok(conn
            .query_row(&sql, [source.project_id.to_string()], conversation_from_row)
            .optional()?)
    })?;
    let target = match target {
        Some(conversation) => conversation,
        None => create_conversation(
            hub,
            source.project_id,
            ConversationKind::GroupChat,
            None,
            source.task_id,
            actor,
        )?,
    };
    let workflow = json!({
        "promoted_from_conversation_id": conversation_id.to_string(),
        "promoted_message_id": message_id.to_string(),
        "source_kind": "side_question",
    });
    let workflow_json =
        serde_json::to_string(&workflow).map_err(|err| HubError::internal(err.to_string()))?;
    let attachments_json = serde_json::to_string(&original.attachments)
        .map_err(|err| HubError::internal(err.to_string()))?;
    let id = MessageId::new();
    let now = hub.clock().now_ms();
    let message = hub.db().write(|tx| {
        tx.execute(
            "INSERT INTO messages
                (id, conversation_id, sender_kind, sender_id, sender_name, sender_tier,
                 target_agent_id, body, workflow_json, attachments_json, model_used,
                 tokens_in, tokens_out, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                id.to_string(),
                target.id.to_string(),
                original.sender_kind.as_str(),
                original.sender_id,
                original.sender_name,
                original.sender_tier,
                original.body,
                workflow_json,
                attachments_json,
                original.model_used,
                original.tokens_in,
                original.tokens_out,
                now
            ],
        )?;
        tx.execute(
            "UPDATE conversations SET updated_at = ?2 WHERE id = ?1",
            params![target.id.to_string(), now],
        )?;
        let mut audit_entry = AuditEntry::new(
            now,
            actor.kind.audit_type(),
            "chat.side_question_promoted",
            "conversation",
        )
        .entity_id(target.id.to_string())
        .workspace(workspace_id)
        .project(target.project_id)
        .payload(json!({
            "source_conversation_id": conversation_id.to_string(),
            "source_message_id": message_id.to_string(),
            "target_conversation_id": target.id.to_string(),
            "target_message_id": id.to_string(),
        }));
        if let Some(actor_id) = actor.id_str() {
            audit_entry = audit_entry.actor(actor_id);
        }
        audit::append(tx, audit_entry)?;
        get_message_in_conn(tx, id)?.ok_or_else(|| HubError::MessageNotFound { id: id.to_string() })
    })?;
    hub.events().publish(
        HubEvent::new(
            now,
            "chat.message_created",
            EntityRef::new("conversation", target.id.to_string()),
            message_json(&message),
        )
        .workspace(workspace_id.to_string())
        .project(target.project_id.to_string()),
    );
    Ok(message)
}

/// Build the isolated private context for one agent: only messages targeting
/// it (or its own messages / untargeted human instructions), plus task context
/// and relevant shared memory. Messages for other agents never leak in.
pub fn build_agent_context(
    hub: &Hub,
    conversation_id: ConversationId,
    agent_id: AgentId,
) -> HubResult<AgentContext> {
    let conversation = get_conversation(hub, conversation_id)?;
    let agent = agents::get(hub, agent_id)?;
    let messages = list_messages(hub, conversation_id)?;
    let agent_id_str = agent_id.to_string();
    let isolated: Vec<Message> = messages
        .iter()
        .filter(|message| {
            message.target_agent_id.as_deref() == Some(agent_id_str.as_str())
                || message.sender_id.as_deref() == Some(agent_id_str.as_str())
                || (message.target_agent_id.is_none() && message.sender_kind == SenderKind::Human)
        })
        .cloned()
        .collect();

    let workspace_id = project_workspace(hub, conversation.project_id)?;
    let mut system = format!(
        "You are {} ({} tier) in the Hierarchy Chat for project {}. You only see messages addressed to you. Answer directly and concisely; do not invent files, tests or results.",
        agent.name,
        agent.tier.as_str(),
        conversation.project_id
    );
    if let Some(task_id) = conversation.task_id
        && let Some(task) = hub
            .db()
            .read(|conn| crate::task::repo::get(conn, task_id))?
    {
        system.push_str(&format!(
            "\n\nActive task context: {} ({}).\n{}",
            task.title,
            task.state.as_str(),
            task.description.unwrap_or_default()
        ));
    }
    let query_text = isolated
        .last()
        .map(|message| message.body.chars().take(240).collect::<String>())
        .unwrap_or_default();
    if !query_text.trim().is_empty() {
        let memories = memory::query_memory(
            hub,
            &MemoryQuery {
                text: Some(query_text),
                workspace_id: Some(workspace_id),
                project_id: Some(conversation.project_id),
                limit: Some(5),
                ..Default::default()
            },
        )?;
        if !memories.is_empty() {
            system.push_str("\n\nRelevant shared memory:");
            for entry in memories {
                system.push_str(&format!(
                    "\n- [{}] {}: {}",
                    entry.kind.as_str(),
                    entry.title,
                    entry.body
                ));
            }
        }
    }

    let transport_messages: Vec<ChatMessage> = isolated
        .into_iter()
        .rev()
        .take(30)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|message| ChatMessage {
            role: if message.sender_kind == SenderKind::Agent
                && message.sender_id.as_deref() == Some(agent_id_str.as_str())
            {
                "assistant".into()
            } else {
                "user".into()
            },
            content: message.body,
        })
        .collect();

    Ok(AgentContext {
        conversation_id,
        agent_id,
        agent_name: agent.name,
        system,
        messages: transport_messages,
    })
}

fn role_for_tier(tier: Tier) -> TierRole {
    match tier {
        Tier::Leader => TierRole::Leader,
        Tier::Reviewer => TierRole::Reviewer,
        Tier::Specialist => TierRole::Specialist,
        Tier::Worker => TierRole::Worker,
    }
}

/// Stream one assistant reply through Track A's router, emitting
/// `chat.stream_delta` events while text arrives, then storing the final
/// message and emitting `chat.message_created`.
pub async fn generate_reply(
    hub: Arc<Hub>,
    client: &reqwest::Client,
    input: GenerateReplyInput,
) -> HubResult<Option<Message>> {
    let conversation = crate::blocking(hub.clone(), {
        let conversation_id = input.conversation_id;
        move |hub| get_conversation(hub, conversation_id)
    })
    .await?;
    let workspace_id = crate::blocking(hub.clone(), move |hub| {
        project_workspace(hub, conversation.project_id)
    })
    .await?;
    let agent = crate::blocking(hub.clone(), {
        let agent_id = input.agent_id;
        move |hub| agents::get(hub, agent_id)
    })
    .await?;
    let context = crate::blocking(hub.clone(), {
        let conversation_id = input.conversation_id;
        let agent_id = input.agent_id;
        move |hub| build_agent_context(hub, conversation_id, agent_id)
    })
    .await?;

    let override_pair = match (
        input
            .provider_id
            .as_deref()
            .filter(|value| !value.trim().is_empty()),
        input
            .model_id
            .as_deref()
            .filter(|value| !value.trim().is_empty()),
    ) {
        (Some(provider), Some(model)) => Some((provider.to_string(), model.to_string())),
        _ => None,
    };

    let (mut route_ctx, mut model_id, needs_discovery) = crate::blocking(hub.clone(), {
        let project_id = conversation.project_id;
        let task_id = conversation.task_id;
        let agent_id = input.agent_id.to_string();
        let role = role_for_tier(agent.tier);
        let override_pair = override_pair.clone();
        move |hub| {
            let local_only = router::project_local_only(hub, project_id)?;
            let mut ctx = RouteContext::new(workspace_id, role)
                .for_project(project_id)
                .with_agent(agent_id)
                .with_local_only(local_only);
            if let Some(task_id) = task_id {
                ctx = ctx.with_task(task_id);
            }
            if let Some((provider, model)) = override_pair {
                ctx = ctx.with_route_override(provider, model.clone());
                return Ok((ctx, model, None));
            }
            match router::resolve_chain(hub, &ctx) {
                Ok(chain) if !chain.is_empty() => {
                    return Ok((ctx, chain[0].route.model_id.clone(), None));
                }
                Ok(_) | Err(HubError::ProviderNotConfigured { .. }) => {}
                Err(err) => return Err(err),
            }
            // Fall back to the workspace/project Leader route when a non-leader
            // tier has no explicit route configured yet.
            if ctx.role != TierRole::Leader {
                let mut leader_ctx = ctx.clone();
                leader_ctx.role = TierRole::Leader;
                if let Ok(chain) = router::resolve_chain(hub, &leader_ctx)
                    && !chain.is_empty()
                {
                    return Ok((leader_ctx, chain[0].route.model_id.clone(), None));
                }
            }
            // Fall back to the first connected & enabled provider (e.g. an API
            // key just saved in Settings -> Models & Cost -> Providers).
            if let Some((provider_id, maybe_model)) =
                router::resolve_connected_fallback(hub, workspace_id, local_only)?
            {
                if let Some(model) = maybe_model {
                    ctx = ctx.with_route_override(provider_id, model.clone());
                    return Ok((ctx, model, None));
                }
                return Ok((ctx, String::new(), Some(provider_id)));
            }
            Err(HubError::ProviderNotConfigured {
                role: ctx.role.as_str().to_string(),
            })
        }
    })
    .await?;

    if let Some(provider_id) = needs_discovery {
        // Connected provider has no cached models yet (e.g. OpenRouter/custom):
        // attempt one live `/models` discovery before failing.
        let _ = crate::providers::service::refresh_models(
            hub.clone(),
            client,
            workspace_id,
            &provider_id,
        )
        .await;
        let discovered = crate::blocking(hub.clone(), {
            let pid = provider_id.clone();
            move |hub| {
                let summary = crate::providers::service::provider_summary(hub, workspace_id, &pid)?;
                Ok(summary.models.first().map(|m| m.model_id.clone()))
            }
        })
        .await?;
        let Some(discovered_model) = discovered else {
            return Err(HubError::ProviderNotConfigured {
                role: route_ctx.role.as_str().to_string(),
            });
        };
        route_ctx = route_ctx.with_route_override(provider_id, discovered_model.clone());
        model_id = discovered_model;
    }
    let request = ModelRequest {
        model: model_id,
        system: Some(context.system),
        messages: context.messages,
        max_output_tokens: Some(2048),
        ..Default::default()
    };

    let conversation_id_str = input.conversation_id.to_string();
    let agent_id_str = input.agent_id.to_string();
    let stream_hub = hub.clone();
    let mut reply = String::new();
    let mut sink = |event: ModelStreamEvent| {
        if let ModelStreamEvent::TextDelta { text } = event {
            reply.push_str(&text);
            let ts = stream_hub.clock().now_ms();
            stream_hub.events().publish(
                HubEvent::new(
                    ts,
                    "chat.stream_delta",
                    EntityRef::new("conversation", conversation_id_str.clone()),
                    json!({
                        "conversation_id": conversation_id_str,
                        "agent_id": agent_id_str,
                        "delta": text,
                    }),
                )
                .workspace(workspace_id.to_string())
                .project(conversation.project_id.to_string()),
            );
        }
    };
    let outcome =
        router::stream_completion(hub.clone(), client, route_ctx, request, &mut sink).await?;
    let body = reply.trim().to_string();
    let body = if body.is_empty() {
        "(no content)".to_string()
    } else {
        body
    };
    let actor = Actor::agent(input.agent_id.to_string(), agent.tier);
    let workflow = json!({
        "provider_id": outcome.provider_id,
        "model_id": outcome.model_id,
        "cost_micro_usd": outcome.cost_micro_usd,
        "usage": {
            "input_tokens": outcome.usage.input_tokens,
            "output_tokens": outcome.usage.output_tokens,
            "cached_tokens": outcome.usage.cached_tokens,
            "thinking_tokens": outcome.usage.thinking_tokens,
        }
    });
    let mut new_message = NewMessage::new(input.conversation_id, body);
    new_message.sender_name = Some(agent.name);
    new_message.workflow = Some(workflow);
    new_message.model_used = Some(format!("{}:{}", outcome.provider_id, outcome.model_id));
    new_message.tokens_in = outcome.usage.input_tokens;
    new_message.tokens_out = outcome.usage.output_tokens;
    let message = crate::blocking(hub, move |hub| send_message(hub, new_message, &actor)).await?;
    Ok(Some(message))
}

fn is_default_conversation_title(title: &str, first_user_message: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "chat" | "new chat" | "new conversation" | "group chat" | "direct chat"
    ) {
        return true;
    }
    let snippet: String = first_user_message.trim().chars().take(60).collect();
    !snippet.is_empty() && trimmed == snippet
}

pub fn sanitize_ai_title(raw: &str) -> Option<String> {
    let line = raw.lines().map(str::trim).find(|line| !line.is_empty())?;
    let mut cleaned = line
        .trim_start_matches(['#', '*', '-', '>', ' '])
        .trim()
        .to_string();
    for prefix in ["Title:", "title:", "Chat Title:", "Chat title:", "Subject:"] {
        if let Some(rest) = cleaned.strip_prefix(prefix) {
            cleaned = rest.trim().to_string();
        }
    }
    cleaned = cleaned
        .trim_matches(|ch| matches!(ch, '"' | '\'' | '`' | '“' | '”'))
        .trim_end_matches(['.', ':', '!', '?'])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.is_empty() {
        return None;
    }
    let lower = cleaned.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "chat" | "new chat" | "new conversation" | "untitled"
    ) {
        return None;
    }
    if cleaned.chars().count() > 64 {
        let mut truncated = String::new();
        for word in cleaned.split_whitespace() {
            let next_len = truncated.chars().count()
                + usize::from(!truncated.is_empty())
                + word.chars().count();
            if next_len > 64 {
                break;
            }
            if !truncated.is_empty() {
                truncated.push(' ');
            }
            truncated.push_str(word);
        }
        if truncated.is_empty() {
            truncated = cleaned.chars().take(64).collect();
        }
        cleaned = truncated;
    }
    Some(cleaned)
}

/// Ask the active AI provider to generate a concise 2–5 word title for a newly
/// started conversation. Never overwrites a user-renamed title.
pub async fn auto_title_conversation(
    hub: Arc<Hub>,
    client: &reqwest::Client,
    conversation_id: ConversationId,
    provider_id: String,
    model_id: String,
    user_prompt: String,
    assistant_reply: String,
) -> HubResult<Option<Conversation>> {
    let check = crate::blocking(hub.clone(), {
        let user_prompt = user_prompt.clone();
        move |hub| {
            let conversation = get_conversation(hub, conversation_id)?;
            if conversation.kind != ConversationKind::GroupChat {
                return Ok(None);
            }
            let messages = list_messages(hub, conversation_id)?;
            let human_count = messages
                .iter()
                .filter(|msg| msg.sender_kind == SenderKind::Human)
                .count();
            if human_count > 1 || !is_default_conversation_title(&conversation.title, &user_prompt)
            {
                return Ok(None);
            }
            let workspace_id = project_workspace(hub, conversation.project_id)?;
            let local_only = router::project_local_only(hub, conversation.project_id)?;
            Ok(Some((conversation, workspace_id, local_only)))
        }
    })
    .await?;

    let Some((conversation, workspace_id, local_only)) = check else {
        return Ok(None);
    };

    let prompt_snippet: String = user_prompt.trim().chars().take(400).collect();
    let reply_snippet: String = assistant_reply.trim().chars().take(400).collect();
    let route_ctx = RouteContext::new(workspace_id, TierRole::Leader)
        .for_project(conversation.project_id)
        .with_local_only(local_only)
        .with_route_override(provider_id, model_id.clone());
    let request = ModelRequest {
        model: model_id,
        system: Some(
            "Generate a concise, natural 2 to 5 word title for this chat based on the opening exchange. Output ONLY the title text — no quotes, no markdown, no prefix, no trailing punctuation."
                .into(),
        ),
        messages: vec![ChatMessage {
            role: "user".into(),
            content: format!("User: {prompt_snippet}\nAssistant: {reply_snippet}"),
        }],
        max_output_tokens: Some(32),
        temperature: Some(0.2),
        ..Default::default()
    };

    let mut raw_title = String::new();
    let mut sink = |event: ModelStreamEvent| {
        if let ModelStreamEvent::TextDelta { text } = event {
            raw_title.push_str(&text);
        }
    };
    router::stream_completion(hub.clone(), client, route_ctx, request, &mut sink).await?;

    let Some(clean_title) = sanitize_ai_title(&raw_title) else {
        return Ok(None);
    };

    let updated = crate::blocking(hub.clone(), {
        let clean_title = clean_title.clone();
        let user_prompt = user_prompt.clone();
        move |hub| {
            let current = get_conversation(hub, conversation_id)?;
            if !is_default_conversation_title(&current.title, &user_prompt) {
                return Ok(None);
            }
            let now = hub.clock().now_ms();
            let cid = conversation_id.to_string();
            let updated = hub.db().write(|tx| {
                tx.execute(
                    "UPDATE conversations SET title = ?2, updated_at = ?3 WHERE id = ?1",
                    params![&cid, &clean_title, now],
                )?;
                audit::append(
                    tx,
                    AuditEntry::new(
                        now,
                        Actor::system().kind.audit_type(),
                        "chat.conversation_renamed",
                        "conversation",
                    )
                    .entity_id(cid.clone())
                    .workspace(workspace_id)
                    .project(current.project_id)
                    .payload(json!({
                        "conversation_id": cid,
                        "previous_title": current.title,
                        "title": clean_title,
                        "auto": true,
                    })),
                )?;
                get_conversation_in_conn(tx, conversation_id)?
                    .ok_or(HubError::ConversationNotFound { id: cid })
            })?;
            hub.events().publish(
                HubEvent::new(
                    now,
                    "chat.conversation_renamed",
                    EntityRef::new("conversation", conversation_id.to_string()),
                    conversation_json(&updated),
                )
                .workspace(workspace_id.to_string())
                .project(current.project_id.to_string()),
            );
            Ok(Some(updated))
        }
    })
    .await?;

    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{self, NewAgent};
    use crate::clock::FakeClock;
    use crate::db::Db;
    use crate::plan;
    use crate::project::{self, NewProject};
    use crate::security::{MemoryStore, Secret};
    use crate::tier::Tier;
    use crate::workspace::{self, CreateWorkspace};

    fn test_hub() -> (tempfile::TempDir, Hub) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open_in_memory(&Secret::new([41u8; 32])).unwrap();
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

    fn setup(hub: &Hub) -> (WorkspaceId, ProjectId) {
        let ws = workspace::create(
            hub,
            CreateWorkspace {
                name: "ws".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let repo = tempfile::tempdir().unwrap();
        for args in [
            vec!["init", "-q", "-b", "main"],
            vec![
                "-c",
                "user.email=t@example.com",
                "-c",
                "user.name=T",
                "commit",
                "--allow-empty",
                "-m",
                "init",
            ],
        ] {
            let out = std::process::Command::new("git")
                .current_dir(repo.path())
                .args(&args)
                .output()
                .unwrap();
            assert!(out.status.success());
        }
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
    fn mentions_and_isolated_context_keep_agents_from_seeing_other_targets() {
        let (_tmp, hub) = test_hub();
        let (_ws, project_id) = setup(&hub);
        let agent_a = agents::issue_token(
            &hub,
            NewAgent {
                name: "agent-a".into(),
                provider: "test".into(),
                model: "test".into(),
                tier: Tier::Worker,
                declared_capabilities: vec![],
            },
        )
        .unwrap()
        .agent;
        let agent_b = agents::issue_token(
            &hub,
            NewAgent {
                name: "agent-b".into(),
                provider: "test".into(),
                model: "test".into(),
                tier: Tier::Worker,
                declared_capabilities: vec![],
            },
        )
        .unwrap()
        .agent;
        assert_eq!(
            parse_mentions("hey @agent-a and @Agent_B, please check"),
            vec!["agenta", "agentb"]
        );

        let conversation = create_conversation(
            &hub,
            project_id,
            ConversationKind::GroupChat,
            Some("Build"),
            None,
            &Actor::human(),
        )
        .unwrap();
        let human = Actor::human();

        let mut targeted_a = NewMessage::new(conversation.id, "Only for @agent-a: run the tests");
        targeted_a.target_agent_id = None;
        let msg_a = send_message(&hub, targeted_a, &human).unwrap();
        assert_eq!(
            msg_a.target_agent_id.as_deref(),
            Some(agent_a.id.to_string().as_str())
        );

        let targeted_b = NewMessage {
            conversation_id: conversation.id,
            body: "Only for agent b".into(),
            sender_name: None,
            target_agent_id: Some(agent_b.id.to_string()),
            workflow: None,
            attachments: None,
            model_used: None,
            tokens_in: 0,
            tokens_out: 0,
        };
        send_message(&hub, targeted_b, &human).unwrap();
        let broadcast = NewMessage::new(conversation.id, "Workspace-wide reminder");
        send_message(&hub, broadcast, &human).unwrap();

        let ctx_a = build_agent_context(&hub, conversation.id, agent_a.id).unwrap();
        let ctx_b = build_agent_context(&hub, conversation.id, agent_b.id).unwrap();
        assert!(
            ctx_a
                .messages
                .iter()
                .any(|m| m.content.contains("run the tests"))
        );
        assert!(
            !ctx_a
                .messages
                .iter()
                .any(|m| m.content.contains("Only for agent b"))
        );
        assert!(
            ctx_b
                .messages
                .iter()
                .any(|m| m.content.contains("Only for agent b"))
        );
        assert!(
            !ctx_b
                .messages
                .iter()
                .any(|m| m.content.contains("run the tests"))
        );
        // Human broadcast instructions are visible to both agents.
        assert!(
            ctx_a
                .messages
                .iter()
                .any(|m| m.content.contains("Workspace-wide reminder"))
        );
        assert!(
            ctx_b
                .messages
                .iter()
                .any(|m| m.content.contains("Workspace-wide reminder"))
        );
        // Human-visible Group Chat mirrors every message.
        assert_eq!(list_messages(&hub, conversation.id).unwrap().len(), 3);
    }

    #[test]
    fn side_question_promote_copies_answer_into_group_chat() {
        let (_tmp, hub) = test_hub();
        let (_ws, project_id) = setup(&hub);
        let side = create_conversation(
            &hub,
            project_id,
            ConversationKind::SideQuestion,
            Some("Side question"),
            None,
            &Actor::human(),
        )
        .unwrap();
        let human = Actor::human();
        let question = send_message(
            &hub,
            NewMessage::new(side.id, "What does the cache do?"),
            &human,
        )
        .unwrap();
        let answer = send_message(
            &hub,
            NewMessage {
                conversation_id: side.id,
                body: "The cache stores provider model lists.".into(),
                sender_name: Some("Leader".into()),
                target_agent_id: None,
                workflow: None,
                attachments: None,
                model_used: Some("anthropic:claude".into()),
                tokens_in: 3,
                tokens_out: 7,
            },
            &Actor::agent(AgentId::new().to_string(), Tier::Leader),
        )
        .unwrap();
        let promoted = side_question_promote(&hub, side.id, answer.id, &human).unwrap();
        assert_ne!(promoted.conversation_id, side.id);
        assert!(promoted.body.contains("The cache stores"));
        assert_eq!(
            promoted.workflow["promoted_message_id"],
            answer.id.to_string()
        );
        let group = list_conversations(&hub, project_id).unwrap();
        let target = group
            .iter()
            .find(|conversation| conversation.kind == ConversationKind::GroupChat)
            .unwrap();
        assert_eq!(promoted.conversation_id, target.id);
        assert_eq!(list_messages(&hub, target.id).unwrap().len(), 1);
        // Promoting a non-side-question message is rejected.
        assert!(side_question_promote(&hub, side.id, promoted.id, &human).is_err());
        let _ = question;
    }

    #[test]
    fn new_conversation_and_plan_task_context_are_available() {
        let (_tmp, hub) = test_hub();
        let (_ws, project_id) = setup(&hub);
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
        let conversation = create_conversation(
            &hub,
            project_id,
            ConversationKind::GroupChat,
            None,
            Some(task),
            &Actor::human(),
        )
        .unwrap();
        assert_eq!(conversation.title, "Chat");
        assert_eq!(conversation.task_id, Some(task));
        let listed = list_conversations(&hub, project_id).unwrap();
        assert_eq!(listed.len(), 1);

        let renamed =
            rename_conversation(&hub, conversation.id, "Sprint Review", &Actor::human()).unwrap();
        assert_eq!(renamed.title, "Sprint Review");

        send_message(
            &hub,
            NewMessage::new(conversation.id, "Check the lock"),
            &Actor::human(),
        )
        .unwrap();
        let forked = fork_conversation(&hub, conversation.id, None, &Actor::human()).unwrap();
        assert_eq!(forked.title, "Sprint Review (Fork)");
        assert_eq!(list_messages(&hub, forked.id).unwrap().len(), 1);

        let archived = archive_conversation(&hub, forked.id, &Actor::human()).unwrap();
        assert_eq!(archived.status, "archived");
        assert_eq!(list_conversations(&hub, project_id).unwrap().len(), 1);

        delete_conversation(&hub, conversation.id, &Actor::human()).unwrap();
        assert!(list_conversations(&hub, project_id).unwrap().is_empty());
        assert!(get_conversation(&hub, conversation.id).is_err());
    }

    #[test]
    fn ensure_reply_agent_and_subq_connected_fallback_work_without_manual_setup() {
        let (_tmp, hub) = test_hub();
        let (ws_id, project_id) = setup(&hub);

        // Fresh workspace has no agents yet; ensure_reply_agent bootstraps Leader.
        assert!(default_agent(&hub).unwrap().is_none());
        let leader = ensure_reply_agent(&hub, project_id).unwrap();
        assert_eq!(leader.tier, Tier::Leader);
        assert_eq!(leader.name, "Leader");
        // Subsequent calls reuse the existing active agent.
        let leader_again = ensure_reply_agent(&hub, project_id).unwrap();
        assert_eq!(leader_again.id, leader.id);

        // Saving a SubQ API key makes connected fallback immediately pick SubQ + built-in model.
        crate::providers::service::set_api_key(&hub, ws_id, "subq", "sq-test-key-12345678", None)
            .unwrap();
        let fallback = router::resolve_connected_fallback(&hub, ws_id, false)
            .unwrap()
            .expect("connected SubQ provider should resolve as fallback");
        assert_eq!(fallback.0, "subq");
        assert_eq!(fallback.1.as_deref(), Some("subq-savant-1.4"));
    }

    #[test]
    fn sanitizes_ai_generated_chat_titles() {
        assert_eq!(
            sanitize_ai_title("  \"Casual Greeting.\" \nExtra line"),
            Some("Casual Greeting".into())
        );
        assert_eq!(
            sanitize_ai_title("Title: Fix Sidebar Menu Anchoring!"),
            Some("Fix Sidebar Menu Anchoring".into())
        );
        assert_eq!(sanitize_ai_title("Chat"), None);
        assert_eq!(sanitize_ai_title("   "), None);
        assert!(is_default_conversation_title("Chat", "hey"));
        assert!(is_default_conversation_title("hey", "hey"));
        assert!(!is_default_conversation_title("My Custom Title", "hey"));
    }
}
