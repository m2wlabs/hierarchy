//! Stage/phase advancement, computed by the Hub - never by agents.
//!
//! A phase completes when all its tasks are `approved` + `merged`. A stage
//! completes when all its phases are complete, no task is blocked, every
//! approved task has evidence, and its exit criteria are satisfied. The next
//! stage activates only when the previous one is complete and its own entry
//! criteria pass.

use rusqlite::{Connection, Transaction, params};
use serde_json::json;

use crate::Hub;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::ids::{PlanVersionId, StageId};
use crate::plan::model::{Criterion, TypedCriterion};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AdvanceReport {
    pub phases_completed: Vec<String>,
    pub stages_completed: Vec<String>,
    pub stages_activated: Vec<String>,
}

impl AdvanceReport {
    pub fn is_empty(&self) -> bool {
        self.phases_completed.is_empty()
            && self.stages_completed.is_empty()
            && self.stages_activated.is_empty()
    }
}

/// Recompute phase/stage status for a plan inside the caller's transaction.
pub fn advance_in_tx(
    tx: &Transaction<'_>,
    plan: PlanVersionId,
    now: i64,
) -> HubResult<AdvanceReport> {
    let mut report = AdvanceReport::default();

    // 1. Complete phases whose tasks are all approved and merged.
    // One grouped query instead of one count per phase: stage advancement runs
    // inside every transition transaction, and a 10k-task plan has many phases.
    let phases: Vec<(String, String, i64, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT ph.id, ph.status, count(t.id),
                    coalesce(sum(CASE WHEN t.state = 'approved' AND t.merge_status = 'merged' THEN 1 ELSE 0 END), 0)
             FROM phases ph
             JOIN stages s ON s.id = ph.stage_id
             LEFT JOIN tasks t ON t.phase_id = ph.id
             WHERE s.plan_version_id = ?1
             GROUP BY ph.id
             ORDER BY s.ordinal, ph.ordinal",
        )?;
        stmt.query_map([plan.to_string()], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<Result<Vec<_>, _>>()?
    };

    for (phase_id, status, total, done) in phases {
        if status == "complete" {
            continue;
        }
        if total > 0 && done == total {
            // Phase freshness gate (C3): unmapped merged files block closing
            // the phase until a Leader maps and connects them.
            if !unmapped_files_in_phase(tx, &phase_id)?.is_empty() {
                continue;
            }
            tx.execute(
                "UPDATE phases SET status = 'complete' WHERE id = ?1",
                [&phase_id],
            )?;
            audit::append(
                tx,
                AuditEntry::new(now, ActorType::System, "phase.completed", "phase")
                    .entity_id(&phase_id),
            )?;
            report.phases_completed.push(phase_id);
        }
    }

    // 2. Complete active stages that satisfy every rule.
    struct StageRow {
        id: String,
        ordinal: i64,
        status: String,
        entry: String,
        exit: String,
    }
    let load_stages = |tx: &Transaction<'_>| -> HubResult<Vec<StageRow>> {
        let mut stmt = tx.prepare(
            "SELECT id, ordinal, status, entry_criteria_json, exit_criteria_json
             FROM stages WHERE plan_version_id = ?1 ORDER BY ordinal",
        )?;
        let rows = stmt
            .query_map([plan.to_string()], |row| {
                Ok(StageRow {
                    id: row.get(0)?,
                    ordinal: row.get(1)?,
                    status: row.get(2)?,
                    entry: row.get(3)?,
                    exit: row.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    };

    for stage in load_stages(tx)? {
        if stage.status != "active" {
            continue;
        }
        if stage_can_complete(tx, &stage.id, &stage.exit)? {
            tx.execute(
                "UPDATE stages SET status = 'complete' WHERE id = ?1",
                [&stage.id],
            )?;
            audit::append(
                tx,
                AuditEntry::new(now, ActorType::System, "stage.completed", "stage")
                    .entity_id(&stage.id),
            )?;
            report.stages_completed.push(stage.id);
        }
    }

    // 3. Activate the first locked stage whose predecessor is complete.
    let stages = load_stages(tx)?;
    for (index, stage) in stages.iter().enumerate() {
        if stage.status != "locked" {
            continue;
        }
        let previous_complete = index == 0 || stages[index - 1].status == "complete";
        if !previous_complete {
            continue;
        }
        if criteria_satisfied(tx, &stage.id, &stage.entry)? {
            tx.execute(
                "UPDATE stages SET status = 'active' WHERE id = ?1",
                [&stage.id],
            )?;
            audit::append(
                tx,
                AuditEntry::new(now, ActorType::System, "stage.activated", "stage")
                    .entity_id(&stage.id)
                    .payload(json!({ "ordinal": stage.ordinal })),
            )?;
            report.stages_activated.push(stage.id.clone());
            break;
        }
    }

    Ok(report)
}

/// Live Z2 file nodes merged for this phase that still need a Leader mapping.
pub fn unmapped_files_in_phase(conn: &Connection, phase_id: &str) -> HubResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT coalesce(path, label) FROM graph_nodes
         WHERE graph_kind = 'live' AND zoom_level = 2 AND mapped_state = 'unmapped'
           AND phase_id = ?1 ORDER BY path, label",
    )?;
    let rows = stmt
        .query_map([phase_id], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Explicit phase-close gate used by tests and callers: returns
/// `canvas.unmapped_files_remaining` when the leader still has files to map.
pub fn ensure_phase_complete_allowed(conn: &Connection, phase_id: &str) -> HubResult<()> {
    let paths = unmapped_files_in_phase(conn, phase_id)?;
    if paths.is_empty() {
        return Ok(());
    }
    Err(HubError::CanvasUnmappedFiles {
        count: paths.len(),
        paths,
    })
}

fn stage_can_complete(
    tx: &Transaction<'_>,
    stage_id: &str,
    exit_criteria: &str,
) -> HubResult<bool> {
    let incomplete_phases: i64 = tx.query_row(
        "SELECT count(*) FROM phases WHERE stage_id = ?1 AND status <> 'complete'",
        [stage_id],
        |row| row.get(0),
    )?;
    if incomplete_phases > 0 {
        return Ok(false);
    }
    if blocked_tasks(tx, stage_id)? > 0 {
        return Ok(false);
    }
    let approved_without_evidence: i64 = tx.query_row(
        "SELECT count(*) FROM tasks t
         JOIN phases ph ON ph.id = t.phase_id
         WHERE ph.stage_id = ?1 AND t.state = 'approved'
           AND NOT EXISTS (SELECT 1 FROM evidence e WHERE e.task_id = t.id)",
        [stage_id],
        |row| row.get(0),
    )?;
    if approved_without_evidence > 0 {
        return Ok(false);
    }
    criteria_satisfied(tx, stage_id, exit_criteria)
}

fn criteria_satisfied(
    tx: &Transaction<'_>,
    stage_id: &str,
    criteria_json: &str,
) -> HubResult<bool> {
    let criteria: Vec<Criterion> = serde_json::from_str(criteria_json).unwrap_or_default();
    for criterion in criteria {
        let ok = match criterion {
            // Free text is display-only: only a human can assert it.
            Criterion::Text(_) | Criterion::Typed(TypedCriterion::ManualHumanSignoff) => {
                has_signoff(tx, stage_id)?
            }
            Criterion::Typed(TypedCriterion::AllPhasesComplete) => {
                tx.query_row(
                    "SELECT count(*) FROM phases WHERE stage_id = ?1 AND status <> 'complete'",
                    [stage_id],
                    |row| row.get::<_, i64>(0),
                )? == 0
            }
            Criterion::Typed(TypedCriterion::NoBlockedTasks) => blocked_tasks(tx, stage_id)? == 0,
            Criterion::Typed(TypedCriterion::AllTasksHaveEvidence) => {
                tx.query_row(
                    "SELECT count(*) FROM tasks t
                     JOIN phases ph ON ph.id = t.phase_id
                     WHERE ph.stage_id = ?1
                       AND NOT EXISTS (SELECT 1 FROM evidence e WHERE e.task_id = t.id)",
                    [stage_id],
                    |row| row.get::<_, i64>(0),
                )? == 0
            }
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

fn blocked_tasks(tx: &Transaction<'_>, stage_id: &str) -> HubResult<i64> {
    Ok(tx.query_row(
        "SELECT count(*) FROM tasks t JOIN phases ph ON ph.id = t.phase_id
         WHERE ph.stage_id = ?1 AND t.state = 'blocked'",
        [stage_id],
        |row| row.get(0),
    )?)
}

fn has_signoff(tx: &Transaction<'_>, stage_id: &str) -> HubResult<bool> {
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM stage_signoffs WHERE stage_id = ?1",
        [stage_id],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

/// Record a human signoff for a stage and re-run advancement.
pub fn sign_off_stage(hub: &Hub, stage_id: StageId, signed_by: &str) -> HubResult<AdvanceReport> {
    if signed_by.trim().is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("signed_by".into()),
            message: "a signoff needs a human identity".into(),
        });
    }
    let now = hub.clock().now_ms();

    let (plan, report) = hub.db().write(|tx| {
        let plan: String = tx
            .query_row(
                "SELECT plan_version_id FROM stages WHERE id = ?1",
                [stage_id.to_string()],
                |row| row.get(0),
            )
            .map_err(|_| HubError::StageNotFound {
                id: stage_id.to_string(),
            })?;
        tx.execute(
            "INSERT INTO stage_signoffs (stage_id, signed_by, signed_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(stage_id) DO UPDATE SET signed_by = excluded.signed_by, signed_at = excluded.signed_at",
            params![stage_id.to_string(), signed_by.trim(), now],
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "stage.signed_off", "stage")
                .entity_id(stage_id.to_string())
                .payload(json!({ "signedBy": signed_by.trim() })),
        )?;
        let plan: PlanVersionId = plan
            .parse()
            .map_err(|_| HubError::internal("bad plan id on stage"))?;
        let report = advance_in_tx(tx, plan, now)?;
        Ok((plan, report))
    })?;

    hub.events().publish(crate::events::HubEvent::new(
        now,
        "stage.signed_off",
        crate::events::EntityRef::new("stage", stage_id.to_string()),
        json!({}),
    ));
    publish_advance_events(hub, plan, now, &report);
    Ok(report)
}

/// Publish one event per advancement change.
pub fn publish_advance_events(hub: &Hub, plan: PlanVersionId, now: i64, report: &AdvanceReport) {
    for phase in &report.phases_completed {
        hub.events().publish(crate::events::HubEvent::new(
            now,
            "phase.completed",
            crate::events::EntityRef::new("phase", phase.clone()),
            json!({}),
        ));
    }
    for stage in &report.stages_completed {
        hub.events().publish(crate::events::HubEvent::new(
            now,
            "stage.completed",
            crate::events::EntityRef::new("stage", stage.clone()),
            json!({}),
        ));
    }
    for stage in &report.stages_activated {
        hub.events().publish(crate::events::HubEvent::new(
            now,
            "stage.activated",
            crate::events::EntityRef::new("stage", stage.clone()),
            json!({}),
        ));
    }
    let _ = plan;
}

/// Recompute advancement for a plan and publish the resulting events.
pub fn advance(hub: &Hub, plan: PlanVersionId) -> HubResult<AdvanceReport> {
    let now = hub.clock().now_ms();
    let report = hub.db().write(|tx| advance_in_tx(tx, plan, now))?;
    publish_advance_events(hub, plan, now, &report);
    Ok(report)
}

/// Read-only helper used by tests and the UI: current stage statuses.
pub fn stage_statuses(conn: &Connection, plan: PlanVersionId) -> HubResult<Vec<(String, String)>> {
    let mut stmt =
        conn.prepare("SELECT id, status FROM stages WHERE plan_version_id = ?1 ORDER BY ordinal")?;
    let rows = stmt
        .query_map([plan.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}
