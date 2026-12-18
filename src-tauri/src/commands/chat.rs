//! Phase 4 Track B commands: conversations, Group Chat streaming, Side
//! Question promotion, shared memory and the project terminal.

use std::sync::Arc;
use std::time::Duration;

use hierarchy_hub::Hub;
use hierarchy_hub::actor::Actor;
use hierarchy_hub::chat::{
    self, Conversation, ConversationKind, GenerateReplyInput, Message, NewMessage,
};
use hierarchy_hub::error::HubError;
use hierarchy_hub::ids::{ConversationId, MemoryId, MessageId, ProjectId, TaskId, WorkspaceId};
use hierarchy_hub::memory::{self, MemoryEntry, MemoryKind, MemoryQuery, MemoryScope, NewMemory};
use hierarchy_hub::terminal::{self, TerminalRunResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;
use ts_rs::TS;

use super::hub_blocking;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ConversationDto {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub kind: String,
    pub task_id: Option<String>,
    pub status: String,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<Conversation> for ConversationDto {
    fn from(conversation: Conversation) -> Self {
        Self {
            id: conversation.id.to_string(),
            project_id: conversation.project_id.to_string(),
            title: conversation.title,
            kind: conversation.kind.as_str().to_string(),
            task_id: conversation.task_id.map(|id| id.to_string()),
            status: conversation.status,
            created_at: conversation.created_at,
            updated_at: conversation.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct MessageDto {
    pub id: String,
    pub conversation_id: String,
    pub sender_kind: String,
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

impl From<Message> for MessageDto {
    fn from(message: Message) -> Self {
        Self {
            id: message.id.to_string(),
            conversation_id: message.conversation_id.to_string(),
            sender_kind: message.sender_kind.as_str().to_string(),
            sender_id: message.sender_id,
            sender_name: message.sender_name,
            sender_tier: message.sender_tier,
            target_agent_id: message.target_agent_id,
            body: message.body,
            workflow: message.workflow,
            attachments: message.attachments,
            model_used: message.model_used,
            tokens_in: message.tokens_in,
            tokens_out: message.tokens_out,
            created_at: message.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ChatSendDto {
    pub sent: MessageDto,
    pub reply: Option<MessageDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct MemoryDto {
    pub id: String,
    pub workspace_id: Option<String>,
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    pub scope: String,
    pub kind: String,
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

impl From<MemoryEntry> for MemoryDto {
    fn from(entry: MemoryEntry) -> Self {
        Self {
            id: entry.id.to_string(),
            workspace_id: entry.workspace_id,
            project_id: entry.project_id,
            task_id: entry.task_id,
            scope: entry.scope.as_str().to_string(),
            kind: entry.kind.as_str().to_string(),
            title: entry.title,
            body: entry.body,
            tags: entry.tags,
            upvotes: entry.upvotes,
            reuse_count: entry.reuse_count,
            created_by: entry.created_by,
            promoted_by: entry.promoted_by,
            created_at: entry.created_at,
            updated_at: entry.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct MemoryInputDto {
    pub workspace_id: Option<String>,
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    pub scope: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct TerminalRunDto {
    pub run_id: String,
    pub exit_code: Option<i32>,
    pub duration_ms: i64,
    pub killed: bool,
    pub timed_out: bool,
}

impl From<TerminalRunResult> for TerminalRunDto {
    fn from(result: TerminalRunResult) -> Self {
        Self {
            run_id: result.run_id,
            exit_code: result.exit_code,
            duration_ms: result.duration_ms,
            killed: result.killed,
            timed_out: result.timed_out,
        }
    }
}

fn parse_project_id(raw: &str) -> Result<ProjectId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("project_id".into()),
        message: "not a valid project id".into(),
    })
}

fn parse_conversation_id(raw: &str) -> Result<ConversationId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("conversation_id".into()),
        message: "not a valid conversation id".into(),
    })
}

fn parse_message_id(raw: &str) -> Result<MessageId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("message_id".into()),
        message: "not a valid message id".into(),
    })
}

fn parse_memory_id(raw: &str) -> Result<MemoryId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("memory_id".into()),
        message: "not a valid memory id".into(),
    })
}

fn parse_optional_workspace_id(raw: Option<&str>) -> Result<Option<WorkspaceId>, HubError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value.parse().map(Some).map_err(|_| HubError::InvalidInput {
            field: Some("workspace_id".into()),
            message: "not a valid workspace id".into(),
        }),
        None => Ok(None),
    }
}

fn parse_optional_project_id(raw: Option<&str>) -> Result<Option<ProjectId>, HubError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value.parse().map(Some).map_err(|_| HubError::InvalidInput {
            field: Some("project_id".into()),
            message: "not a valid project id".into(),
        }),
        None => Ok(None),
    }
}

