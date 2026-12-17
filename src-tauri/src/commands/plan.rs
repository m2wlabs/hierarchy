//! Plan and stage commands.

use hierarchy_hub::Hub;
use hierarchy_hub::actor::Actor;
use hierarchy_hub::error::HubError;
use hierarchy_hub::ids::{PlanVersionId, ProjectId, StageId};
use hierarchy_hub::plan::{self, ImportedPlan, PlanDraft, PlanVersion};
use hierarchy_hub::state::{AdvanceReport, sign_off_stage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use tauri::State;
use ts_rs::TS;

use super::task::TaskDto;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct PlanVersionDto {
    pub id: String,
    pub project_id: String,
    pub version: i64,
    pub spec_hash: String,
    pub blueprint_hash: Option<String>,
    pub status: String,
    pub locked_at: Option<i64>,
    pub locked_by: Option<String>,
    pub created_at: i64,
}

impl From<PlanVersion> for PlanVersionDto {
    fn from(plan: PlanVersion) -> Self {
        Self {
            id: plan.id.to_string(),
            project_id: plan.project_id.to_string(),
            version: plan.version,
            spec_hash: plan.spec_hash,
            blueprint_hash: plan.blueprint_hash,
            status: plan.status.as_str().to_string(),
            locked_at: plan.locked_at,
            locked_by: plan.locked_by,
            created_at: plan.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ImportedPlanDto {
    pub plan_version_id: String,
    pub version: i64,
    pub stages: usize,
    pub phases: usize,
    pub tasks: usize,
    pub warnings: Vec<String>,
}

impl From<ImportedPlan> for ImportedPlanDto {
    fn from(plan: ImportedPlan) -> Self {
        Self {
            plan_version_id: plan.plan_version_id.to_string(),
            version: plan.version,
            stages: plan.stages,
            phases: plan.phases,
            tasks: plan.tasks,
            warnings: plan.warnings,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct PhaseTreeDto {
    pub id: String,
    pub ordinal: i64,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    pub tasks: Vec<TaskDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct StageTreeDto {
    pub id: String,
    pub ordinal: i64,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    pub entry_criteria: Vec<Value>,
    pub exit_criteria: Vec<Value>,
    pub phases: Vec<PhaseTreeDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct PlanTreeDto {
    pub plan: PlanVersionDto,
    pub stages: Vec<StageTreeDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct AdvanceReportDto {
    pub phases_completed: Vec<String>,
    pub stages_completed: Vec<String>,
    pub stages_activated: Vec<String>,
}

impl From<AdvanceReport> for AdvanceReportDto {
    fn from(report: AdvanceReport) -> Self {
        Self {
            phases_completed: report.phases_completed,
            stages_completed: report.stages_completed,
            stages_activated: report.stages_activated,
        }
    }
}

#[tauri::command]
pub async fn plan_import(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    draft: Value,
) -> Result<ImportedPlanDto, HubError> {
    let project_id: ProjectId = project_id.parse().map_err(|_| HubError::InvalidInput {
        field: Some("projectId".into()),
        message: "not a valid project id".into(),
    })?;
    let draft: PlanDraft = serde_json::from_value(draft).map_err(|err| HubError::InvalidInput {
        field: Some("draft".into()),
        message: format!("plan draft does not match the schema: {err}"),
    })?;
    super::hub_blocking(&state, move |hub| {
        Ok(plan::import(hub, project_id, draft)?.into())
    })
    .await
}

#[tauri::command]
pub async fn plan_get(state: State<'_, Arc<Hub>>, id: String) -> Result<PlanVersionDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        Ok(plan::get(hub, parse_plan_id(&id)?)?.into())
    })
    .await
}

/// Human-only: lock a draft plan version.
#[tauri::command]
pub async fn plan_lock(state: State<'_, Arc<Hub>>, id: String) -> Result<PlanVersionDto, HubError> {
    let locked_by = Actor::human().id.unwrap_or_else(|| "local-owner".into());
    super::hub_blocking(&state, move |hub| {
        Ok(plan::lock(hub, parse_plan_id(&id)?, &locked_by)?.into())
    })
    .await
}

#[tauri::command]
pub async fn plan_tree(state: State<'_, Arc<Hub>>, id: String) -> Result<PlanTreeDto, HubError> {
    let plan_id = parse_plan_id(&id)?;
    super::hub_blocking(&state, move |hub| {
        let plan = plan::get(hub, plan_id)?;
        let stages = plan::tree(hub, plan_id)?;
        Ok(PlanTreeDto {
            plan: plan.into(),
            stages: stages
                .into_iter()
                .map(|stage| StageTreeDto {
                    id: stage.id.to_string(),
                    ordinal: stage.ordinal,
                    name: stage.name,
                    description: stage.description,
                    status: stage.status,
                    entry_criteria: stage
                        .entry_criteria
                        .into_iter()
                        .map(|c| serde_json::to_value(c).unwrap_or(Value::Null))
                        .collect(),
                    exit_criteria: stage
                        .exit_criteria
                        .into_iter()
                        .map(|c| serde_json::to_value(c).unwrap_or(Value::Null))
                        .collect(),
                    phases: stage
                        .phases
                        .into_iter()
                        .map(|phase| PhaseTreeDto {
                            id: phase.id.to_string(),
                            ordinal: phase.ordinal,
                            name: phase.name,
                            description: phase.description,
                            status: phase.status,
                            tasks: phase.tasks.into_iter().map(Into::into).collect(),
                        })
                        .collect(),
                })
                .collect(),
        })
    })
    .await
}

/// Human-only: sign off a stage that requires `ManualHumanSignoff` and re-run
/// advancement.
#[tauri::command]
pub async fn stage_sign_off(
    state: State<'_, Arc<Hub>>,
    stage_id: String,
    signed_by: Option<String>,
) -> Result<AdvanceReportDto, HubError> {
    let stage_id: StageId = stage_id.parse().map_err(|_| HubError::InvalidInput {
        field: Some("stageId".into()),
        message: "not a valid stage id".into(),
    })?;
    let signed_by = signed_by.unwrap_or_else(|| "local-owner".into());
    super::hub_blocking(&state, move |hub| {
        Ok(sign_off_stage(hub, stage_id, &signed_by)?.into())
    })
    .await
}

pub(crate) fn parse_plan_id(raw: &str) -> Result<PlanVersionId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("planId".into()),
        message: "not a valid plan version id".into(),
    })
}
