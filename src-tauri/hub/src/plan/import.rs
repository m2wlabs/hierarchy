//! Plan import: validate a draft, then persist its full tree in one transaction.

use std::collections::HashMap;

use serde_json::json;
use sha2::{Digest, Sha256};

use crate::Hub;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::{PhaseId, PlanVersionId, ProjectId, StageId, TaskId};

use super::model::PlanDraft;
use super::validate;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedPlan {
    pub plan_version_id: PlanVersionId,
    pub version: i64,
    pub stages: usize,
    pub phases: usize,
    pub tasks: usize,
    pub warnings: Vec<String>,
}

/// Import a plan draft as a new draft plan version.
pub fn import(hub: &Hub, project_id: ProjectId, draft: PlanDraft) -> HubResult<ImportedPlan> {
    let validation = validate::validate(&draft)?;
    let now = hub.clock().now_ms();

    let spec_hash = match &draft.spec_hash {
        Some(hash) => hash.clone(),
        None => {
            let bytes = serde_json::to_vec(&draft)
                .map_err(|err| HubError::internal(format!("cannot hash plan draft: {err}")))?;
            hex::encode(Sha256::digest(bytes))
        }
    };
    let blueprint_hash = draft.blueprint_hash.clone();
    let plan_version_id = PlanVersionId::new();

    let (version, stages, phases, tasks) = hub.db().write(|tx| {
        let project_exists: i64 = tx.query_row(
            "SELECT count(*) FROM projects WHERE id = ?1",
            [project_id.to_string()],
            |row| row.get(0),
        )?;
        if project_exists == 0 {
            return Err(HubError::ProjectNotFound {
                id: project_id.to_string(),
            });
        }

        let version: i64 = tx.query_row(
            "SELECT coalesce(max(version), 0) + 1 FROM plan_versions WHERE project_id = ?1",
            [project_id.to_string()],
            |row| row.get(0),
        )?;
        tx.execute(
            "INSERT INTO plan_versions
                (id, project_id, version, spec_hash, blueprint_hash, status, hooks_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'draft', ?6, ?7)",
            rusqlite::params![
                plan_version_id.to_string(),
                project_id.to_string(),
                version,
                spec_hash,
                blueprint_hash,
                json_string(&draft.hooks)?,
                now
            ],
        )?;

        let mut task_by_key: HashMap<String, TaskId> = HashMap::new();
        let mut dependencies: Vec<(TaskId, String)> = Vec::new();
        let mut stage_count = 0usize;
        let mut phase_count = 0usize;
        let mut task_count = 0usize;

        for (stage_idx, stage) in draft.stages.iter().enumerate() {
            let stage_id = StageId::new();
            stage_count += 1;
            tx.execute(
                "INSERT INTO stages
                    (id, plan_version_id, ordinal, name, description, entry_criteria_json, exit_criteria_json, status)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'locked')",
                rusqlite::params![
                    stage_id.to_string(),
                    plan_version_id.to_string(),
                    (stage_idx + 1) as i64,
                    stage.name.trim(),
                    stage.description,
                    json_string(&stage.entry_criteria)?,
                    json_string(&stage.exit_criteria)?,
                ],
            )?;

            for (phase_idx, phase) in stage.phases.iter().enumerate() {
                let phase_id = PhaseId::new();
                phase_count += 1;
                tx.execute(
                    "INSERT INTO phases (id, stage_id, ordinal, name, description, status)
                     VALUES (?1, ?2, ?3, ?4, ?5, 'pending')",
                    rusqlite::params![
                        phase_id.to_string(),
                        stage_id.to_string(),
                        (phase_idx + 1) as i64,
                        phase.name.trim(),
                        phase.description,
                    ],
                )?;

                for (task_idx, task) in phase.tasks.iter().enumerate() {
                    let task_id = TaskId::new();
                    task_count += 1;
                    tx.execute(
                        "INSERT INTO tasks
                            (id, phase_id, ordinal, title, description, state, version,
                             min_tier, required_capabilities_json, required_evidence_json,
                             lock_keys_json, touches_paths_json, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, 'pending', 0, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
                        rusqlite::params![
                            task_id.to_string(),
                            phase_id.to_string(),
                            (task_idx + 1) as i64,
                            task.title.trim(),
                            task.description,
                            task.min_tier.as_str(),
                            json_string(&task.required_capabilities)?,
                            json_string(&task.required_evidence)?,
                            json_string(&task.lock_keys)?,
                            json_string(&task.touches_paths)?,
                            now,
                        ],
                    )?;
                    task_by_key.insert(task.key.trim().to_string(), task_id);
                    for dep in &task.depends_on {
                        dependencies.push((task_id, dep.clone()));
                    }
                }
            }
        }

        // Dependencies can only be inserted once every task exists.
        for (task_id, dep_key) in &dependencies {
            let dep_id = task_by_key.get(dep_key).ok_or_else(|| HubError::InvalidInput {
                field: Some("depends_on".into()),
                message: format!("unknown task key '{dep_key}'"),
            })?;
            tx.execute(
                "INSERT INTO task_dependencies (task_id, depends_on_task_id) VALUES (?1, ?2)",
                rusqlite::params![task_id.to_string(), dep_id.to_string()],
            )?;
        }

        crate::hooks::insert_plan_hooks_in_tx(
            tx,
            plan_version_id,
            &draft.hooks,
            &task_by_key,
            now,
        )?;

        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "plan.imported", "plan_version")
                .entity_id(plan_version_id.to_string())
                .project(project_id)
                .payload(json!({
                    "version": version,
                    "stages": stage_count,
                    "phases": phase_count,
                    "tasks": task_count,
                })),
        )?;

        Ok((version, stage_count, phase_count, task_count))
    })?;

    hub.events().publish(
        HubEvent::new(
            now,
            "plan.imported",
            EntityRef::new("plan_version", plan_version_id.to_string()),
            json!({ "version": version, "tasks": tasks }),
        )
        .project(project_id.to_string()),
    );

    Ok(ImportedPlan {
        plan_version_id,
        version,
        stages,
        phases,
        tasks,
        warnings: validation.warnings,
    })
}

fn json_string<T: serde::Serialize>(value: &T) -> HubResult<String> {
    serde_json::to_string(value)
        .map_err(|err| HubError::internal(format!("cannot serialize plan field: {err}")))
}
