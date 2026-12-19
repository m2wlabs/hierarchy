//! MCP tools: thin wrappers over the same Hub services the Tauri commands use.
//!
//! No logic lives here: every tool parses its JSON arguments, calls a Hub
//! service function with the authenticated agent actor, and serializes the
//! result (or maps a `HubError` to a stable error code) into the tool result.
//! Every mutating service appends its own audit row as `actor_type='agent'`;
//! each tool call also records `mcp.tool_called` in the audit chain.

use std::sync::Arc;

use rmcp::ServerHandler;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    JsonObject, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::auth::AuthedAgent;
use crate::Hub;
use crate::actor::Actor;
use crate::agents::Agent;
use crate::audit::{self, ActorType, AuditEntry};
use crate::cost::{self, UsageInput};
use crate::error::{HubError, HubResult};
use crate::evidence::EvidenceKind;
use crate::evidence::store as evidence_store;
use crate::ids::{ConversationId, EvidenceId, MemoryId, PlanVersionId, ProjectId, StageId, TaskId};
use crate::state::{EventInput, TaskEvent, TaskState};
use crate::task::{Task, repo as task_repo};

#[derive(Clone)]
pub struct HierarchyMcp {
    hub: Arc<Hub>,
}

impl HierarchyMcp {
    pub fn new(hub: Arc<Hub>) -> Self {
        Self { hub }
    }
}

