//! Plans: versioned, locked execution trees (Stages -> Phases -> Tasks).

pub mod import;
pub mod model;
pub mod validate;

use std::str::FromStr;

use serde_json::json;

use crate::Hub;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::{PlanVersionId, ProjectId};

pub use import::{ImportedPlan, import};
pub use model::PlanDraft;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanStatus {
    Draft,
    Locked,
    Superseded,
}

impl PlanStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            PlanStatus::Draft => "draft",
            PlanStatus::Locked => "locked",
            PlanStatus::Superseded => "superseded",
        }
    }
}

impl FromStr for PlanStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "draft" => Ok(PlanStatus::Draft),
            "locked" => Ok(PlanStatus::Locked),
            "superseded" => Ok(PlanStatus::Superseded),
            other => Err(format!("unknown plan status '{other}'")),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlanVersion {
    pub id: PlanVersionId,
    pub project_id: ProjectId,
    pub version: i64,
    pub spec_hash: String,
    pub blueprint_hash: Option<String>,
    pub status: PlanStatus,
    pub locked_at: Option<i64>,
    pub locked_by: Option<String>,
    pub created_at: i64,
}

/// Load a plan version.
pub fn get(hub: &Hub, id: PlanVersionId) -> HubResult<PlanVersion> {
    hub.db()
        .read(|conn| {
            let plan = conn
                .query_row(
                    "SELECT id, project_id, version, spec_hash, blueprint_hash, status,
                            locked_at, locked_by, created_at
                     FROM plan_versions WHERE id = ?1",
                    [id.to_string()],
                    |row| {
                        Ok(PlanVersion {
                            id: row.get::<_, String>(0)?.parse().map_err(|err| {
                                rusqlite::Error::FromSqlConversionFailure(
                                    0,
                                    rusqlite::types::Type::Text,
                                    Box::new(err),
                                )
                            })?,
                            project_id: row.get::<_, String>(1)?.parse().map_err(|err| {
                                rusqlite::Error::FromSqlConversionFailure(
                                    1,
                                    rusqlite::types::Type::Text,
                                    Box::new(err),
                                )
                            })?,
                            version: row.get(2)?,
                            spec_hash: row.get(3)?,
                            blueprint_hash: row.get(4)?,
                            status: row.get::<_, String>(5)?.parse().map_err(|err: String| {
                                rusqlite::Error::FromSqlConversionFailure(
                                    5,
                                    rusqlite::types::Type::Text,
                                    Box::new(std::io::Error::new(
                                        std::io::ErrorKind::InvalidData,
                                        err,
                                    )),
                                )
                            })?,
                            locked_at: row.get(6)?,
                            locked_by: row.get(7)?,
                            created_at: row.get(8)?,
                        })
                    },
                )
                .ok();
            Ok(plan)
        })?
        .ok_or_else(|| HubError::PlanNotFound { id: id.to_string() })
}

/// A stage with its phases and tasks, for the UI plan tree.
#[derive(Debug, Clone, PartialEq)]
pub struct StageTree {
    pub id: crate::ids::StageId,
    pub ordinal: i64,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    pub entry_criteria: Vec<model::Criterion>,
    pub exit_criteria: Vec<model::Criterion>,
    pub phases: Vec<PhaseTree>,
}

/// A phase with its tasks.
#[derive(Debug, Clone, PartialEq)]
pub struct PhaseTree {
    pub id: crate::ids::PhaseId,
    pub ordinal: i64,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    pub tasks: Vec<crate::task::Task>,
}

