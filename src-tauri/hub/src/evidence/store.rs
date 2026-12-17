//! Evidence records: append-only, checksummed proof that work was done.
//!
//! Corrections are new records; nothing is ever updated or deleted (also
//! enforced by database triggers).

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::evidence::EvidenceKind;
use crate::ids::{AttemptId, EvidenceId, TaskId};
use crate::state::{EventInput, TaskEvent};
use crate::task::repo as task_repo;

/// Maximum stored payload size (bytes of JSON).
pub const MAX_PAYLOAD_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    pub id: EvidenceId,
    pub task_id: TaskId,
    pub attempt_id: Option<AttemptId>,
    pub agent_id: Option<String>,
    pub kind: EvidenceKind,
    pub payload_json: String,
    pub checksum_sha256: String,
    pub created_at: i64,
}

const COLUMNS: &str =
    "id, task_id, attempt_id, agent_id, kind, payload_json, checksum_sha256, created_at";

/// Post an evidence record, then advance the task to `evidence_posted` and run
/// the structural validator.
///
/// The fencing token is checked before anything is written, so a zombie agent
/// cannot leave evidence behind.
pub fn post_evidence(
    hub: &Hub,
    task_id: TaskId,
    actor: &Actor,
    fencing_token: i64,
    kind: EvidenceKind,
    payload: Value,
) -> HubResult<Evidence> {
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    let now = hub.clock().now_ms();
    hub.db().read(|conn| {
        crate::state::machine::ensure_agent_mutation(conn, &task, actor, Some(fencing_token), now)
    })?;

    let payload_json = serde_json::to_string(&payload)
        .map_err(|err| HubError::internal(format!("cannot serialize evidence: {err}")))?;
    if payload_json.len() > MAX_PAYLOAD_BYTES {
        return Err(HubError::InvalidInput {
            field: Some("payload".into()),
            message: format!(
                "evidence payload is {} bytes; the limit is {MAX_PAYLOAD_BYTES}",
                payload_json.len()
            ),
        });
    }
    let checksum = hex::encode(Sha256::digest(payload_json.as_bytes()));

    let evidence = hub.db().write(|tx| {
        let attempt_id = tx
            .query_row(
                "SELECT id FROM task_attempts WHERE task_id = ?1 AND ended_at IS NULL
                 ORDER BY attempt_no DESC LIMIT 1",
                [task_id.to_string()],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        let id = EvidenceId::new();
        tx.execute(
            "INSERT INTO evidence
                (id, task_id, attempt_id, agent_id, kind, payload_json, checksum_sha256, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.to_string(),
                task_id.to_string(),
                attempt_id,
                actor.id_str(),
                kind.as_str(),
                payload_json,
                checksum,
                now
            ],
        )?;
        audit::append(
            tx,
            AuditEntry::new(now, actor.kind.audit_type(), "evidence.posted", "task")
                .entity_id(task_id.to_string())
                .payload(json!({ "kind": kind.as_str(), "checksum": checksum })),
        )?;
        Ok(Evidence {
            id,
            task_id,
            attempt_id: attempt_id.and_then(|raw: String| raw.parse().ok()),
            agent_id: actor.id_str().map(str::to_string),
            kind,
            payload_json,
            checksum_sha256: checksum,
            created_at: now,
        })
    })?;

    hub.apply_event(
        task_id,
        TaskEvent::PostEvidence,
        actor,
        EventInput {
            fencing_token: Some(fencing_token),
            ..Default::default()
        },
    )?;

    if let Some(error) = validate_and_apply(hub, task_id)? {
        return Err(HubError::EvidenceInvalid {
            task_id: task_id.to_string(),
            missing: error
                .missing
                .iter()
                .map(|kind| kind.as_str().to_string())
                .collect(),
        });
    }
    Ok(evidence)
}

/// Evidence of the task's latest attempt (all evidence if there is no attempt).
pub fn latest_for_task(conn: &Connection, task_id: TaskId) -> HubResult<Vec<Evidence>> {
    let attempt: Option<String> = conn
        .query_row(
            "SELECT id FROM task_attempts WHERE task_id = ?1 ORDER BY attempt_no DESC LIMIT 1",
            [task_id.to_string()],
            |row| row.get(0),
        )
        .optional()?;

    let sql = format!(
        "SELECT {COLUMNS} FROM evidence WHERE task_id = ?1 {} ORDER BY created_at, id",
        if attempt.is_some() {
            "AND attempt_id = ?2"
        } else {
            ""
        }
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = match &attempt {
        Some(attempt) => stmt
            .query_map(params![task_id.to_string(), attempt], evidence_from_row)?
            .collect::<Result<Vec<_>, _>>()?,
        None => stmt
            .query_map([task_id.to_string()], evidence_from_row)?
            .collect::<Result<Vec<_>, _>>()?,
    };
    Ok(rows)
}

pub fn get(conn: &Connection, id: EvidenceId) -> HubResult<Option<Evidence>> {
    let sql = format!("SELECT {COLUMNS} FROM evidence WHERE id = ?1");
    Ok(conn
        .query_row(&sql, [id.to_string()], evidence_from_row)
        .optional()?)
}

/// A structural evidence failure: which required kinds are missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceValidationError {
    pub missing: Vec<EvidenceKind>,
}

impl std::fmt::Display for EvidenceValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "missing required evidence: {}",
            self.missing
                .iter()
                .map(|kind| kind.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

/// Context handed to an evidence validator.
pub struct EvidenceContext<'a> {
    pub task: &'a crate::task::Task,
    pub evidence: &'a [Evidence],
}

/// Phase 3 adds content analysis and anti-fake checks here.
pub trait EvidenceValidator {
    fn validate(&self, context: &EvidenceContext<'_>) -> Result<(), EvidenceValidationError>;
}

/// Passes only when every `required_evidence` kind has at least one record.
pub struct StructuralEvidenceValidator;

impl EvidenceValidator for StructuralEvidenceValidator {
    fn validate(&self, context: &EvidenceContext<'_>) -> Result<(), EvidenceValidationError> {
        let required = context.task.required_evidence();
        let present: std::collections::HashSet<EvidenceKind> =
            context.evidence.iter().map(|record| record.kind).collect();
        let missing: Vec<EvidenceKind> = required
            .iter()
            .map(|requirement| requirement.kind)
            .filter(|kind| !present.contains(kind))
            .collect();
        if missing.is_empty() {
            Ok(())
        } else {
            Err(EvidenceValidationError { missing })
        }
    }
}

/// Run the structural validator for a task in `evidence_posted` and apply the
/// system validation event. Returns the missing kinds when validation fails.
pub fn validate_and_apply(
    hub: &Hub,
    task_id: TaskId,
) -> HubResult<Option<EvidenceValidationError>> {
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    if task.state != crate::state::TaskState::EvidencePosted {
        return Ok(None);
    }

    let evidence = hub.db().read(|conn| latest_for_task(conn, task_id))?;
    let result = StructuralEvidenceValidator.validate(&EvidenceContext {
        task: &task,
        evidence: &evidence,
    });

    let system = Actor::system();
    match &result {
        Ok(()) => {
            hub.apply_event(
                task_id,
                TaskEvent::ValidationPassed,
                &system,
                EventInput::default(),
            )?;
        }
        Err(error) => {
            hub.apply_event(
                task_id,
                TaskEvent::ValidationFailed,
                &system,
                EventInput {
                    reason: Some(error.to_string()),
                    ..Default::default()
                },
            )?;
        }
    }
    Ok(result.err())
}

fn evidence_from_row(row: &Row<'_>) -> rusqlite::Result<Evidence> {
    Ok(Evidence {
        id: row.get::<_, String>(0)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?,
        task_id: row.get::<_, String>(1)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(err))
        })?,
        attempt_id: row
            .get::<_, Option<String>>(2)?
            .and_then(|raw| raw.parse().ok()),
        agent_id: row.get(3)?,
        kind: row.get::<_, String>(4)?.parse().map_err(|err: String| {
            rusqlite::Error::FromSqlConversionFailure(
                4,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
            )
        })?,
        payload_json: row.get(5)?,
        checksum_sha256: row.get(6)?,
        created_at: row.get(7)?,
    })
}
