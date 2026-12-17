//! Audit log commands (read-only: the log is append-only).

use hierarchy_hub::Hub;
use hierarchy_hub::audit::{self, AuditFilter, AuditRange, Page};
use hierarchy_hub::error::HubError;
use hierarchy_hub::ids::{ProjectId, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use tauri::State;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct AuditRecordDto {
    pub seq: i64,
    pub id: String,
    pub ts: i64,
    pub actor_type: String,
    pub actor_id: Option<String>,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<String>,
    pub workspace_id: Option<String>,
    pub project_id: Option<String>,
    pub payload: Value,
    pub prev_hash: String,
    pub hash: String,
}

impl From<audit::AuditRecord> for AuditRecordDto {
    fn from(record: audit::AuditRecord) -> Self {
        Self {
            seq: record.seq,
            id: record.id.to_string(),
            ts: record.ts,
            actor_type: record.actor_type.as_str().to_string(),
            actor_id: record.actor_id,
            action: record.action,
            entity_type: record.entity_type,
            entity_id: record.entity_id,
            workspace_id: record.workspace_id.map(|id| id.to_string()),
            project_id: record.project_id.map(|id| id.to_string()),
            payload: record.payload,
            prev_hash: record.prev_hash,
            hash: record.hash,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
pub struct AuditFilterDto {
    pub workspace_id: Option<String>,
    pub project_id: Option<String>,
    pub entity_type: Option<String>,
    pub entity_id: Option<String>,
    pub action: Option<String>,
    pub actor_type: Option<String>,
    pub after_seq: Option<i64>,
    pub before_seq: Option<i64>,
}

impl AuditFilterDto {
    fn into_filter(self) -> Result<AuditFilter, HubError> {
        Ok(AuditFilter {
            workspace_id: self.workspace_id.map(parse_workspace_id).transpose()?,
            project_id: self.project_id.map(parse_project_id).transpose()?,
            entity_type: self.entity_type,
            entity_id: self.entity_id,
            action: self.action,
            actor_type: self.actor_type.map(parse_actor_type).transpose()?,
            after_seq: self.after_seq,
            before_seq: self.before_seq,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct AuditPageDto {
    pub records: Vec<AuditRecordDto>,
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct VerifyReportDto {
    pub ok: bool,
    pub checked: i64,
    pub first_bad_seq: Option<i64>,
}

impl From<audit::VerifyReport> for VerifyReportDto {
    fn from(report: audit::VerifyReport) -> Self {
        Self {
            ok: report.ok,
            checked: report.checked,
            first_bad_seq: report.first_bad_seq,
        }
    }
}

#[tauri::command]
pub async fn audit_list(
    state: State<'_, Arc<Hub>>,
    filter: Option<AuditFilterDto>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<AuditPageDto, HubError> {
    let filter = filter.unwrap_or_default().into_filter()?;
    let page = Page {
        limit: limit.unwrap_or(100),
        offset: offset.unwrap_or(0),
    };
    super::hub_blocking(&state, move |hub| {
        let (records, total) = hub.db().read(|conn| {
            let records = audit::list(conn, &filter, page)?;
            let total = audit::count(conn, &filter)?;
            Ok((records, total))
        })?;
        Ok(AuditPageDto {
            records: records.into_iter().map(Into::into).collect(),
            total,
        })
    })
    .await
}

#[tauri::command]
pub async fn audit_verify(
    state: State<'_, Arc<Hub>>,
    from_seq: Option<i64>,
    to_seq: Option<i64>,
) -> Result<VerifyReportDto, HubError> {
    let range = AuditRange { from_seq, to_seq };
    super::hub_blocking(&state, move |hub| {
        let report = hub.db().read(|conn| audit::verify_chain(conn, range))?;
        Ok(report.into())
    })
    .await
}

fn parse_workspace_id(raw: String) -> Result<WorkspaceId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("workspaceId".into()),
        message: "not a valid workspace id".into(),
    })
}

fn parse_project_id(raw: String) -> Result<ProjectId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("projectId".into()),
        message: "not a valid project id".into(),
    })
}

fn parse_actor_type(raw: String) -> Result<audit::ActorType, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("actorType".into()),
        message: "actorType must be human, agent, system or policy".into(),
    })
}
