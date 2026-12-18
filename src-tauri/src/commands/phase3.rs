//! Phase 3 commands: validation runs, hooks, review policy/leases, vault
//! artifacts, artifacts export and project pause.

use hierarchy_hub::Hub;
use hierarchy_hub::actor::Actor;
use hierarchy_hub::error::HubError;
use hierarchy_hub::escalation;
use hierarchy_hub::evidence::validate::{self, ValidationRun};
use hierarchy_hub::evidence::vault::{self, Artifact, VaultVerifyReport};
use hierarchy_hub::hooks::{
    self, Hook, HookAction, HookBoundary, HookInput, HookRun, HookScope, HookSeverity,
    PolicyException, RuleType,
};
use hierarchy_hub::ids::{AgentId, ArtifactId, EvidenceId, HookId, TaskId};
use hierarchy_hub::review::policy::{
    self as review_policy, ReviewPolicy, ReviewRequest, ReviewScope,
};
use hierarchy_hub::tier::Tier;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use tauri::State;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct HookDto {
    pub id: String,
    pub scope: String,
    pub scope_ref: Option<String>,
    pub boundary: String,
    pub rule_type: String,
    pub params_json: String,
    pub action: String,
    pub severity: String,
    pub source: String,
    pub enabled: bool,
    pub version: i64,
    pub created_by: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<Hook> for HookDto {
    fn from(hook: Hook) -> Self {
        Self {
            id: hook.id.to_string(),
            scope: hook.scope.as_str().to_string(),
            scope_ref: hook.scope_ref,
            boundary: hook.boundary.as_str().to_string(),
            rule_type: hook.rule_type.as_str().to_string(),
            params_json: hook.params_json,
            action: hook.action.as_str().to_string(),
            severity: hook.severity.as_str().to_string(),
            source: hook.source,
            enabled: hook.enabled,
            version: hook.version,
            created_by: hook.created_by,
            created_at: hook.created_at,
            updated_at: hook.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct HookInputDto {
    pub scope: String,
    pub scope_ref: Option<String>,
    pub boundary: String,
    pub rule_type: String,
    pub params: Value,
    pub action: String,
    pub severity: Option<String>,
}

impl TryFrom<HookInputDto> for HookInput {
    type Error = HubError;

    fn try_from(input: HookInputDto) -> Result<Self, Self::Error> {
        let scope: HookScope =
            input
                .scope
                .parse()
                .map_err(|err: String| HubError::InvalidInput {
                    field: Some("scope".into()),
                    message: err,
                })?;
        let boundary: HookBoundary =
            input
                .boundary
                .parse()
                .map_err(|err: String| HubError::InvalidInput {
                    field: Some("boundary".into()),
                    message: err,
                })?;
        let rule_type: RuleType =
            input
                .rule_type
                .parse()
                .map_err(|err: String| HubError::InvalidInput {
                    field: Some("rule_type".into()),
                    message: err,
                })?;
        let action: HookAction =
            input
                .action
                .parse()
                .map_err(|err: String| HubError::InvalidInput {
                    field: Some("action".into()),
                    message: err,
                })?;
        let severity: HookSeverity = match input.severity.as_deref() {
            Some(raw) => raw.parse().map_err(|err: String| HubError::InvalidInput {
                field: Some("severity".into()),
                message: err,
            })?,
            None => HookSeverity::Warning,
        };
        Ok(HookInput {
            scope,
            scope_ref: input.scope_ref,
            boundary,
            rule_type,
            params: input.params,
            action,
            severity,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct HookRunDto {
    pub id: String,
    pub hook_id: String,
    pub hook_version: i64,
    pub task_id: String,
    pub attempt_id: Option<String>,
    pub boundary: String,
    pub outcome: String,
    pub findings: Value,
    pub created_at: i64,
}

impl From<HookRun> for HookRunDto {
    fn from(run: HookRun) -> Self {
        Self {
            id: run.id.to_string(),
            hook_id: run.hook_id,
            hook_version: run.hook_version,
            task_id: run.task_id.to_string(),
            attempt_id: run.attempt_id,
            boundary: run.boundary.as_str().to_string(),
            outcome: run.outcome,
            findings: serde_json::from_str(&run.findings_json).unwrap_or_else(|_| json!([])),
            created_at: run.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct PolicyExceptionDto {
    pub id: String,
    pub hook_id: String,
    pub task_id: Option<String>,
    pub scope: Option<String>,
    pub scope_ref: Option<String>,
    pub reason: String,
    pub created_by: String,
    pub created_at: i64,
}

impl From<PolicyException> for PolicyExceptionDto {
    fn from(exception: PolicyException) -> Self {
        Self {
            id: exception.id.to_string(),
            hook_id: exception.hook_id,
            task_id: exception.task_id,
            scope: exception.scope,
            scope_ref: exception.scope_ref,
            reason: exception.reason,
            created_by: exception.created_by,
            created_at: exception.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ValidationRunDto {
    pub id: String,
    pub task_id: String,
    pub attempt_id: Option<String>,
    pub findings: Value,
    pub outcome: String,
    pub created_at: i64,
}

impl From<ValidationRun> for ValidationRunDto {
    fn from(run: ValidationRun) -> Self {
        Self {
            id: run.id.to_string(),
            task_id: run.task_id.to_string(),
            attempt_id: run.attempt_id,
            findings: serde_json::from_str(&run.findings_json).unwrap_or_else(|_| json!([])),
            outcome: run.outcome,
            created_at: run.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ArtifactDto {
    pub id: String,
    pub evidence_id: Option<String>,
    pub task_id: String,
    pub kind: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub mime: String,
    pub filename: Option<String>,
    pub created_at: i64,
}

impl From<Artifact> for ArtifactDto {
    fn from(artifact: Artifact) -> Self {
        Self {
            id: artifact.id.to_string(),
            evidence_id: artifact.evidence_id,
            task_id: artifact.task_id.to_string(),
            kind: artifact.kind,
            sha256: artifact.sha256,
            size_bytes: artifact.size_bytes,
            mime: artifact.mime,
            filename: artifact.filename,
            created_at: artifact.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ArtifactContentDto {
    pub artifact: ArtifactDto,
    pub data_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct VaultVerifyDto {
    pub ok: bool,
    pub checked: usize,
    pub missing: Vec<String>,
    pub corrupt: Vec<String>,
}

impl From<VaultVerifyReport> for VaultVerifyDto {
    fn from(report: VaultVerifyReport) -> Self {
        Self {
            ok: report.ok,
            checked: report.checked,
            missing: report.missing,
            corrupt: report.corrupt,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ReviewPolicyDto {
    pub min_tier: String,
    pub allowed_agent_ids: Option<Vec<String>>,
    pub pinned_agent_id: Option<String>,
    pub required_capabilities: Vec<String>,
    pub require_human_approval: bool,
    pub approvals_required: u32,
}

impl From<ReviewPolicy> for ReviewPolicyDto {
    fn from(policy: ReviewPolicy) -> Self {
        Self {
            min_tier: policy.min_tier.as_str().to_string(),
            allowed_agent_ids: policy
                .allowed_agent_ids
                .map(|ids| ids.into_iter().map(|id| id.to_string()).collect()),
            pinned_agent_id: policy.pinned_agent_id.map(|id| id.to_string()),
            required_capabilities: policy.required_capabilities,
            require_human_approval: policy.require_human_approval,
            approvals_required: policy.approvals_required,
        }
    }
}

impl TryFrom<ReviewPolicyDto> for ReviewPolicy {
    type Error = HubError;

    fn try_from(dto: ReviewPolicyDto) -> Result<Self, Self::Error> {
        let min_tier: Tier =
            dto.min_tier
                .parse()
                .map_err(|err: String| HubError::InvalidInput {
                    field: Some("min_tier".into()),
                    message: err,
                })?;
        let parse_agent = |raw: &str| -> Result<AgentId, HubError> {
            raw.parse().map_err(|_| HubError::InvalidInput {
                field: Some("agent_id".into()),
                message: format!("not a valid agent id: {raw}"),
            })
        };
        let allowed_agent_ids = match dto.allowed_agent_ids {
            Some(ids) => {
                let mut parsed = Vec::new();
                for raw in ids {
                    parsed.push(parse_agent(&raw)?);
                }
                Some(parsed)
            }
            None => None,
        };
        let pinned_agent_id = match dto.pinned_agent_id {
            Some(raw) => Some(parse_agent(&raw)?),
            None => None,
        };
        Ok(ReviewPolicy {
            min_tier,
            allowed_agent_ids,
            pinned_agent_id,
            required_capabilities: dto.required_capabilities,
            require_human_approval: dto.require_human_approval,
            approvals_required: dto.approvals_required,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ReviewRequestDto {
    pub id: String,
    pub task_id: String,
    pub attempt_id: Option<String>,
    pub policy_snapshot: Value,
    pub status: String,
    pub claimed_by: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<ReviewRequest> for ReviewRequestDto {
    fn from(request: ReviewRequest) -> Self {
        Self {
            id: request.id.to_string(),
            task_id: request.task_id.to_string(),
            attempt_id: request.attempt_id,
            policy_snapshot: serde_json::from_str(&request.policy_snapshot_json)
                .unwrap_or_else(|_| json!({})),
            status: request.status,
            claimed_by: request.claimed_by,
            created_at: request.created_at,
            updated_at: request.updated_at,
        }
    }
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct InspectedEvidenceDto {
    pub id: String,
    pub checksum_sha256: String,
}

fn parse_hook_id(raw: &str) -> Result<HookId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("hookId".into()),
        message: "not a valid hook id".into(),
    })
}

#[tauri::command]
pub async fn hooks_list(state: State<'_, Arc<Hub>>) -> Result<Vec<HookDto>, HubError> {
    super::hub_blocking(&state, |hub| {
        Ok(hooks::list_hooks(hub)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn hook_create(
    state: State<'_, Arc<Hub>>,
    input: HookInputDto,
) -> Result<HookDto, HubError> {
    let input = HookInput::try_from(input)?;
    super::hub_blocking(&state, move |hub| {
        Ok(hooks::create_hook(hub, input, &Actor::human())?.into())
    })
    .await
}

#[tauri::command]
pub async fn hook_update(
    state: State<'_, Arc<Hub>>,
    id: String,
    input: HookInputDto,
) -> Result<HookDto, HubError> {
    let id = parse_hook_id(&id)?;
    let input = HookInput::try_from(input)?;
    super::hub_blocking(&state, move |hub| {
        Ok(hooks::update_hook(hub, id, input, &Actor::human())?.into())
    })
    .await
}

#[tauri::command]
pub async fn hook_toggle(
    state: State<'_, Arc<Hub>>,
    id: String,
    enabled: bool,
) -> Result<HookDto, HubError> {
    let id = parse_hook_id(&id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(hooks::set_hook_enabled(hub, id, enabled, &Actor::human())?.into())
    })
    .await
}

#[tauri::command]
pub async fn hook_rule_schema(rule_type: String) -> Result<Value, HubError> {
    let rule: RuleType = rule_type
        .parse()
        .map_err(|err: String| HubError::InvalidInput {
            field: Some("ruleType".into()),
            message: err,
        })?;
    Ok(hierarchy_hub::hooks::rules::param_schema(rule))
}

#[tauri::command]
pub async fn hook_waive(
    state: State<'_, Arc<Hub>>,
    hook_id: String,
    task_id: Option<String>,
    scope: Option<String>,
    scope_ref: Option<String>,
    reason: String,
) -> Result<PolicyExceptionDto, HubError> {
    let hook_id = parse_hook_id(&hook_id)?;
    let task_id: Option<TaskId> = match task_id {
        Some(raw) => Some(raw.parse().map_err(|_| HubError::InvalidInput {
            field: Some("taskId".into()),
            message: "not a valid task id".into(),
        })?),
        None => None,
    };
    super::hub_blocking(&state, move |hub| {
        Ok(hooks::waive_hook(
            hub,
            hook_id,
            task_id,
            scope.as_deref(),
            scope_ref.as_deref(),
            &reason,
            &Actor::human(),
        )?
        .into())
    })
    .await
}

#[tauri::command]
pub async fn hook_runs(
    state: State<'_, Arc<Hub>>,
    task_id: String,
) -> Result<Vec<HookRunDto>, HubError> {
    let task_id = super::task::parse_task_id(&task_id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(hooks::hook_runs(hub, task_id)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn validation_runs(
    state: State<'_, Arc<Hub>>,
    task_id: String,
) -> Result<Vec<ValidationRunDto>, HubError> {
    let task_id = super::task::parse_task_id(&task_id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(validate::list_validation_runs(hub, task_id)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn review_policy_get(
    state: State<'_, Arc<Hub>>,
    scope: String,
    scope_ref: String,
) -> Result<ReviewPolicyDto, HubError> {
    let scope: ReviewScope = scope
        .parse()
        .map_err(|err: String| HubError::InvalidInput {
            field: Some("scope".into()),
            message: err,
        })?;
    super::hub_blocking(&state, move |hub| {
        Ok(review_policy::get_policy(hub, scope, &scope_ref)?.into())
    })
    .await
}

#[tauri::command]
pub async fn review_policy_set(
    state: State<'_, Arc<Hub>>,
    scope: String,
    scope_ref: String,
    policy: ReviewPolicyDto,
) -> Result<ReviewPolicyDto, HubError> {
    let scope: ReviewScope = scope
        .parse()
        .map_err(|err: String| HubError::InvalidInput {
            field: Some("scope".into()),
            message: err,
        })?;
    let policy = ReviewPolicy::try_from(policy)?;
    super::hub_blocking(&state, move |hub| {
        Ok(review_policy::set_policy(hub, scope, &scope_ref, policy, &Actor::human())?.into())
    })
    .await
}

#[tauri::command]
pub async fn review_policy_effective(
    state: State<'_, Arc<Hub>>,
    task_id: String,
) -> Result<ReviewPolicyDto, HubError> {
    let task_id = super::task::parse_task_id(&task_id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(review_policy::effective_for_task(hub, task_id)?.into())
    })
    .await
}

#[tauri::command]
pub async fn review_reassign(
    state: State<'_, Arc<Hub>>,
    task_id: String,
    to_agent_id: Option<String>,
) -> Result<ReviewPolicyDto, HubError> {
    let task_id = super::task::parse_task_id(&task_id)?;
    let to_agent_id: Option<AgentId> = match to_agent_id {
        Some(raw) => Some(raw.parse().map_err(|_| HubError::InvalidInput {
            field: Some("toAgentId".into()),
            message: "not a valid agent id".into(),
        })?),
        None => None,
    };
    super::hub_blocking(&state, move |hub| {
        Ok(review_policy::reassign_review(hub, task_id, to_agent_id, &Actor::human())?.into())
    })
    .await
}

#[tauri::command]
pub async fn review_pin(
    state: State<'_, Arc<Hub>>,
    task_id: String,
    agent_id: Option<String>,
) -> Result<ReviewPolicyDto, HubError> {
    let task_id = super::task::parse_task_id(&task_id)?;
    let agent_id: Option<AgentId> = match agent_id {
        Some(raw) => Some(raw.parse().map_err(|_| HubError::InvalidInput {
            field: Some("agentId".into()),
            message: "not a valid agent id".into(),
        })?),
        None => None,
    };
    super::hub_blocking(&state, move |hub| {
        Ok(review_policy::pin_reviewer(hub, task_id, agent_id, &Actor::human())?.into())
    })
    .await
}

#[tauri::command]
pub async fn review_human_decide(
    state: State<'_, Arc<Hub>>,
    task_id: String,
    approved: bool,
    feedback: Option<String>,
    inspected: Vec<InspectedEvidenceDto>,
) -> Result<super::task::TaskDto, HubError> {
    let task_id = super::task::parse_task_id(&task_id)?;
    let mut parsed = Vec::with_capacity(inspected.len());
    for item in inspected {
        let id: EvidenceId = item.id.parse().map_err(|_| HubError::InvalidInput {
            field: Some("inspected".into()),
            message: format!("'{}' is not a valid evidence id", item.id),
        })?;
        parsed.push((id, item.checksum_sha256));
    }
    super::hub_blocking(&state, move |hub| {
        let outcome = review_policy::human_decide(
            hub,
            task_id,
            approved,
            feedback.as_deref(),
            parsed,
            &Actor::human(),
        )?;
        Ok(outcome.task.into())
    })
    .await
}

#[tauri::command]
pub async fn review_requests_list(
    state: State<'_, Arc<Hub>>,
) -> Result<Vec<ReviewRequestDto>, HubError> {
    super::hub_blocking(&state, |hub| {
        let ids: Vec<String> = hub.db().read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT task_id FROM review_requests WHERE status IN ('open', 'claimed')
                 ORDER BY created_at, id",
            )?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })?;
        let mut requests = Vec::new();
        for raw in ids {
            if let Ok(task_id) = raw.parse::<TaskId>()
                && let Some(request) = hub
                    .db()
                    .read(|conn| review_policy::active_request_for_task(conn, task_id))?
            {
                requests.push(request.into());
            }
        }
        Ok(requests)
    })
    .await
}

#[tauri::command]
pub async fn artifacts_list(
    state: State<'_, Arc<Hub>>,
    task_id: String,
) -> Result<Vec<ArtifactDto>, HubError> {
    let task_id = super::task::parse_task_id(&task_id)?;
    super::hub_blocking(&state, move |hub| {
        let artifacts = hub
            .db()
            .read(|conn| vault::artifacts_for_task(conn, task_id))?;
        Ok(artifacts.into_iter().map(Into::into).collect())
    })
    .await
}

#[tauri::command]
pub async fn evidence_artifact_read(
    state: State<'_, Arc<Hub>>,
    artifact_id: String,
) -> Result<ArtifactContentDto, HubError> {
    let id: ArtifactId = artifact_id.parse().map_err(|_| HubError::InvalidInput {
        field: Some("artifactId".into()),
        message: "not a valid artifact id".into(),
    })?;
    super::hub_blocking(&state, move |hub| {
        let (artifact, data_base64) = vault::get_artifact_base64(hub, id)?;
        Ok(ArtifactContentDto {
            artifact: artifact.into(),
            data_base64,
        })
    })
    .await
}

#[tauri::command]
pub async fn vault_verify(state: State<'_, Arc<Hub>>) -> Result<VaultVerifyDto, HubError> {
    super::hub_blocking(&state, |hub| Ok(vault::verify(hub)?.into())).await
}

#[tauri::command]
pub async fn evidence_export(
    state: State<'_, Arc<Hub>>,
    artifact_id: String,
    path: String,
) -> Result<String, HubError> {
    let id: ArtifactId = artifact_id.parse().map_err(|_| HubError::InvalidInput {
        field: Some("artifactId".into()),
        message: "not a valid artifact id".into(),
    })?;
    super::hub_blocking(&state, move |hub| {
        let exported = vault::export(hub, id, &path, &Actor::human())?;
        Ok(exported.to_string_lossy().into_owned())
    })
    .await
}

#[tauri::command]
pub async fn project_pause(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    reason: Option<String>,
) -> Result<super::project::ProjectDto, HubError> {
    let project_id = super::project::parse_project_id(&project_id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(
            hierarchy_hub::project::pause(hub, project_id, reason.as_deref(), &Actor::human())?
                .into(),
        )
    })
    .await
}

#[tauri::command]
pub async fn task_guidance(
    state: State<'_, Arc<Hub>>,
    task_id: String,
) -> Result<Vec<Value>, HubError> {
    let task_id = super::task::parse_task_id(&task_id)?;
    super::hub_blocking(&state, move |hub| {
        hub.db()
            .read(|conn| escalation::guidance_for_task(conn, task_id))
    })
    .await
}

#[tauri::command]
pub async fn project_reveal(
    state: State<'_, Arc<Hub>>,
    app: tauri::AppHandle,
    project_id: String,
) -> Result<(), HubError> {
    let project_id = super::project::parse_project_id(&project_id)?;
    let project = super::hub_blocking(&state, move |hub| {
        hierarchy_hub::project::get(hub, project_id)
    })
    .await?;
    let repo = project.repo_path.ok_or_else(|| HubError::InvalidInput {
        field: Some("project_id".into()),
        message: "project has no repository path".into(),
    })?;
    let root = std::fs::canonicalize(&repo).map_err(|err| HubError::InvalidInput {
        field: Some("project_id".into()),
        message: format!("project root is not accessible: {err}"),
    })?;
    // Capability is limited to the project root: this command takes no path
    // argument, so the UI can only reveal the registered project folder.
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(root.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|err| HubError::internal(format!("could not open project folder: {err}")))?;
    Ok(())
}