fn parse_optional_task_id(raw: Option<&str>) -> Result<Option<TaskId>, HubError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value.parse().map(Some).map_err(|_| HubError::InvalidInput {
            field: Some("task_id".into()),
            message: "not a valid task id".into(),
        }),
        None => Ok(None),
    }
}

fn parse_scope(raw: Option<&str>) -> Result<Option<MemoryScope>, HubError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value
            .parse()
            .map(Some)
            .map_err(|message| HubError::InvalidInput {
                field: Some("scope".into()),
                message,
            }),
        None => Ok(None),
    }
}

fn parse_kind(raw: Option<&str>) -> Result<Option<MemoryKind>, HubError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value
            .parse()
            .map(Some)
            .map_err(|message| HubError::InvalidInput {
                field: Some("kind".into()),
                message,
            }),
        None => Ok(None),
    }
}

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(180))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

#[tauri::command]
pub async fn conversation_list(
    state: State<'_, Arc<Hub>>,
    project_id: String,
) -> Result<Vec<ConversationDto>, HubError> {
    let project_id = parse_project_id(&project_id)?;
    let conversations =
        hub_blocking(&state, move |hub| chat::list_conversations(hub, project_id)).await?;
    Ok(conversations.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub async fn conversation_create(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    kind: String,
    title: Option<String>,
    task_id: Option<String>,
) -> Result<ConversationDto, HubError> {
    let project_id = parse_project_id(&project_id)?;
    let kind: ConversationKind = kind.parse().map_err(|message| HubError::InvalidInput {
        field: Some("kind".into()),
        message,
    })?;
    let task_id = parse_optional_task_id(task_id.as_deref())?;
    let conversation = hub_blocking(&state, move |hub| {
        chat::create_conversation(
            hub,
            project_id,
            kind,
            title.as_deref(),
            task_id,
            &Actor::human(),
        )
    })
    .await?;
    Ok(conversation.into())
}

#[tauri::command]
pub async fn conversation_rename(
    state: State<'_, Arc<Hub>>,
    conversation_id: String,
    title: String,
) -> Result<ConversationDto, HubError> {
    let conversation_id = parse_conversation_id(&conversation_id)?;
    let updated = hub_blocking(&state, move |hub| {
        chat::rename_conversation(hub, conversation_id, &title, &Actor::human())
    })
    .await?;
    Ok(updated.into())
}

#[tauri::command]
pub async fn conversation_archive(
    state: State<'_, Arc<Hub>>,
    conversation_id: String,
) -> Result<ConversationDto, HubError> {
    let conversation_id = parse_conversation_id(&conversation_id)?;
    let updated = hub_blocking(&state, move |hub| {
        chat::archive_conversation(hub, conversation_id, &Actor::human())
    })
    .await?;
    Ok(updated.into())
}

#[tauri::command]
pub async fn conversation_fork(
    state: State<'_, Arc<Hub>>,
    conversation_id: String,
    title: Option<String>,
) -> Result<ConversationDto, HubError> {
    let conversation_id = parse_conversation_id(&conversation_id)?;
    let forked = hub_blocking(&state, move |hub| {
        chat::fork_conversation(hub, conversation_id, title.as_deref(), &Actor::human())
    })
    .await?;
    Ok(forked.into())
}

#[tauri::command]
pub async fn conversation_delete(
    state: State<'_, Arc<Hub>>,
    conversation_id: String,
) -> Result<(), HubError> {
    let conversation_id = parse_conversation_id(&conversation_id)?;
    hub_blocking(&state, move |hub| {
        chat::delete_conversation(hub, conversation_id, &Actor::human())
    })
    .await
}

#[tauri::command]
pub async fn conversation_messages(
    state: State<'_, Arc<Hub>>,
    conversation_id: String,
) -> Result<Vec<MessageDto>, HubError> {
    let conversation_id = parse_conversation_id(&conversation_id)?;
    let messages =
        hub_blocking(&state, move |hub| chat::list_messages(hub, conversation_id)).await?;
    Ok(messages.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub async fn chat_send(
    state: State<'_, Arc<Hub>>,
    conversation_id: String,
    body: String,
    target_agent_id: Option<String>,
    provider_id: Option<String>,
    model_id: Option<String>,
) -> Result<ChatSendDto, HubError> {
    let conversation_id = parse_conversation_id(&conversation_id)?;
    let hub = state.inner().clone();
    let body_owned = body.clone();
    let target_owned = target_agent_id.clone();
    let (sent, target) = hub_blocking(&state, move |hub| {
        let conversation = chat::get_conversation(hub, conversation_id)?;
        let resolved = chat::resolve_target_agent(hub, target_owned.as_deref(), &body_owned)?;
        let mut input = NewMessage::new(conversation_id, body_owned);
        input.target_agent_id = resolved.map(|id| id.to_string());
        let sent = chat::send_message(hub, input, &Actor::human())?;
        // A plain human message gets an automatic reply from the highest
        // active tier (bootstrapping a default Leader agent if none exist yet).
        let reply_agent = match resolved {
            Some(id) => Some(id),
            None => Some(chat::ensure_reply_agent(hub, conversation.project_id)?.id),
        };
        Ok((sent, reply_agent))
    })
    .await?;
    let reply = match target {
        Some(agent_id) => {
            chat::generate_reply(
                hub.clone(),
                &http_client(),
                GenerateReplyInput {
                    conversation_id,
                    agent_id,
                    provider_id,
                    model_id,
                },
            )
            .await?
        }
        None => None,
    };
    if let Some(ref reply_msg) = reply
        && let Some(model_used) = reply_msg.model_used.as_deref()
        && let Some((used_provider, used_model)) = model_used.split_once(':')
    {
        let title_hub = hub.clone();
        let used_provider = used_provider.to_string();
        let used_model = used_model.to_string();
        let prompt_text = body.clone();
        let reply_text = reply_msg.body.clone();
        tauri::async_runtime::spawn(async move {
            let client = http_client();
            if let Err(err) = chat::auto_title_conversation(
                title_hub,
                &client,
                conversation_id,
                used_provider,
                used_model,
                prompt_text,
                reply_text,
            )
            .await
            {
                tracing::debug!(error = %err, "auto chat title skipped");
            }
        });
    }
    Ok(ChatSendDto {
        sent: sent.into(),
        reply: reply.map(Into::into),
    })
}

#[tauri::command]
pub async fn chat_side_question_promote(
    state: State<'_, Arc<Hub>>,
    conversation_id: String,
    message_id: String,
) -> Result<MessageDto, HubError> {
    let conversation_id = parse_conversation_id(&conversation_id)?;
    let message_id = parse_message_id(&message_id)?;
    let message = hub_blocking(&state, move |hub| {
        chat::side_question_promote(hub, conversation_id, message_id, &Actor::human())
    })
    .await?;
    Ok(message.into())
}

#[tauri::command]
pub async fn memory_list(
    state: State<'_, Arc<Hub>>,
    workspace_id: Option<String>,
    project_id: Option<String>,
    scope: Option<String>,
    kind: Option<String>,
) -> Result<Vec<MemoryDto>, HubError> {
    let query = MemoryQuery {
        text: None,
        workspace_id: parse_optional_workspace_id(workspace_id.as_deref())?,
        project_id: parse_optional_project_id(project_id.as_deref())?,
        scope: parse_scope(scope.as_deref())?,
        kind: parse_kind(kind.as_deref())?,
        limit: Some(100),
    };
    let entries = hub_blocking(&state, move |hub| memory::list_memory(hub, &query)).await?;
    Ok(entries.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub async fn memory_search(
    state: State<'_, Arc<Hub>>,
    query: String,
    workspace_id: Option<String>,
    project_id: Option<String>,
    scope: Option<String>,
    kind: Option<String>,
    limit: Option<i64>,
) -> Result<Vec<MemoryDto>, HubError> {
    let query = MemoryQuery {
        text: Some(query),
        workspace_id: parse_optional_workspace_id(workspace_id.as_deref())?,
        project_id: parse_optional_project_id(project_id.as_deref())?,
        scope: parse_scope(scope.as_deref())?,
        kind: parse_kind(kind.as_deref())?,
        limit: limit.map(|value| value.clamp(1, 100) as usize),
    };
    let entries = hub_blocking(&state, move |hub| memory::query_memory(hub, &query)).await?;
    Ok(entries.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub async fn memory_create(
    state: State<'_, Arc<Hub>>,
    input: MemoryInputDto,
) -> Result<MemoryDto, HubError> {
    let scope: MemoryScope = input
        .scope
        .parse()
        .map_err(|message| HubError::InvalidInput {
            field: Some("scope".into()),
            message,
        })?;
    let kind: MemoryKind = input
        .kind
        .parse()
        .map_err(|message| HubError::InvalidInput {
            field: Some("kind".into()),
            message,
        })?;
    let new_memory = NewMemory {
        workspace_id: parse_optional_workspace_id(input.workspace_id.as_deref())?,
        project_id: parse_optional_project_id(input.project_id.as_deref())?,
        task_id: parse_optional_task_id(input.task_id.as_deref())?,
        scope,
        kind,
        title: input.title,
        body: input.body,
        tags: input.tags,
        created_by: None,
    };
    let entry = hub_blocking(&state, move |hub| {
        memory::create_memory(hub, new_memory, &Actor::human())
    })
    .await?;
    Ok(entry.into())
}

#[tauri::command]
pub async fn memory_upvote(
    state: State<'_, Arc<Hub>>,
    memory_id: String,
) -> Result<MemoryDto, HubError> {
    let memory_id = parse_memory_id(&memory_id)?;
    let entry = hub_blocking(&state, move |hub| {
        memory::upvote_memory(hub, memory_id, &Actor::human())
    })
    .await?;
    Ok(entry.into())
}

#[tauri::command]
pub async fn memory_promote(
    state: State<'_, Arc<Hub>>,
    memory_id: String,
) -> Result<MemoryDto, HubError> {
    let memory_id = parse_memory_id(&memory_id)?;
    let entry = hub_blocking(&state, move |hub| {
        memory::promote_memory(hub, memory_id, &Actor::human())
    })
    .await?;
    Ok(entry.into())
}

#[tauri::command]
pub async fn memory_delete(state: State<'_, Arc<Hub>>, memory_id: String) -> Result<(), HubError> {
    let memory_id = parse_memory_id(&memory_id)?;
    hub_blocking(&state, move |hub| {
        memory::delete_memory(hub, memory_id, &Actor::human())
    })
    .await
}

#[tauri::command]
pub async fn terminal_run(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    shell: String,
    command: String,
) -> Result<TerminalRunDto, HubError> {
    let project_id = parse_project_id(&project_id)?;
    let result = terminal::terminal_run(state.inner().clone(), project_id, shell, command).await?;
    Ok(result.into())
}

#[tauri::command]
pub async fn terminal_kill(state: State<'_, Arc<Hub>>, run_id: String) -> Result<bool, HubError> {
    hub_blocking(&state, move |hub| terminal::terminal_kill(hub, &run_id)).await
}