/// The full locked/draft plan tree of a plan version.
pub fn tree(hub: &Hub, id: PlanVersionId) -> HubResult<Vec<StageTree>> {
    use std::collections::HashMap;

    let plan = get(hub, id)?;
    hub.db().read(|conn| {
        let tasks = crate::task::repo::list_by_plan(conn, plan.id)?;
        let mut tasks_by_phase: HashMap<String, Vec<crate::task::Task>> = HashMap::new();
        for task in tasks {
            tasks_by_phase
                .entry(task.phase_id.to_string())
                .or_default()
                .push(task);
        }

        let mut phase_stmt = conn.prepare(
            "SELECT ph.id, ph.stage_id, ph.ordinal, ph.name, ph.description, ph.status
             FROM phases ph JOIN stages s ON s.id = ph.stage_id
             WHERE s.plan_version_id = ?1 ORDER BY ph.ordinal",
        )?;
        let mut phases_by_stage: HashMap<String, Vec<PhaseTree>> = HashMap::new();
        let phase_rows = phase_stmt
            .query_map([plan.id.to_string()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (id_raw, stage_raw, ordinal, name, description, status) in phase_rows {
            let id: crate::ids::PhaseId = id_raw
                .parse()
                .map_err(|_| HubError::internal("bad phase id"))?;
            let tasks = tasks_by_phase.remove(&id_raw).unwrap_or_default();
            phases_by_stage
                .entry(stage_raw)
                .or_default()
                .push(PhaseTree {
                    id,
                    ordinal,
                    name,
                    description,
                    status,
                    tasks,
                });
        }

        let mut stage_stmt = conn.prepare(
            "SELECT id, ordinal, name, description, entry_criteria_json, exit_criteria_json, status
             FROM stages WHERE plan_version_id = ?1 ORDER BY ordinal",
        )?;
        let stage_rows = stage_stmt
            .query_map([plan.id.to_string()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut stages = Vec::new();
        for (id_raw, ordinal, name, description, entry_raw, exit_raw, status) in stage_rows {
            let id: crate::ids::StageId = id_raw
                .parse()
                .map_err(|_| HubError::internal("bad stage id"))?;
            let entry_criteria = serde_json::from_str(&entry_raw).unwrap_or_default();
            let exit_criteria = serde_json::from_str(&exit_raw).unwrap_or_default();
            let phases = phases_by_stage.remove(&id_raw).unwrap_or_default();
            stages.push(StageTree {
                id,
                ordinal,
                name,
                description,
                status,
                entry_criteria,
                exit_criteria,
                phases,
            });
        }
        Ok(stages)
    })
}

/// Lock a plan version. Human-only: agents can never reach this path.
///
/// Supersedes any previously locked version of the same project and makes this
/// one current.
pub fn lock(hub: &Hub, id: PlanVersionId, locked_by: &str) -> HubResult<PlanVersion> {
    if locked_by.trim().is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("locked_by".into()),
            message: "locking a plan requires a human identity".into(),
        });
    }
    let now = hub.clock().now_ms();

    let project_id: ProjectId = hub.db().write(|tx| {
        let (project_id, status): (String, String) = tx
            .query_row(
                "SELECT project_id, status FROM plan_versions WHERE id = ?1",
                [id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|_| HubError::PlanNotFound { id: id.to_string() })?;
        if status != "draft" {
            return Err(HubError::InvalidInput {
                field: Some("id".into()),
                message: format!("only draft plans can be locked (status is '{status}')"),
            });
        }

        tx.execute(
            "UPDATE plan_versions SET status = 'superseded' WHERE project_id = ?1 AND status = 'locked'",
            [&project_id],
        )?;
        tx.execute(
            "UPDATE plan_versions SET status = 'locked', locked_at = ?2, locked_by = ?3 WHERE id = ?1",
            rusqlite::params![id.to_string(), now, locked_by.trim()],
        )?;
        tx.execute(
            "UPDATE projects SET current_plan_version_id = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![project_id, id.to_string(), now],
        )?;
        // The first stage becomes active; later stages stay locked.
        tx.execute(
            "UPDATE stages SET status = 'active'
             WHERE plan_version_id = ?1
               AND ordinal = (SELECT min(ordinal) FROM stages WHERE plan_version_id = ?1)",
            [id.to_string()],
        )?;

        let project_uuid: ProjectId = project_id
            .parse()
            .map_err(|_| HubError::internal("bad project id"))?;
        crate::cost::guard::apply_default_budgets_in_tx(tx, project_uuid, id)?;
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "plan.locked", "plan_version")
                .entity_id(id.to_string())
                .project(project_uuid)
                .payload(json!({ "lockedBy": locked_by.trim() })),
        )?;

        Ok(project_uuid)
    })?;

    hub.events().publish(
        HubEvent::new(
            now,
            "plan.locked",
            EntityRef::new("plan_version", id.to_string()),
            json!({}),
        )
        .project(project_id.to_string()),
    );

    crate::graph::drift::create_plan_snapshot(hub, project_id, &id.to_string(), locked_by.trim())?;

    get(hub, id)
}

#[cfg(test)]
mod tests;
