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
        ConversationKind::GroupChat => "Group Chat",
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
        "You are {} ({} tier) in the Hierarchy Group Chat for project {}. You only see messages addressed to you. Answer directly and concisely; do not invent files, tests or results.",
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

    let route_ctx = crate::blocking(hub.clone(), {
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
                ctx = ctx.with_route_override(provider, model);
            }
            let model_id = match &ctx.route_override {
                Some((_, model)) => model.clone(),
                None => router::resolve_chain(hub, &ctx)?
                    .first()
                    .map(|route| route.route.model_id.clone())
                    .ok_or_else(|| HubError::ProviderNotConfigured {
                        role: ctx.role.as_str().to_string(),
                    })?,
            };
            Ok((ctx, model_id))
        }
    })
    .await?;
    let (route_ctx, model_id) = route_ctx;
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
        assert_eq!(conversation.title, "Group Chat");
        assert_eq!(conversation.task_id, Some(task));
        let listed = list_conversations(&hub, project_id).unwrap();
        assert_eq!(listed.len(), 1);
    }
}
