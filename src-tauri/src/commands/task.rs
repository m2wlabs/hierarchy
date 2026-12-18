//! Task, lease, evidence, review, escalation and git read commands.

use hierarchy_hub::Hub;
use hierarchy_hub::actor::Actor;
use hierarchy_hub::error::HubError;
use hierarchy_hub::escalation::{self, Escalation, EscalationAction};
use hierarchy_hub::evidence::store as evidence_store;
use hierarchy_hub::git::merge::{self, MergeOutcome, TaskDiff, WorktreeStatus};
use hierarchy_hub::git::repo_status::{
    self, RepoBranches, RepoCommitOutcome, RepoFileDiff, RepoFileStatus, RepoStatus,
};
use hierarchy_hub::ids::{EscalationId, PlanVersionId, ProjectId, TaskId};
use hierarchy_hub::lease::{self, Lease};
use hierarchy_hub::review;
use hierarchy_hub::state::{EventInput, TaskEvent};
use hierarchy_hub::task::{Task, repo};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use tauri::State;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct TaskDto {
    pub id: String,
    pub phase_id: String,
    pub ordinal: i64,
    pub title: String,
    pub description: Option<String>,
    pub state: String,
    pub version: i64,
    pub assigned_agent_id: Option<String>,
    pub rejection_count: i64,
    pub block_reason: Option<String>,
    pub resume_to: Option<String>,
    pub merge_status: String,
    pub merge_error: Option<String>,
    pub branch_name: Option<String>,
    pub worktree_path: Option<String>,
    pub base_commit: Option<String>,
    pub head_commit: Option<String>,
    pub merge_commit: Option<String>,
    pub min_tier: String,
    pub required_capabilities: Vec<String>,
    pub required_evidence: Value,
    pub lock_keys: Vec<String>,
    pub touches_paths: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<Task> for TaskDto {
    fn from(task: Task) -> Self {
        let required_capabilities = task.required_capabilities();
        let required_evidence: Value =
            serde_json::from_str(&task.required_evidence_json).unwrap_or_else(|_| json!([]));
        let lock_keys = task.lock_keys();
        let touches_paths = task.touches_paths();
        let resume_to = task.resume_to.map(|s| s.as_str().to_string());
        let state = task.state.as_str().to_string();
        let merge_status = task.merge_status.as_str().to_string();
        let min_tier = task.min_tier.as_str().to_string();
        Self {
            id: task.id.to_string(),
            phase_id: task.phase_id.to_string(),
            ordinal: task.ordinal,
            title: task.title,
            description: task.description,
            state,
            version: task.version,
            assigned_agent_id: task.assigned_agent_id.map(|id| id.to_string()),
            rejection_count: task.rejection_count,
            block_reason: task.block_reason,
            resume_to,
            merge_status,
            merge_error: task.merge_error,
            branch_name: task.branch_name,
            worktree_path: task.worktree_path,
            base_commit: task.base_commit,
            head_commit: task.head_commit,
            merge_commit: task.merge_commit,
            min_tier,
            required_capabilities,
            required_evidence,
            lock_keys,
            touches_paths,
            created_at: task.created_at,
            updated_at: task.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct TransitionDto {
    pub id: i64,
    pub from_state: String,
    pub to_state: String,
    pub event: String,
    pub actor_type: String,
    pub actor_id: Option<String>,
    pub reason: Option<String>,
    pub ts: i64,
}

impl From<repo::TransitionRow> for TransitionDto {
    fn from(row: repo::TransitionRow) -> Self {
        Self {
            id: row.id,
            from_state: row.from_state,
            to_state: row.to_state,
            event: row.event,
            actor_type: row.actor_type,
            actor_id: row.actor_id,
            reason: row.reason,
            ts: row.ts,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct LeaseDto {
    pub id: String,
    pub task_id: String,
    pub agent_id: String,
    pub fencing_token: i64,
    pub acquired_at: i64,
    pub expires_at: i64,
    pub renewals: i64,
    pub released_at: Option<i64>,
    pub release_reason: Option<String>,
}

impl From<Lease> for LeaseDto {
    fn from(lease: Lease) -> Self {
        Self {
            id: lease.id.to_string(),
            task_id: lease.task_id.to_string(),
            agent_id: lease.agent_id.to_string(),
            fencing_token: lease.fencing_token,
            acquired_at: lease.acquired_at,
            expires_at: lease.expires_at,
            renewals: lease.renewals,
            released_at: lease.released_at,
            release_reason: lease.release_reason,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct EvidenceDto {
    pub id: String,
    pub task_id: String,
    pub attempt_id: Option<String>,
    pub agent_id: Option<String>,
    pub kind: String,
    pub payload_json: String,
    pub checksum_sha256: String,
    pub created_at: i64,
}

impl From<evidence_store::Evidence> for EvidenceDto {
    fn from(evidence: evidence_store::Evidence) -> Self {
        let payload_json = evidence_store::redacted_payload_json(&evidence);
        Self {
            id: evidence.id.to_string(),
            task_id: evidence.task_id.to_string(),
            attempt_id: evidence.attempt_id.map(|id| id.to_string()),
            agent_id: evidence.agent_id,
            kind: evidence.kind.as_str().to_string(),
            payload_json,
            checksum_sha256: evidence.checksum_sha256,
            created_at: evidence.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct EscalationDto {
    pub id: String,
    pub task_id: String,
    pub level: String,
    pub status: String,
    pub created_at: i64,
    pub resolved_at: Option<i64>,
    pub resolution: Option<String>,
    pub reason: Option<String>,
    pub leader_agent_id: Option<String>,
    pub deadline_at: Option<i64>,
}

impl From<Escalation> for EscalationDto {
    fn from(escalation: Escalation) -> Self {
        Self {
            id: escalation.id.to_string(),
            task_id: escalation.task_id.to_string(),
            level: escalation.level,
            status: escalation.status,
            created_at: escalation.created_at,
            resolved_at: escalation.resolved_at,
            resolution: escalation.resolution,
            reason: escalation.reason,
            leader_agent_id: escalation.leader_agent_id,
            deadline_at: escalation.deadline_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct TaskDiffDto {
    pub stat: String,
    pub diff: String,
    pub truncated: bool,
}

impl From<TaskDiff> for TaskDiffDto {
    fn from(diff: TaskDiff) -> Self {
        Self {
            stat: diff.stat,
            diff: diff.diff,
            truncated: diff.truncated,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct WorktreeStatusDto {
    pub clean: bool,
    pub entries: Vec<String>,
    pub head: Option<String>,
}

impl From<WorktreeStatus> for WorktreeStatusDto {
    fn from(status: WorktreeStatus) -> Self {
        Self {
            clean: status.clean,
            entries: status.entries,
            head: status.head,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct MergeOutcomeDto {
    pub merged: bool,
    pub merge_commit: Option<String>,
    pub changed_files: Vec<String>,
    pub conflict_files: Vec<String>,
    pub message: String,
}

impl From<MergeOutcome> for MergeOutcomeDto {
    fn from(outcome: MergeOutcome) -> Self {
        Self {
            merged: outcome.merged,
            merge_commit: outcome.merge_commit,
            changed_files: outcome.changed_files,
            conflict_files: outcome.conflict_files,
            message: outcome.message,
        }
    }
}

#[tauri::command]
pub async fn task_list(
    state: State<'_, Arc<Hub>>,
    plan_id: Option<String>,
    project_id: Option<String>,
) -> Result<Vec<TaskDto>, HubError> {
    super::hub_blocking(&state, move |hub| {
        let tasks = match (plan_id, project_id) {
            (Some(plan), _) => {
                let plan: PlanVersionId = plan.parse().map_err(|_| HubError::InvalidInput {
                    field: Some("planId".into()),
                    message: "not a valid plan version id".into(),
                })?;
                hub.db().read(|conn| repo::list_by_plan(conn, plan))?
            }
            (None, Some(project)) => {
                let project: hierarchy_hub::ids::ProjectId =
                    project.parse().map_err(|_| HubError::InvalidInput {
                        field: Some("projectId".into()),
                        message: "not a valid project id".into(),
                    })?;
                hub.db().read(|conn| repo::list_by_project(conn, project))?
            }
            (None, None) => {
                return Err(HubError::InvalidInput {
                    field: Some("planId".into()),
                    message: "planId or projectId is required".into(),
                });
            }
        };
        Ok(tasks.into_iter().map(Into::into).collect())
    })
    .await
}

#[tauri::command]
pub async fn task_get(state: State<'_, Arc<Hub>>, id: String) -> Result<TaskDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        let task = hub
            .db()
            .read(|conn| repo::get(conn, parse_task_id(&id)?))?
            .ok_or(HubError::TaskNotFound { id })?;
        Ok(task.into())
    })
    .await
}

#[tauri::command]
pub async fn task_history(
    state: State<'_, Arc<Hub>>,
    task_id: String,
) -> Result<Vec<TransitionDto>, HubError> {
    super::hub_blocking(&state, move |hub| {
        let rows = hub
            .db()
            .read(|conn| repo::transitions(conn, parse_task_id(&task_id)?))?;
        Ok(rows.into_iter().map(Into::into).collect())
    })
    .await
}

/// Human-only: release the lease and locks of a task and return it to pending.
#[tauri::command]
pub async fn task_force_release(
    state: State<'_, Arc<Hub>>,
    task_id: String,
) -> Result<TaskDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        let result = hub.apply_event(
            parse_task_id(&task_id)?,
            TaskEvent::Release,
            &Actor::human(),
            EventInput {
                reason: Some("force_release".into()),
                ..Default::default()
            },
        )?;
        Ok(result.task.into())
    })
    .await
}

/// Human-only: resume a blocked task to its `resume_to` state.
#[tauri::command]
pub async fn task_resume(state: State<'_, Arc<Hub>>, task_id: String) -> Result<TaskDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        let result = hub.apply_event(
            parse_task_id(&task_id)?,
            TaskEvent::Resume,
            &Actor::human(),
            EventInput::default(),
        )?;
        Ok(result.task.into())
    })
    .await
}

#[tauri::command]
pub async fn lease_active(
    state: State<'_, Arc<Hub>>,
    task_id: String,
) -> Result<Option<LeaseDto>, HubError> {
    super::hub_blocking(&state, move |hub| {
        let lease = hub
            .db()
            .read(|conn| lease::active_for_task(conn, parse_task_id(&task_id)?))?;
        Ok(lease.map(Into::into))
    })
    .await
}

#[tauri::command]
pub async fn evidence_list(
    state: State<'_, Arc<Hub>>,
    task_id: String,
) -> Result<Vec<EvidenceDto>, HubError> {
    super::hub_blocking(&state, move |hub| {
        let evidence = hub
            .db()
            .read(|conn| evidence_store::latest_for_task(conn, parse_task_id(&task_id)?))?;
        Ok(evidence.into_iter().map(Into::into).collect())
    })
    .await
}

#[tauri::command]
pub async fn review_queue(
    state: State<'_, Arc<Hub>>,
    plan_id: Option<String>,
) -> Result<Vec<TaskDto>, HubError> {
    let plan = plan_id
        .map(|raw| {
            raw.parse::<PlanVersionId>()
                .map_err(|_| HubError::InvalidInput {
                    field: Some("planId".into()),
                    message: "not a valid plan version id".into(),
                })
        })
        .transpose()?;
    super::hub_blocking(&state, move |hub| {
        Ok(review::review_queue(hub, plan)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn escalation_list(state: State<'_, Arc<Hub>>) -> Result<Vec<EscalationDto>, HubError> {
    super::hub_blocking(&state, |hub| {
        Ok(hub
            .db()
            .read(escalation::list)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

/// Human-only: resolve an escalation (and resume the task unless
/// `amend_feedback`).
#[tauri::command]
pub async fn escalation_resolve(
    state: State<'_, Arc<Hub>>,
    escalation_id: String,
    action: String,
    note: Option<String>,
) -> Result<TaskDto, HubError> {
    let id: EscalationId = escalation_id.parse().map_err(|_| HubError::InvalidInput {
        field: Some("escalationId".into()),
        message: "not a valid escalation id".into(),
    })?;
    let action: EscalationAction = action.parse().map_err(|_| HubError::InvalidInput {
        field: Some("action".into()),
        message: "action must be reset_counter, reassign, amend_feedback or cancel_hold".into(),
    })?;
    super::hub_blocking(&state, move |hub| {
        Ok(escalation::resolve(hub, id, action, note.as_deref(), &Actor::human())?.into())
    })
    .await
}

/// Human-only: retry a failed or pending merge for an approved task.
#[tauri::command]
pub async fn merge_retry(
    state: State<'_, Arc<Hub>>,
    task_id: String,
) -> Result<MergeOutcomeDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        Ok(merge::merge_retry(hub, parse_task_id(&task_id)?, &Actor::human())?.into())
    })
    .await
}

#[tauri::command]
pub async fn git_task_diff(
    state: State<'_, Arc<Hub>>,
    task_id: String,
) -> Result<TaskDiffDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        Ok(merge::task_diff(hub, parse_task_id(&task_id)?)?.into())
    })
    .await
}

#[tauri::command]
pub async fn git_worktree_status(
    state: State<'_, Arc<Hub>>,
    task_id: String,
) -> Result<WorktreeStatusDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        Ok(merge::worktree_status(hub, parse_task_id(&task_id)?)?.into())
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct RepoFileStatusDto {
    pub path: String,
    pub file_name: String,
    pub directory: String,
    pub status: String,
    pub staged: bool,
    pub unstaged: bool,
    pub additions: usize,
    pub deletions: usize,
    pub is_binary: bool,
}

impl From<RepoFileStatus> for RepoFileStatusDto {
    fn from(file: RepoFileStatus) -> Self {
        Self {
            path: file.path,
            file_name: file.file_name,
            directory: file.directory,
            status: file.status,
            staged: file.staged,
            unstaged: file.unstaged,
            additions: file.additions,
            deletions: file.deletions,
            is_binary: file.is_binary,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct RepoStatusDto {
    pub branch: String,
    pub upstream: Option<String>,
    pub repo_path: String,
    pub scope: String,
    pub clean: bool,
    pub total_additions: usize,
    pub total_deletions: usize,
    pub files: Vec<RepoFileStatusDto>,
}

impl From<RepoStatus> for RepoStatusDto {
    fn from(status: RepoStatus) -> Self {
        Self {
            branch: status.branch,
            upstream: status.upstream,
            repo_path: status.repo_path,
            scope: status.scope,
            clean: status.clean,
            total_additions: status.total_additions,
            total_deletions: status.total_deletions,
            files: status.files.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct RepoFileDiffDto {
    pub path: String,
    pub status: String,
    pub diff: String,
    pub truncated: bool,
    pub is_binary: bool,
}

impl From<RepoFileDiff> for RepoFileDiffDto {
    fn from(diff: RepoFileDiff) -> Self {
        Self {
            path: diff.path,
            status: diff.status,
            diff: diff.diff,
            truncated: diff.truncated,
            is_binary: diff.is_binary,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct RepoBranchesDto {
    pub current: String,
    pub branches: Vec<String>,
}

impl From<RepoBranches> for RepoBranchesDto {
    fn from(branches: RepoBranches) -> Self {
        Self {
            current: branches.current,
            branches: branches.branches,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct RepoCommitOutcomeDto {
    pub commit_sha: String,
    pub branch: String,
    pub message: String,
}

impl From<RepoCommitOutcome> for RepoCommitOutcomeDto {
    fn from(outcome: RepoCommitOutcome) -> Self {
        Self {
            commit_sha: outcome.commit_sha,
            branch: outcome.branch,
            message: outcome.message,
        }
    }
}

fn parse_project_id(raw: &str) -> Result<ProjectId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("projectId".into()),
        message: "not a valid project id".into(),
    })
}

#[tauri::command]
pub async fn git_repo_status(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    scope: Option<String>,
) -> Result<RepoStatusDto, HubError> {
    let pid = parse_project_id(&project_id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(repo_status::repo_status(hub, pid, scope.as_deref())?.into())
    })
    .await
}

#[tauri::command]
pub async fn git_repo_file_diff(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    path: String,
    scope: Option<String>,
    staged: Option<bool>,
) -> Result<RepoFileDiffDto, HubError> {
    let pid = parse_project_id(&project_id)?;
    let effective_scope = scope.or_else(|| {
        if staged.unwrap_or(false) {
            Some("staged".into())
        } else {
            None
        }
    });
    super::hub_blocking(&state, move |hub| {
        Ok(repo_status::repo_file_diff(hub, pid, &path, effective_scope.as_deref())?.into())
    })
    .await
}

#[tauri::command]
pub async fn git_repo_branches(
    state: State<'_, Arc<Hub>>,
    project_id: String,
) -> Result<RepoBranchesDto, HubError> {
    let pid = parse_project_id(&project_id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(repo_status::repo_branches(hub, pid)?.into())
    })
    .await
}

#[tauri::command]
pub async fn git_repo_checkout(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    branch: String,
) -> Result<RepoBranchesDto, HubError> {
    let pid = parse_project_id(&project_id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(repo_status::repo_checkout(hub, pid, &branch)?.into())
    })
    .await
}

#[tauri::command]
pub async fn git_repo_commit(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    message: String,
    paths: Option<Vec<String>>,
) -> Result<RepoCommitOutcomeDto, HubError> {
    let pid = parse_project_id(&project_id)?;
    super::hub_blocking(&state, move |hub| {
        Ok(repo_status::repo_commit(hub, pid, &message, paths)?.into())
    })
    .await
}

pub(crate) fn parse_task_id(raw: &str) -> Result<TaskId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("taskId".into()),
        message: "not a valid task id".into(),
    })
}