fn record_call(hub: &Hub, authed: &AuthedAgent, tool: &str, ok: bool) {
    let now = hub.clock().now_ms();
    let result = hub.db().write(|tx| {
        audit::append(
            tx,
            AuditEntry {
                actor_type: ActorType::Agent,
                actor_id: Some(authed.agent.id.to_string()),
                ..AuditEntry::new(now, ActorType::Agent, "mcp.tool_called", "agent")
                    .entity_id(authed.agent.id.to_string())
                    .payload(json!({ "tool": tool, "ok": ok }))
            },
        )?;
        Ok(())
    });
    if let Err(err) = result {
        tracing::warn!(tool, error = %err, "failed to record MCP tool call in audit log");
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
struct EmptyArgs {}

#[derive(Debug, Deserialize, JsonSchema)]
struct GetProjectStateArgs {
    project_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct GetAvailableTasksArgs {
    plan_id: Option<String>,
    project_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct TaskIdArgs {
    task_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ClaimTaskArgs {
    task_id: String,
    expected_version: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct RenewTaskLockArgs {
    task_id: String,
    fencing_token: i64,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ReleaseTaskArgs {
    task_id: String,
    fencing_token: Option<i64>,
    reason: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct PostEvidenceArgs {
    task_id: String,
    fencing_token: i64,
    kind: String,
    payload: Value,
    artifact: Option<ArtifactArg>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ArtifactArg {
    filename: Option<String>,
    mime: String,
    data_base64: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ReportHookViolationArgs {
    task_id: String,
    hook_id: Option<String>,
    details: String,
    severity: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ClaimReviewArgs {
    task_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ReleaseReviewArgs {
    task_id: String,
    fencing_token: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ResolveEscalationArgs {
    escalation_id: String,
    action: String,
    guidance: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct GetEscalationsArgs {
    include_resolved: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct RequestReviewArgs {
    task_id: String,
    fencing_token: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct GetReviewQueueArgs {
    plan_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct InspectedEvidenceArg {
    id: String,
    checksum_sha256: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct PostReviewArgs {
    task_id: String,
    approved: bool,
    feedback: Option<String>,
    inspected_evidence: Vec<InspectedEvidenceArg>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SendMessageArgs {
    conversation_id: String,
    body: String,
    target_agent_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct GetMessagesArgs {
    conversation_id: String,
    limit: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct RequestAgentActionArgs {
    conversation_id: String,
    target_agent_id: String,
    body: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct QueryMemoryArgs {
    query: String,
    workspace_id: Option<String>,
    project_id: Option<String>,
    scope: Option<String>,
    kind: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct PostMemoryArgs {
    workspace_id: Option<String>,
    project_id: Option<String>,
    task_id: Option<String>,
    scope: String,
    kind: String,
    title: String,
    body: String,
    tags: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct UpvoteMemoryArgs {
    memory_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CanvasGetGraphArgs {
    project_id: String,
    graph_kind: String,
    zoom_level: Option<i64>,
    parent_id: Option<String>,
    only_unmapped: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CanvasGetUnmappedArgs {
    project_id: String,
    phase_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CanvasSearchIconsArgs {
    query: String,
    category: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CanvasUpsertNodesArgs {
    project_id: String,
    graph_kind: String,
    nodes: Vec<Value>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CanvasUpsertEdgesArgs {
    project_id: String,
    graph_kind: String,
    edges: Vec<Value>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CanvasSyncLiveMapArgs {
    project_id: String,
    batch: Value,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CanvasTracePathArgs {
    project_id: String,
    graph_kind: String,
    start_node_id: String,
    direction: Option<String>,
    max_depth: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CanvasCheckDriftArgs {
    project_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CanvasProposeChangeOrderArgs {
    project_id: String,
    rationale: String,
    proposal: Value,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ReportUsageArgs {
    project_id: String,
    task_id: Option<String>,
    stage_id: Option<String>,
    provider: String,
    model: String,
    input_tokens: Option<i64>,
    output_tokens: Option<i64>,
    cached_tokens: Option<i64>,
    cost_micro_usd: Option<i64>,
    source: Option<String>,
}

fn schema_of<T: JsonSchema>() -> Arc<JsonObject> {
    let schema = schemars::schema_for!(T);
    match serde_json::to_value(schema) {
        Ok(Value::Object(map)) => Arc::new(map),
        _ => Arc::new(JsonObject::new()),
    }
}

/// Tool definitions exposed over MCP (`tools/list`).
pub fn tool_definitions() -> Vec<Tool> {
    let tools = vec![
        Tool::new(
            "register_agent",
            "Return the calling agent's registration record (id, name, tier, declared capabilities). Tokens are issued by the human in the desktop app; this tool identifies the authenticated agent.",
            schema_of::<EmptyArgs>(),
        ),
        Tool::new(
            "get_project_state",
            "Return the project, its current locked plan and the stage/phase/task tree.",
            schema_of::<GetProjectStateArgs>(),
        ),
        Tool::new(
            "get_available_tasks",
            "List pending tasks that are ready to claim now for the calling agent (dependencies merged, locks free, tier/capabilities met).",
            schema_of::<GetAvailableTasksArgs>(),
        ),
        Tool::new(
            "get_task_context",
            "Return everything an agent needs for one task: definition, dependency states, latest attempt diagnostics, evidence, rejection feedback, worktree path and lessons (empty in Phase 2).",
            schema_of::<TaskIdArgs>(),
        ),
        Tool::new(
            "claim_task",
            "Claim a pending task and start it (grants a timed lease with a fencing token and creates the task worktree).",
            schema_of::<ClaimTaskArgs>(),
        ),
        Tool::new(
            "renew_task_lock",
            "Extend the calling agent's lease on a task it holds. Requires the current fencing token.",
            schema_of::<RenewTaskLockArgs>(),
        ),
        Tool::new(
            "release_task",
            "Release a task held by the calling agent. Requires the current fencing token.",
            schema_of::<ReleaseTaskArgs>(),
        ),
        Tool::new(
            "post_evidence",
            "Post one evidence record for a task the calling agent holds and run the Phase 3 validation pipeline (structural, per-kind, anti-fake, hooks). Requires the current fencing token. Optional vault artifact (base64) for screenshots/logs.",
            schema_of::<PostEvidenceArgs>(),
        ),
        Tool::new(
            "request_review",
            "Confirm that a task's posted evidence is complete and move it to the review queue (idempotent when already in review).",
            schema_of::<RequestReviewArgs>(),
        ),
        Tool::new(
            "get_review_queue",
            "List tasks waiting for review that the calling agent is eligible to review (policy tier, allowlist/pin, capabilities, independence, active review lease).",
            schema_of::<GetReviewQueueArgs>(),
        ),
        Tool::new(
            "post_review",
            "Approve or reject a task in review. The reviewer must be eligible under the effective review policy, must not have worked any attempt on the task, and must inspect the exact latest evidence set.",
            schema_of::<PostReviewArgs>(),
        ),
        Tool::new(
            "check_hooks",
            "Dry-run the effective hooks for a task at every boundary (same engine as validation, no state change).",
            schema_of::<TaskIdArgs>(),
        ),
        Tool::new(
            "report_hook_violation",
            "Self-report a hook violation on a task. Recorded and audited; a critical violation opens an escalation.",
            schema_of::<ReportHookViolationArgs>(),
        ),
        Tool::new(
            "claim_review",
            "Claim a fenced review lease for a task in review that the calling agent is eligible to review.",
            schema_of::<ClaimReviewArgs>(),
        ),
        Tool::new(
            "release_review",
            "Release the calling agent's review lease on a task.",
            schema_of::<ReleaseReviewArgs>(),
        ),
        Tool::new(
            "get_escalations",
            "List open escalations visible to the calling agent (assigned leaders see theirs plus human-level ones).",
            schema_of::<GetEscalationsArgs>(),
        ),
        Tool::new(
            "resolve_escalation",
            "Resolve an escalation as the assigned leader: send_back_with_guidance, reassign (excludes the failing agent), or request_human.",
            schema_of::<ResolveEscalationArgs>(),
        ),
        Tool::new(
            "report_usage",
            "Phase 2 addition: report token usage for a project/task/stage so the cost guard evaluates budgets.",
            schema_of::<ReportUsageArgs>(),
        ),
        Tool::new(
            "send_message",
            "Send a message into a Group Chat, Side Question or direct conversation as the calling agent. Every message is mirrored into the human-visible transcript; only agents targeted by the message receive it in their private context.",
            schema_of::<SendMessageArgs>(),
        ),
        Tool::new(
            "get_messages",
            "List the human-visible messages of a conversation (optionally only the last N).",
            schema_of::<GetMessagesArgs>(),
        ),
        Tool::new(
            "request_agent_action",
            "Send a structured action request to another active agent in a conversation. The request is mirrored into the human-visible Group Chat and targeted at that agent only.",
            schema_of::<RequestAgentActionArgs>(),
        ),
        Tool::new(
            "query_memory",
            "Search shared memory ranked by BM25, upvotes, reuse and scope priority. Mandatory before claiming or starting work so known pitfalls surface automatically.",
            schema_of::<QueryMemoryArgs>(),
        ),
        Tool::new(
            "post_memory",
            "Create a shared memory entry. Secrets and PII are redacted before storage. Scope is project, workspace or global.",
            schema_of::<PostMemoryArgs>(),
        ),
        Tool::new(
            "upvote_memory",
            "Upvote a shared memory entry so useful lessons surface higher and can be promoted.",
            schema_of::<UpvoteMemoryArgs>(),
        ),
        Tool::new(
            "canvas_get_graph",
            "Read nodes, edges, open drift violations and lock state of the Architecture Plan or Live Codebase Map. Optional zoom_level, parent_id and only_unmapped filters.",
            schema_of::<CanvasGetGraphArgs>(),
        ),
        Tool::new(
            "canvas_get_unmapped",
            "List live Z2 merged files in a project or phase that still have mapped_state='unmapped'. Leaders must map these before a phase can close.",
            schema_of::<CanvasGetUnmappedArgs>(),
        ),
        Tool::new(
            "canvas_search_icons",
            "Search the offline architecture icon core pack and local icon cache by query and optional category.",
            schema_of::<CanvasSearchIconsArgs>(),
        ),
        Tool::new(
            "canvas_upsert_nodes",
            "Create or update canvas nodes (Z0/Z1/Z2/Z3). Draft blueprint: human or chosen AI only while unlocked; live map: Leader only. Live file paths are verified on disk.",
            schema_of::<CanvasUpsertNodesArgs>(),
        ),
        Tool::new(
            "canvas_upsert_edges",
            "Create or update typed orthogonal edges with protocol labels and evidence paths. Live edges run an immediate architecture drift check.",
            schema_of::<CanvasUpsertEdgesArgs>(),
        ),
        Tool::new(
            "canvas_sync_live_map",
            "Leader-only atomic batch: map unmapped files into modules, upsert live modules/contracts/edges, verify every path on disk, and run the drift check.",
            schema_of::<CanvasSyncLiveMapArgs>(),
        ),
        Tool::new(
            "canvas_trace_path",
            "Trace downstream, upstream or both directions from a node and return hop distances, traversed edges and structural diagnostics (cycles, dead ends, orphans, unguarded entrypoints, hotspots).",
            schema_of::<CanvasTracePathArgs>(),
        ),
        Tool::new(
            "canvas_check_drift",
            "Return all open architectural drift violations and the unmapped file count/paths for a project.",
            schema_of::<CanvasCheckDriftArgs>(),
        ),
        Tool::new(
            "canvas_propose_change_order",
            "Leader-only: propose a structured node/edge diff against the locked Architecture Plan for human approval.",
            schema_of::<CanvasProposeChangeOrderArgs>(),
        ),
    ];
    let mut all = tools;
    all.extend(super::browser_tools::tool_definitions());
    all
}

fn parse_args<T: for<'de> Deserialize<'de>>(args: Value) -> HubResult<T> {
    let args = match args {
        Value::Null => json!({}),
        other => other,
    };
    serde_json::from_value(args).map_err(|err| HubError::InvalidInput {
        field: Some("arguments".into()),
        message: err.to_string(),
    })
}

fn parse_task_id(raw: &str) -> HubResult<TaskId> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("task_id".into()),
        message: "not a valid task id".into(),
    })
}

fn parse_project_id(raw: &str) -> HubResult<ProjectId> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("project_id".into()),
        message: "not a valid project id".into(),
    })
}

fn parse_plan_id(raw: &str) -> HubResult<PlanVersionId> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("plan_id".into()),
        message: "not a valid plan version id".into(),
    })
}

fn parse_conversation_id(raw: &str) -> HubResult<ConversationId> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("conversation_id".into()),
        message: "not a valid conversation id".into(),
    })
}

fn parse_memory_id(raw: &str) -> HubResult<MemoryId> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("memory_id".into()),
        message: "not a valid memory id".into(),
    })
}

fn parse_optional_workspace_id(raw: Option<&str>) -> HubResult<Option<crate::ids::WorkspaceId>> {
    match raw {
        Some(value) => value.parse().map(Some).map_err(|_| HubError::InvalidInput {
            field: Some("workspace_id".into()),
            message: "not a valid workspace id".into(),
        }),
        None => Ok(None),
    }
}

fn parse_optional_project_id(raw: Option<&str>) -> HubResult<Option<ProjectId>> {
    match raw {
        Some(value) => value.parse().map(Some).map_err(|_| HubError::InvalidInput {
            field: Some("project_id".into()),
            message: "not a valid project id".into(),
        }),
        None => Ok(None),
    }
}

fn parse_optional_task_id(raw: Option<&str>) -> HubResult<Option<TaskId>> {
    match raw {
        Some(value) => value.parse().map(Some).map_err(|_| HubError::InvalidInput {
            field: Some("task_id".into()),
            message: "not a valid task id".into(),
        }),
        None => Ok(None),
    }
}

fn agent_json(agent: &Agent) -> Value {
    json!({
        "id": agent.id.to_string(),
        "name": agent.name,
        "provider": agent.provider,
        "model": agent.model,
        "tier": agent.tier.as_str(),
        "declared_capabilities": agent.declared_capabilities,
        "trust_state": agent.trust_state.as_str(),
        "status": agent.status.as_str(),
        "last_seen_at": agent.last_seen_at,
        "created_at": agent.created_at,
    })
}

fn task_summary(task: &Task) -> Value {
    json!({
        "id": task.id.to_string(),
        "phase_id": task.phase_id.to_string(),
        "ordinal": task.ordinal,
        "title": task.title,
        "state": task.state.as_str(),
        "version": task.version,
        "assigned_agent_id": task.assigned_agent_id.map(|id| id.to_string()),
        "rejection_count": task.rejection_count,
        "block_reason": task.block_reason,
        "resume_to": task.resume_to.map(|s| s.as_str()),
        "merge_status": task.merge_status.as_str(),
        "merge_error": task.merge_error,
        "branch_name": task.branch_name,
        "worktree_path": task.worktree_path,
        "min_tier": task.min_tier.as_str(),
        "required_capabilities": task.required_capabilities(),
        "required_evidence": serde_json::from_str::<Value>(&task.required_evidence_json)
            .unwrap_or_else(|_| json!([])),
        "lock_keys": task.lock_keys(),
        "touches_paths": task.touches_paths(),
    })
}

fn task_full(task: &Task) -> Value {
    let mut value = task_summary(task);
    if let Value::Object(map) = &mut value {
        map.insert("description".into(), json!(task.description));
        map.insert("base_commit".into(), json!(task.base_commit));
        map.insert("head_commit".into(), json!(task.head_commit));
        map.insert("merge_commit".into(), json!(task.merge_commit));
        map.insert("created_at".into(), json!(task.created_at));
        map.insert("updated_at".into(), json!(task.updated_at));
    }
    value
}

fn evidence_json(evidence: &evidence_store::Evidence) -> Value {
    let redacted = evidence_store::redacted_payload_json(evidence);
    json!({
        "id": evidence.id.to_string(),
        "task_id": evidence.task_id.to_string(),
        "attempt_id": evidence.attempt_id.map(|id| id.to_string()),
        "agent_id": evidence.agent_id,
        "kind": evidence.kind.as_str(),
        "checksum_sha256": evidence.checksum_sha256,
        "payload": serde_json::from_str::<Value>(&redacted)
            .unwrap_or(Value::String(redacted)),
        "created_at": evidence.created_at,
    })
}

fn alert_json(alert: &cost::BudgetAlert) -> Value {
    json!({
        "budget_id": alert.budget_id,
        "scope": alert.scope,
        "scope_id": alert.scope_id,
        "threshold_pct": alert.threshold_pct,
        "used_cost_micro_usd": alert.used_cost_micro_usd,
        "cost_limit_micro_usd": alert.cost_limit_micro_usd,
        "action": alert.action.as_str(),
    })
}

fn load_task(hub: &Hub, task_id: TaskId) -> HubResult<Task> {
    hub.db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or(HubError::TaskNotFound {
            id: task_id.to_string(),
        })
}

fn error_payload(err: &HubError) -> String {
    let mut error = json!({
        "code": err.code(),
        "message": err.to_string(),
        "retryable": err.retryable(),
    });
    if let Some(findings) = err.findings()
        && let Value::Object(map) = &mut error
    {
        map.insert("findings".into(), findings);
    }
    json!({ "error": error }).to_string()
}

fn dispatch(hub: &Hub, authed: &AuthedAgent, tool: &str, args: Value) -> HubResult<Value> {
    let actor: &Actor = &authed.actor;
    match tool {
        "register_agent" => {
            let _: EmptyArgs = parse_args(args)?;
            Ok(agent_json(&authed.agent))
        }
        "get_project_state" => {
            let args: GetProjectStateArgs = parse_args(args)?;
            let project_id = parse_project_id(&args.project_id)?;
            let project = crate::project::get(hub, project_id)?;
            let mut plan_json = Value::Null;
            let mut stages_json = json!([]);
            if let Some(plan_id) = project.current_plan_version_id {
                let plan = crate::plan::get(hub, plan_id)?;
                let tree = crate::plan::tree(hub, plan_id)?;
                plan_json = json!({
                    "id": plan.id.to_string(),
                    "version": plan.version,
                    "status": plan.status.as_str(),
                    "spec_hash": plan.spec_hash,
                    "locked_at": plan.locked_at,
                });
                stages_json = Value::Array(
                    tree.into_iter()
                        .map(|stage| {
                            json!({
                                "id": stage.id.to_string(),
                                "ordinal": stage.ordinal,
                                "name": stage.name,
                                "status": stage.status,
                                "phases": stage
                                    .phases
                                    .into_iter()
                                    .map(|phase| {
                                        json!({
                                            "id": phase.id.to_string(),
                                            "ordinal": phase.ordinal,
                                            "name": phase.name,
                                            "status": phase.status,
                                            "tasks": phase.tasks.iter().map(task_summary).collect::<Vec<_>>(),
                                        })
                                    })
                                    .collect::<Vec<_>>(),
                            })
                        })
                        .collect(),
                );
            }
            Ok(json!({
                "project": {
                    "id": project.id.to_string(),
                    "workspace_id": project.workspace_id.to_string(),
                    "name": project.name,
                    "status": project.status.as_str(),
                    "paused_reason": project.paused_reason,
                    "base_branch": project.base_branch,
                    "integration_branch": project.integration_branch,
                    "current_plan_version_id": project.current_plan_version_id.map(|id| id.to_string()),
                },
                "plan": plan_json,
                "stages": stages_json,
            }))
        }
        "get_available_tasks" => {
            let args: GetAvailableTasksArgs = parse_args(args)?;
            let plan_id: PlanVersionId = match (args.plan_id, args.project_id) {
                (Some(raw), _) => parse_plan_id(&raw)?,
                (None, Some(raw)) => {
                    let project = crate::project::get(hub, parse_project_id(&raw)?)?;
                    project
                        .current_plan_version_id
                        .ok_or_else(|| HubError::InvalidInput {
                            field: Some("project_id".into()),
                            message: "project has no locked plan yet".into(),
                        })?
                }
                (None, None) => {
                    return Err(HubError::InvalidInput {
                        field: Some("plan_id".into()),
                        message: "plan_id or project_id is required".into(),
                    });
                }
            };
            // Lazy sweep, as required for claim/get_available_tasks.
            if let Err(err) = crate::lease::sweep(hub, hub.clock().now_ms()) {
                tracing::warn!(error = %err, "lazy lease sweep before get_available_tasks failed");
            }
            let tasks = crate::locks::available_tasks(hub, plan_id, Some(actor))?;
            Ok(json!({
                "plan_id": plan_id.to_string(),
                // Compact list: the agent calls get_task_context for evidence,
                // resource and worktree details of a chosen task.
                "tasks": tasks
                    .iter()
                    .map(|task| json!({
                        "id": task.id.to_string(),
                        "title": task.title,
                        "state": "pending",
                        "version": task.version,
                    }))
                    .collect::<Vec<_>>(),
            }))
        }
        "get_task_context" => {
            let args: TaskIdArgs = parse_args(args)?;
            let task_id = parse_task_id(&args.task_id)?;
            let task = load_task(hub, task_id)?;
            let (
                dependencies,
                latest_diagnostics,
                evidence,
                rejection_feedback,
                validation_findings,
                guidance,
                open_escalations,
            ) = hub.db().read(|conn| {
                let dependencies = task_repo::dependency_status(conn, task_id)?
                    .into_iter()
                    .map(|(id, state, merge)| {
                        json!({
                            "task_id": id.to_string(),
                            "state": state.as_str(),
                            "merge_status": merge.as_str(),
                        })
                    })
                    .collect::<Vec<_>>();

                let latest_diagnostics: Option<Value> = conn
                    .query_row(
                        "SELECT attempt_no, agent_id, started_at, ended_at, end_reason,
                                    base_commit, head_commit, diagnostic_json
                             FROM task_attempts WHERE task_id = ?1
                             ORDER BY attempt_no DESC LIMIT 1",
                        [task_id.to_string()],
                        |row| {
                            Ok(json!({
                                "attempt_no": row.get::<_, i64>(0)?,
                                "agent_id": row.get::<_, Option<String>>(1)?,
                                "started_at": row.get::<_, i64>(2)?,
                                "ended_at": row.get::<_, Option<i64>>(3)?,
                                "end_reason": row.get::<_, Option<String>>(4)?,
                                "base_commit": row.get::<_, Option<String>>(5)?,
                                "head_commit": row.get::<_, Option<String>>(6)?,
                                "diagnostic": serde_json::from_str::<Value>(
                                    &row.get::<_, String>(7)?,
                                )
                                .unwrap_or(Value::Null),
                            }))
                        },
                    )
                    .ok();

                let evidence = evidence_store::latest_for_task(conn, task_id)?
                    .iter()
                    .map(evidence_json)
                    .collect::<Vec<_>>();

                let mut stmt = conn.prepare(
                    "SELECT reviewer_agent_id, feedback, created_at
                         FROM reviews WHERE task_id = ?1 AND decision = 'rejected'
                         ORDER BY created_at DESC, id DESC LIMIT 5",
                )?;
                let rejection_feedback = stmt
                    .query_map([task_id.to_string()], |row| {
                        Ok(json!({
                            "reviewer_agent_id": row.get::<_, Option<String>>(0)?,
                            "feedback": row.get::<_, Option<String>>(1)?,
                            "created_at": row.get::<_, i64>(2)?,
                        }))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let validation_findings: Value =
                    crate::evidence::validate::validation_run_in_conn(conn, task_id)?
                        .map(|run| {
                            json!({
                                "outcome": run.outcome,
                                "findings": serde_json::from_str::<Value>(&run.findings_json)
                                    .unwrap_or_else(|_| json!([])),
                                "created_at": run.created_at,
                            })
                        })
                        .unwrap_or(Value::Null);
                let guidance = crate::escalation::guidance_for_task(conn, task_id)?;
                let open_escalations: Vec<Value> = crate::escalation::list(conn)?
                    .into_iter()
                    .filter(|escalation| {
                        escalation.task_id == task_id && escalation.status == "open"
                    })
                    .map(|escalation| {
                        json!({
                            "id": escalation.id.to_string(),
                            "level": escalation.level,
                            "reason": escalation.reason,
                            "leader_agent_id": escalation.leader_agent_id,
                            "deadline_at": escalation.deadline_at,
                        })
                    })
                    .collect();

                Ok((
                    dependencies,
                    latest_diagnostics,
                    evidence,
                    rejection_feedback,
                    validation_findings,
                    guidance,
                    open_escalations,
                ))
            })?;
            Ok(json!({
                "task": task_full(&task),
                "worktree_path": task.worktree_path,
                "branch_name": task.branch_name,
                "dependencies": dependencies,
                "latest_diagnostics": latest_diagnostics,
                "evidence": evidence,
                "rejection_feedback": rejection_feedback,
                // Lessons are a Phase 2 stub: memory arrives in a later phase.
                "lessons": [],
                "validation_findings": validation_findings,
                "guidance": guidance,
                "escalations": open_escalations,
                "canvas_guidance": {
                    "read_only": actor.tier != Some(crate::tier::Tier::Leader) && !actor.is_human(),
                    "leader_playbook": [
                        "Workers are read-only on the System Canvas; Leaders own the Live Codebase Map.",
                        "After a merge, call canvas_get_unmapped and organize real file nodes with canvas_upsert_nodes and canvas_upsert_edges.",
                        "Call canvas_check_drift before advancing a phase; unmapped files and architecture drift hard-block progress.",
                        "Once the Architecture Plan is locked, use canvas_propose_change_order instead of direct blueprint edits.",
                        "Use canvas_trace_path to inspect downstream hops, upstream callers, cycles and hotspots."
                    ]
                },
            }))
        }
        "claim_task" => {
            let args: ClaimTaskArgs = parse_args(args)?;
            let task_id = parse_task_id(&args.task_id)?;
            let claim = hub.apply_event(
                task_id,
                TaskEvent::Claim,
                actor,
                EventInput {
                    expected_version: args.expected_version,
                    ..Default::default()
                },
            )?;
            let grant = claim
                .lease
                .ok_or_else(|| HubError::internal("claim did not grant a lease"))?;
            // The spec's MCP tool set has no separate `start_task`, so
            // `claim_task` claims and immediately starts the task: the worktree
            // is created and the task is ready for `post_evidence`.
            match hub.apply_event(
                task_id,
                TaskEvent::Start,
                actor,
                EventInput {
                    expected_version: Some(claim.task.version),
                    fencing_token: Some(grant.fencing_token),
                    ..Default::default()
                },
            ) {
                Ok(started) => Ok(json!({
                    "task": task_full(&started.task),
                    "lease": {
                        "lease_id": grant.lease_id.to_string(),
                        "fencing_token": grant.fencing_token,
                        "expires_at": grant.expires_at,
                    },
                })),
                Err(err) => {
                    // Never leave a claimed task without a worktree: release
                    // the lease we just granted before surfacing the error.
                    let _ = hub.apply_event(
                        task_id,
                        TaskEvent::Release,
                        actor,
                        EventInput {
                            fencing_token: Some(grant.fencing_token),
                            reason: Some("start_failed".into()),
                            ..Default::default()
                        },
                    );
                    Err(err)
                }
            }
        }
        "renew_task_lock" => {
            let args: RenewTaskLockArgs = parse_args(args)?;
            let task_id = parse_task_id(&args.task_id)?;
            let lease = crate::lease::renew(hub, task_id, args.fencing_token, actor)?;
            Ok(json!({
                "lease_id": lease.id.to_string(),
                "task_id": lease.task_id.to_string(),
                "fencing_token": lease.fencing_token,
                "acquired_at": lease.acquired_at,
                "expires_at": lease.expires_at,
                "renewals": lease.renewals,
            }))
        }
        "release_task" => {
            let args: ReleaseTaskArgs = parse_args(args)?;
            let task_id = parse_task_id(&args.task_id)?;
            let result = hub.apply_event(
                task_id,
                TaskEvent::Release,
                actor,
                EventInput {
                    fencing_token: args.fencing_token,
                    reason: args.reason,
                    ..Default::default()
                },
            )?;
            Ok(json!({ "task": task_full(&result.task) }))
        }
        "post_evidence" => {
            let args: PostEvidenceArgs = parse_args(args)?;
            let task_id = parse_task_id(&args.task_id)?;
            let kind: EvidenceKind = args.kind.parse().map_err(|_| HubError::InvalidInput {
                field: Some("kind".into()),
                message: "kind must be test_output, file_diff, screenshot, command_result, log_output or assertion".into(),
            })?;
            let artifact = args
                .artifact
                .map(|artifact| evidence_store::EvidenceArtifactInput {
                    filename: artifact.filename,
                    mime: artifact.mime,
                    data_base64: artifact.data_base64,
                });
            let evidence = evidence_store::post_evidence_with_artifact(
                hub,
                task_id,
                actor,
                args.fencing_token,
                kind,
                args.payload,
                artifact,
            )?;
            let task = load_task(hub, task_id)?;
            Ok(json!({
                "evidence": evidence_json(&evidence),
                "task": task_summary(&task),
            }))
        }
        "request_review" => {
            let args: RequestReviewArgs = parse_args(args)?;
            let task_id = parse_task_id(&args.task_id)?;
            let task = load_task(hub, task_id)?;
            if task.state == TaskState::InReview {
                return Ok(json!({ "task": task_summary(&task) }));
            }
            if task.state != TaskState::EvidencePosted {
                return Err(HubError::IllegalTransition {
                    task_id: task_id.to_string(),
                    from: task.state.as_str().to_string(),
                    event: "request_review".into(),
                });
            }
            if task.assigned_agent_id.map(|id| id.to_string()) != actor.id {
                return Err(HubError::Forbidden {
                    action: "request_review".into(),
                    actor: kind_name(actor),
                });
            }
            if args.fencing_token.is_some() {
                let now = hub.clock().now_ms();
                hub.db().read(|conn| {
                    crate::state::machine::ensure_agent_mutation(
                        conn,
                        &task,
                        actor,
                        args.fencing_token,
                        now,
                    )
                })?;
            }
            let outcome = crate::evidence::validate::validate_and_apply(hub, task_id)?;
            if outcome.ran && !outcome.passed {
                return Err(HubError::EvidenceInvalid {
                    task_id: task_id.to_string(),
                    missing: outcome
                        .missing
                        .iter()
                        .map(|kind| kind.as_str().to_string())
                        .collect(),
                    message: outcome.message(),
                    findings: outcome.findings,
                });
            }
            let task = load_task(hub, task_id)?;
            Ok(json!({ "task": task_summary(&task) }))
        }
        "get_review_queue" => {
            let args: GetReviewQueueArgs = parse_args(args)?;
            let plan = match args.plan_id {
                Some(raw) => Some(parse_plan_id(&raw)?),
                None => None,
            };
            let tasks = crate::review::review_queue_for_actor(hub, plan, actor)?;
            let mut queue = Vec::with_capacity(tasks.len());
            for task in tasks {
                let evidence = hub
                    .db()
                    .read(|conn| evidence_store::latest_for_task(conn, task.id))?;
                let review_lease = hub
                    .db()
                    .read(|conn| crate::review::policy::active_lease_in_conn(conn, task.id))?;
                queue.push(json!({
                    "task": task_summary(&task),
                    "latest_evidence": evidence.iter().map(evidence_json).collect::<Vec<_>>(),
                    "review_lease": review_lease.map(|lease| json!({
                        "reviewer_agent_id": lease.reviewer_agent_id.to_string(),
                        "expires_at": lease.expires_at,
                    })),
                }));
            }
            Ok(json!({ "queue": queue }))
        }
        "post_review" => {
            let args: PostReviewArgs = parse_args(args)?;
            let task_id = parse_task_id(&args.task_id)?;
            let mut inspected = Vec::with_capacity(args.inspected_evidence.len());
            for item in args.inspected_evidence {
                let id: EvidenceId = item.id.parse().map_err(|_| HubError::InvalidInput {
                    field: Some("inspected_evidence".into()),
                    message: format!("'{}' is not a valid evidence id", item.id),
                })?;
                inspected.push((id, item.checksum_sha256));
            }
            let outcome = crate::review::post_review(
                hub,
                task_id,
                actor,
                args.approved,
                args.feedback.as_deref(),
                inspected,
            )?;
            Ok(json!({
                "review_id": outcome.review_id.to_string(),
                "task": task_summary(&outcome.task),
                "merge": outcome.merge.map(|merge| json!({
                    "merged": merge.merged,
                    "merge_commit": merge.merge_commit,
                    "changed_files": merge.changed_files,
                    "conflict_files": merge.conflict_files,
                    "message": merge.message,
                })),
            }))
        }
        "check_hooks" => {
            let args: TaskIdArgs = parse_args(args)?;
            let task_id = parse_task_id(&args.task_id)?;
            crate::evidence::validate::check_hooks_dry_run(hub, task_id)
        }
        "report_hook_violation" => {
            let args: ReportHookViolationArgs = parse_args(args)?;
            let task_id = parse_task_id(&args.task_id)?;
            let task = load_task(hub, task_id)?;
            let details = args.details.trim();
            if details.is_empty() {
                return Err(HubError::invalid_input("details must not be empty"));
            }
            if let Some(raw) = &args.hook_id {
                let hook_id: crate::ids::HookId =
                    raw.parse().map_err(|_| HubError::InvalidInput {
                        field: Some("hook_id".into()),
                        message: "not a valid hook id".into(),
                    })?;
                hub.db().read(|conn| {
                    if crate::hooks::get_hook(conn, hook_id)?.is_none() {
                        return Err(HubError::InvalidInput {
                            field: Some("hook_id".into()),
                            message: format!("hook not found: {hook_id}"),
                        });
                    }
                    Ok(())
                })?;
            }
            let now = hub.clock().now_ms();
            hub.db().write(|tx| {
                audit::append(
                    tx,
                    AuditEntry {
                        actor_type: ActorType::Agent,
                        actor_id: Some(authed.agent.id.to_string()),
                        ..AuditEntry::new(now, ActorType::Agent, "hook.violation_reported", "task")
                            .entity_id(task_id.to_string())
                            .payload(json!({
                                "hookId": args.hook_id,
                                "details": details,
                                "severity": args.severity.as_deref().unwrap_or("warning"),
                            }))
                    },
                )?;
                Ok(())
            })?;
            let critical = args
                .severity
                .as_deref()
                .map(|value| value.eq_ignore_ascii_case("critical"))
                .unwrap_or(false);
            let escalation = if critical {
                Some(crate::escalation::open_escalation(
                    hub,
                    task.id,
                    "critical_hook_violation",
                    None,
                )?)
            } else {
                None
            };
            Ok(json!({
                "recorded": true,
                "task_id": task_id.to_string(),
                "escalation_id": escalation.map(|e| e.id.to_string()),
            }))
        }
        "claim_review" => {
            let args: ClaimReviewArgs = parse_args(args)?;
            let task_id = parse_task_id(&args.task_id)?;
            let grant = crate::review::claim_review(hub, task_id, actor)?;
            Ok(json!({
                "lease_id": grant.lease_id.to_string(),
                "request_id": grant.request_id.to_string(),
                "task_id": grant.task_id.to_string(),
                "reviewer_agent_id": grant.reviewer_agent_id.to_string(),
                "fencing_token": grant.fencing_token,
                "expires_at": grant.expires_at,
            }))
        }
        "release_review" => {
            let args: ReleaseReviewArgs = parse_args(args)?;
            let task_id = parse_task_id(&args.task_id)?;
            crate::review::release_review(hub, task_id, args.fencing_token, actor)?;
            Ok(json!({ "released": true, "task_id": task_id.to_string() }))
        }
        "get_escalations" => {
            let args: GetEscalationsArgs = parse_args(args)?;
            let escalations = crate::escalation::list_for_actor(
                hub,
                actor,
                args.include_resolved.unwrap_or(false),
            )?;
            Ok(json!({
                "escalations": escalations
                    .iter()
                    .map(|escalation| json!({
                        "id": escalation.id.to_string(),
                        "task_id": escalation.task_id.to_string(),
                        "level": escalation.level,
                        "status": escalation.status,
                        "reason": escalation.reason,
                        "leader_agent_id": escalation.leader_agent_id,
                        "deadline_at": escalation.deadline_at,
                        "created_at": escalation.created_at,
                        "resolved_at": escalation.resolved_at,
                        "resolution": escalation.resolution,
                    }))
                    .collect::<Vec<_>>(),
            }))
        }
        "resolve_escalation" => {
            let args: ResolveEscalationArgs = parse_args(args)?;
            let escalation_id: crate::ids::EscalationId =
                args.escalation_id
                    .parse()
                    .map_err(|_| HubError::InvalidInput {
                        field: Some("escalation_id".into()),
                        message: "not a valid escalation id".into(),
                    })?;
            let task = crate::escalation::resolve_escalation(
                hub,
                escalation_id,
                &args.action,
                args.guidance.as_deref(),
                actor,
            )?;
            Ok(json!({ "task": task_summary(&task) }))
        }
        "report_usage" => {
            let args: ReportUsageArgs = parse_args(args)?;
            let project_id = parse_project_id(&args.project_id)?;
            let task_id = match args.task_id {
                Some(raw) => Some(parse_task_id(&raw)?),
                None => None,
            };
            let stage_id: Option<StageId> = match args.stage_id {
                Some(raw) => Some(raw.parse().map_err(|_| HubError::InvalidInput {
                    field: Some("stage_id".into()),
                    message: "not a valid stage id".into(),
                })?),
                None => None,
            };
            let outcome = cost::report_usage(
                hub,
                UsageInput {
                    project_id,
                    task_id,
                    stage_id,
                    agent_id: actor.id_str().map(str::to_string),
                    provider: args.provider,
                    model: args.model,
                    input_tokens: args.input_tokens.unwrap_or(0),
                    output_tokens: args.output_tokens.unwrap_or(0),
                    cached_tokens: args.cached_tokens.unwrap_or(0),
                    cost_micro_usd: args.cost_micro_usd,
                    source: args.source.unwrap_or_else(|| "mcp".into()),
                },
            )?;
            Ok(json!({
                "usage_id": outcome.usage_id,
                "cost_micro_usd": outcome.cost_micro_usd,
                "warnings": outcome.warnings.iter().map(alert_json).collect::<Vec<_>>(),
                "breaches": outcome.breaches.iter().map(alert_json).collect::<Vec<_>>(),
                "enforcement_errors": outcome.enforcement_errors.iter().map(|err| json!({
                    "budget_id": err.budget_id,
                    "scope": err.scope,
                    "scope_id": err.scope_id,
                    "action": err.action.as_str(),
                    "error": err.error,
                })).collect::<Vec<_>>(),
            }))
        }
        "send_message" => {
            let args: SendMessageArgs = parse_args(args)?;
            let conversation_id = parse_conversation_id(&args.conversation_id)?;
            let mut input = crate::chat::NewMessage::new(conversation_id, args.body);
            input.target_agent_id = args.target_agent_id;
            let message = crate::chat::send_message(hub, input, actor)?;
            Ok(json!({ "message": crate::chat::message_json(&message) }))
        }
        "get_messages" => {
            let args: GetMessagesArgs = parse_args(args)?;
            let conversation_id = parse_conversation_id(&args.conversation_id)?;
            let mut messages = crate::chat::list_messages(hub, conversation_id)?;
            if let Some(limit) = args.limit {
                let limit = limit.clamp(1, 500) as usize;
                if messages.len() > limit {
                    messages = messages.split_off(messages.len() - limit);
                }
            }
            Ok(json!({
                "messages": messages.iter().map(crate::chat::message_json).collect::<Vec<_>>(),
            }))
        }
        "request_agent_action" => {
            let args: RequestAgentActionArgs = parse_args(args)?;
            let conversation_id = parse_conversation_id(&args.conversation_id)?;
            let target = crate::chat::resolve_target_agent(hub, Some(&args.target_agent_id), "")?
                .ok_or_else(|| HubError::InvalidInput {
                field: Some("target_agent_id".into()),
                message: "target agent must exist and be active".into(),
            })?;
            let mut input = crate::chat::NewMessage::new(conversation_id, args.body);
            input.target_agent_id = Some(target.to_string());
            input.workflow =
                Some(json!({ "action_request": true, "requested_by": actor.id_str() }));
            let message = crate::chat::send_message(hub, input, actor)?;
            Ok(json!({ "message": crate::chat::message_json(&message) }))
        }
        "query_memory" => {
            let args: QueryMemoryArgs = parse_args(args)?;
            let scope = match args
                .scope
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                Some(raw) => Some(raw.parse::<crate::memory::MemoryScope>().map_err(|err| {
                    HubError::InvalidInput {
                        field: Some("scope".into()),
                        message: err,
                    }
                })?),
                None => None,
            };
            let kind = match args
                .kind
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                Some(raw) => Some(raw.parse::<crate::memory::MemoryKind>().map_err(|err| {
                    HubError::InvalidInput {
                        field: Some("kind".into()),
                        message: err,
                    }
                })?),
                None => None,
            };
            let entries = crate::memory::query_memory(
                hub,
                &crate::memory::MemoryQuery {
                    text: Some(args.query),
                    workspace_id: parse_optional_workspace_id(args.workspace_id.as_deref())?,
                    project_id: parse_optional_project_id(args.project_id.as_deref())?,
                    scope,
                    kind,
                    limit: args.limit.map(|value| value.clamp(1, 100) as usize),
                },
            )?;
            Ok(json!({
                "entries": entries.iter().map(crate::memory::entry_json).collect::<Vec<_>>(),
            }))
        }
        "post_memory" => {
            let args: PostMemoryArgs = parse_args(args)?;
            let scope = args
                .scope
                .parse::<crate::memory::MemoryScope>()
                .map_err(|err| HubError::InvalidInput {
                    field: Some("scope".into()),
                    message: err,
                })?;
            let kind = args
                .kind
                .parse::<crate::memory::MemoryKind>()
                .map_err(|err| HubError::InvalidInput {
                    field: Some("kind".into()),
                    message: err,
                })?;
            let entry = crate::memory::create_memory(
                hub,
                crate::memory::NewMemory {
                    workspace_id: parse_optional_workspace_id(args.workspace_id.as_deref())?,
                    project_id: parse_optional_project_id(args.project_id.as_deref())?,
                    task_id: parse_optional_task_id(args.task_id.as_deref())?,
                    scope,
                    kind,
                    title: args.title,
                    body: args.body,
                    tags: args.tags.unwrap_or_default(),
                    created_by: actor.id_str().map(str::to_string),
                },
                actor,
            )?;
            Ok(json!({ "entry": crate::memory::entry_json(&entry) }))
        }
        "upvote_memory" => {
            let args: UpvoteMemoryArgs = parse_args(args)?;
            let memory_id = parse_memory_id(&args.memory_id)?;
            let entry = crate::memory::upvote_memory(hub, memory_id, actor)?;
            Ok(json!({ "entry": crate::memory::entry_json(&entry) }))
        }
        "canvas_get_graph" => {
            let args: CanvasGetGraphArgs = parse_args(args)?;
            let project_id = parse_project_id(&args.project_id)?;
            let kind: crate::graph::GraphKind = args
                .graph_kind
                .parse()
                .map_err(|err: String| HubError::invalid_input(err))?;
            let scene = crate::graph::service::load_scene(hub, project_id, kind)?;
            let zoom = args.zoom_level;
            let parent = args.parent_id.as_deref();
            let only_unmapped = args.only_unmapped.unwrap_or(false);
            let filter_node = |node: &Value| -> bool {
                if let Some(z) = zoom
                    && node.get("zoom_level").and_then(Value::as_i64) != Some(z)
                {
                    return false;
                }
                if let Some(parent) = parent
                    && node.get("parent_id").and_then(Value::as_str) != Some(parent)
                {
                    return false;
                }
                !(only_unmapped
                    && node.get("mapped_state").and_then(Value::as_str) != Some("unmapped"))
            };
            let nodes: Vec<Value> = scene.nodes.into_iter().filter(|n| filter_node(n)).collect();
            let node_ids: std::collections::HashSet<&str> = nodes
                .iter()
                .filter_map(|n| n.get("id").and_then(Value::as_str))
                .collect();
            let edges: Vec<Value> = if zoom.is_some() || parent.is_some() || only_unmapped {
                scene
                    .edges
                    .into_iter()
                    .filter(|e| {
                        let s = e.get("source_id").and_then(Value::as_str).unwrap_or("");
                        let t = e.get("target_id").and_then(Value::as_str).unwrap_or("");
                        node_ids.contains(s) && node_ids.contains(t)
                    })
                    .collect()
            } else {
                scene.edges
            };
            Ok(json!({
                "project_id": scene.project_id,
                "graph_kind": scene.graph_kind,
                "nodes": nodes,
                "edges": edges,
                "violations": scene.violations,
                "unmapped_count": scene.unmapped_count,
                "plan_locked": scene.plan_locked,
                "plan_version_id": scene.plan_version_id,
            }))
        }
        "canvas_get_unmapped" => {
            let args: CanvasGetUnmappedArgs = parse_args(args)?;
            let project_id = parse_project_id(&args.project_id)?;
            let nodes =
                crate::graph::service::get_unmapped(hub, project_id, args.phase_id.as_deref())?;
            Ok(json!({ "files": nodes, "count": nodes.len() }))
        }
        "canvas_search_icons" => {
            let args: CanvasSearchIconsArgs = parse_args(args)?;
            let icons = crate::graph::service::search_icons_json(
                hub,
                &args.query,
                args.category.as_deref(),
                args.limit,
            )?;
            Ok(json!({ "icons": icons }))
        }
        "canvas_upsert_nodes" => {
            let args: CanvasUpsertNodesArgs = parse_args(args)?;
            let project_id = parse_project_id(&args.project_id)?;
            let kind: crate::graph::GraphKind = args
                .graph_kind
                .parse()
                .map_err(|err: String| HubError::invalid_input(err))?;
            let mut results = Vec::new();
            for node in &args.nodes {
                results.push(crate::graph::service::upsert_node_json(
                    hub, project_id, kind, node, actor,
                )?);
            }
            Ok(json!({ "nodes": results }))
        }
        "canvas_upsert_edges" => {
            let args: CanvasUpsertEdgesArgs = parse_args(args)?;
            let project_id = parse_project_id(&args.project_id)?;
            let kind: crate::graph::GraphKind = args
                .graph_kind
                .parse()
                .map_err(|err: String| HubError::invalid_input(err))?;
            let mut results = Vec::new();
            for edge in &args.edges {
                results.push(crate::graph::service::upsert_edge_json(
                    hub, project_id, kind, edge, actor,
                )?);
            }
            Ok(json!({ "edges": results }))
        }
        "canvas_sync_live_map" => {
            let args: CanvasSyncLiveMapArgs = parse_args(args)?;
            let project_id = parse_project_id(&args.project_id)?;
            crate::graph::service::sync_live_map(hub, project_id, &args.batch, actor)
        }
        "canvas_trace_path" => {
            let args: CanvasTracePathArgs = parse_args(args)?;
            let project_id = parse_project_id(&args.project_id)?;
            let kind: crate::graph::GraphKind = args
                .graph_kind
                .parse()
                .map_err(|err: String| HubError::invalid_input(err))?;
            let start: crate::ids::GraphNodeId = args
                .start_node_id
                .parse()
                .map_err(|_| HubError::invalid_input("bad start_node_id"))?;
            crate::graph::service::trace_path_json(
                hub,
                project_id,
                kind,
                start,
                args.direction.as_deref().unwrap_or("downstream"),
                args.max_depth,
            )
        }
        "canvas_check_drift" => {
            let args: CanvasCheckDriftArgs = parse_args(args)?;
            let project_id = parse_project_id(&args.project_id)?;
            crate::graph::service::check_graph_drift(hub, project_id)
        }
        "canvas_propose_change_order" => {
            let args: CanvasProposeChangeOrderArgs = parse_args(args)?;
            let project_id = parse_project_id(&args.project_id)?;
            crate::graph::drift::propose_change_order(
                hub,
                project_id,
                &args.rationale,
                args.proposal,
                actor,
            )
        }
        other => Err(HubError::InvalidInput {
            field: Some("name".into()),
            message: format!("unknown tool '{other}'"),
        }),
    }
}

fn kind_name(actor: &Actor) -> String {
    actor.kind.as_str().to_string()
}

impl ServerHandler for HierarchyMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "hierarchy-hub",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(
                "Hierarchy Hub MCP server. Send Authorization: Bearer <agent token> issued in the Hierarchy desktop app. Tools wrap the same governed services as the app: every mutation is audited with actor_type='agent'. Leaders own the Live Codebase Map via the canvas_* tools; Workers are read-only. Unmapped merged files and architecture drift hard-block phase advancement. Locked blueprints change only through human-approved Change Orders.",
            )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, rmcp::ErrorData> {
        Ok(ListToolsResult::with_all_items(tool_definitions()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, rmcp::ErrorData> {
        let authed = context
            .extensions
            .get::<http::request::Parts>()
            .and_then(|parts| parts.extensions.get::<AuthedAgent>())
            .cloned();
        let Some(authed) = authed else {
            let err = HubError::InvalidToken;
            return Ok(CallToolResult::error(vec![ContentBlock::text(error_payload(&err))]).into());
        };
        let tool = request.name.to_string();
        let args = request.arguments.map(Value::Object).unwrap_or(Value::Null);
        let outcome = if tool.starts_with("browser_") {
            let result =
                super::browser_tools::dispatch_async(&self.hub, &authed, &tool, args).await;
            let ok = result.is_ok();
            let hub_for_audit = self.hub.clone();
            let authed_for_audit = authed.clone();
            let tool_for_audit = tool.clone();
            let _ = crate::blocking(hub_for_audit, move |hub| {
                record_call(hub, &authed_for_audit, &tool_for_audit, ok);
                Ok(())
            })
            .await;
            result
        } else {
            let hub = self.hub.clone();
            let authed = authed.clone();
            let tool = tool.clone();
            crate::blocking(hub, move |hub| {
                let outcome = dispatch(hub, &authed, &tool, args);
                record_call(hub, &authed, &tool, outcome.is_ok());
                outcome
            })
            .await
        };
        match outcome {
            Ok(value) => {
                let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into());
                Ok(CallToolResult::success(vec![ContentBlock::text(text)]).into())
            }
            Err(err) => {
                Ok(CallToolResult::error(vec![ContentBlock::text(error_payload(&err))]).into())
            }
        }
    }
}
