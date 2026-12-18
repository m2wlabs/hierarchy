//! Evidence records: append-only, checksummed proof that work was done.
//!
//! Corrections are new records; nothing is ever updated or deleted (also
//! enforced by database triggers). Large artifacts go to the encrypted vault.

use base64::Engine as _;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::evidence::EvidenceKind;
use crate::evidence::vault;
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

/// Optional artifact uploaded with an evidence record (base64-encoded).
#[derive(Debug, Clone)]
pub struct EvidenceArtifactInput {
    pub filename: Option<String>,
    pub mime: String,
    pub data_base64: String,
}

fn setting_usize(hub: &Hub, key: &str, default: usize) -> usize {
    match hub.db().read(|conn| {
        crate::settings::get_in_conn(conn, crate::settings::Scope::Computer, None, key)
    }) {
        Ok(Some(Value::Number(number))) => number.as_u64().map(|v| v as usize).unwrap_or(default),
        _ => default,
    }
}

/// Post an evidence record (no artifact), then advance the task to
/// `evidence_posted` and run the Phase 3 validation pipeline.
pub fn post_evidence(
    hub: &Hub,
    task_id: TaskId,
    actor: &Actor,
    fencing_token: i64,
    kind: EvidenceKind,
    payload: Value,
) -> HubResult<Evidence> {
    post_evidence_with_artifact(hub, task_id, actor, fencing_token, kind, payload, None)
}

/// Post evidence with an optional vault artifact upload.
///
/// The fencing token is checked before anything is written, so a zombie agent
/// cannot leave evidence or a vault blob behind.
#[allow(clippy::too_many_arguments)]
pub fn post_evidence_with_artifact(
    hub: &Hub,
    task_id: TaskId,
    actor: &Actor,
    fencing_token: i64,
    kind: EvidenceKind,
    mut payload: Value,
    artifact: Option<EvidenceArtifactInput>,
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

    // Store the artifact in the encrypted vault before the DB transaction
    // (idempotent, content-addressed; a crash leaves an orphan blob, never a
    // dangling artifact row).
    let stored_artifact = if let Some(artifact) = &artifact {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(artifact.data_base64.trim())
            .map_err(|_| HubError::InvalidInput {
                field: Some("artifact".into()),
                message: "artifact data is not valid base64".into(),
            })?;
        let kind_default = match kind {
            EvidenceKind::Screenshot => 5 * 1024 * 1024,
            EvidenceKind::LogOutput => 256 * 1024,
            _ => 5 * 1024 * 1024,
        };
        let max = setting_usize(hub, "evidence.max_artifact_bytes", kind_default).min(kind_default);
        if bytes.len() > max {
            return Err(HubError::InvalidInput {
                field: Some("artifact".into()),
                message: format!(
                    "artifact is {} bytes; the limit for {} is {max}",
                    bytes.len(),
                    kind.as_str()
                ),
            });
        }
        if bytes.is_empty() {
            return Err(HubError::InvalidInput {
                field: Some("artifact".into()),
                message: "artifact is empty".into(),
            });
        }
        let stored = vault::put(hub, &bytes)?;
        Some((stored, artifact.mime.clone(), artifact.filename.clone()))
    } else {
        None
    };

    if let Some((stored, mime, filename)) = &stored_artifact {
        let object = payload
            .as_object_mut()
            .ok_or_else(|| HubError::InvalidInput {
                field: Some("payload".into()),
                message: "payload must be a JSON object when uploading an artifact".into(),
            })?;
        object.insert(
            "artifact".into(),
            json!({
                "sha256": stored.sha256,
                "size_bytes": stored.size_bytes,
                "mime": mime,
                "filename": filename,
            }),
        );
    }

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
    let evidence_id = EvidenceId::new();

    let (evidence, artifact_record) = hub.db().write(|tx| {
        let attempt_id = tx
            .query_row(
                "SELECT id FROM task_attempts WHERE task_id = ?1 AND ended_at IS NULL
                 ORDER BY attempt_no DESC LIMIT 1",
                [task_id.to_string()],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        tx.execute(
            "INSERT INTO evidence
                (id, task_id, attempt_id, agent_id, kind, payload_json, checksum_sha256, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                evidence_id.to_string(),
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
                .payload(json!({
                    "kind": kind.as_str(),
                    "checksum": checksum,
                    "evidenceId": evidence_id.to_string(),
                })),
        )?;
        let artifact_record = if let Some((stored, mime, filename)) = &stored_artifact {
            let record = vault::insert_artifact_in_tx(
                tx,
                Some(&evidence_id.to_string()),
                task_id,
                kind.as_str(),
                stored,
                mime,
                filename.as_deref(),
                now,
            )?;
            audit::append(
                tx,
                AuditEntry::new(
                    now,
                    actor.kind.audit_type(),
                    "evidence.artifact_stored",
                    "artifact",
                )
                .entity_id(record.id.to_string())
                .payload(json!({
                    "taskId": task_id.to_string(),
                    "sha256": record.sha256,
                    "size": record.size_bytes,
                    "mime": record.mime,
                })),
            )?;
            Some(record)
        } else {
            None
        };
        Ok((
            Evidence {
                id: evidence_id,
                task_id,
                attempt_id: attempt_id.and_then(|raw: String| raw.parse().ok()),
                agent_id: actor.id_str().map(str::to_string),
                kind,
                payload_json,
                checksum_sha256: checksum.clone(),
                created_at: now,
            },
            artifact_record,
        ))
    })?;

    hub.events().publish(crate::events::HubEvent::new(
        now,
        "evidence.posted",
        crate::events::EntityRef::new("task", task_id.to_string()),
        json!({
            "taskId": task_id.to_string(),
            "evidenceId": evidence.id.to_string(),
            "kind": kind.as_str(),
            "checksum": evidence.checksum_sha256,
            "artifactId": artifact_record.map(|a| a.id.to_string()),
        }),
    ));

    hub.apply_event(
        task_id,
        TaskEvent::PostEvidence,
        actor,
        EventInput {
            fencing_token: Some(fencing_token),
            ..Default::default()
        },
    )?;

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

/// Structural presence check kept as a trait for Phase 3 per-kind validators.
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
        let mut missing: Vec<EvidenceKind> = Vec::new();
        for requirement in required {
            if !present.contains(&requirement.kind) && !missing.contains(&requirement.kind) {
                missing.push(requirement.kind);
            }
        }
        if missing.is_empty() {
            Ok(())
        } else {
            Err(EvidenceValidationError { missing })
        }
    }
}

/// Redact secret-looking values before showing an evidence payload.
pub fn redacted_payload_json(evidence: &Evidence) -> String {
    match serde_json::from_str::<Value>(&evidence.payload_json) {
        Ok(value) => serde_json::to_string(&crate::hooks::secrets::redact_json(&value))
            .unwrap_or_else(|_| evidence.payload_json.clone()),
        Err(_) => crate::hooks::secrets::redact(&evidence.payload_json),
    }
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
