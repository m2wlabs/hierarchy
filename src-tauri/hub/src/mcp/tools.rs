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
use crate::ids::{EvidenceId, PlanVersionId, ProjectId, StageId, TaskId};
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
    vec![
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
            "Post one evidence record for a task the calling agent holds and run structural validation. Requires the current fencing token.",
            schema_of::<PostEvidenceArgs>(),
        ),
        Tool::new(
            "request_review",
            "Confirm that a task's posted evidence is complete and move it to the review queue (idempotent when already in review).",
            schema_of::<RequestReviewArgs>(),
        ),
        Tool::new(
            "get_review_queue",
            "List tasks waiting for review with their latest evidence ids and checksums.",
            schema_of::<GetReviewQueueArgs>(),
        ),
        Tool::new(
            "post_review",
            "Approve or reject a task in review. The reviewer must not be an author of any attempt and must inspect the exact latest evidence set.",
            schema_of::<PostReviewArgs>(),
        ),
        Tool::new(
            "report_usage",
            "Phase 2 addition: report token usage for a project/task/stage so the cost guard evaluates budgets.",
            schema_of::<ReportUsageArgs>(),
        ),
    ]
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
    json!({
        "id": evidence.id.to_string(),
        "task_id": evidence.task_id.to_string(),
        "attempt_id": evidence.attempt_id.map(|id| id.to_string()),
        "agent_id": evidence.agent_id,
        "kind": evidence.kind.as_str(),
        "checksum_sha256": evidence.checksum_sha256,
        "payload": serde_json::from_str::<Value>(&evidence.payload_json)
            .unwrap_or_else(|_| Value::String(evidence.payload_json.clone())),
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
    json!({
        "error": {
            "code": err.code(),
            "message": err.to_string(),
            "retryable": err.retryable(),
        }
    })
    .to_string()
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
            let (dependencies, latest_diagnostics, evidence, rejection_feedback) =
                hub.db().read(|conn| {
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

                    Ok((
                        dependencies,
                        latest_diagnostics,
                        evidence,
                        rejection_feedback,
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
            let evidence = evidence_store::post_evidence(
                hub,
                task_id,
                actor,
                args.fencing_token,
                kind,
                args.payload,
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
            if let Some(error) = evidence_store::validate_and_apply(hub, task_id)? {
                return Err(HubError::EvidenceInvalid {
                    task_id: task_id.to_string(),
                    missing: error
                        .missing
                        .iter()
                        .map(|kind| kind.as_str().to_string())
                        .collect(),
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
            let tasks = crate::review::review_queue(hub, plan)?;
            let mut queue = Vec::with_capacity(tasks.len());
            for task in tasks {
                let evidence = hub
                    .db()
                    .read(|conn| evidence_store::latest_for_task(conn, task.id))?;
                queue.push(json!({
                    "task": task_summary(&task),
                    "latest_evidence": evidence.iter().map(evidence_json).collect::<Vec<_>>(),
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
                "Hierarchy Hub MCP server. Send Authorization: Bearer <agent token> issued in the Hierarchy desktop app. Tools wrap the same governed services as the app: every mutation is audited with actor_type='agent'.",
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
        let outcome = {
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
