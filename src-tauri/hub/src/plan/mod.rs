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

    get(hub, id)
}

#[cfg(test)]
mod tests;
