//! Timed, renewable task leases with fencing tokens.
//!
//! A claim grants a lease. Every agent mutation must present the lease's
//! fencing token, so a zombie agent whose lease expired cannot write after the
//! task was re-claimed by someone else.

pub mod sweeper;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::json;

use crate::error::{HubError, HubResult};
use crate::ids::{AgentId, LeaseId, TaskId};
use crate::settings::{self, Scope};

pub use sweeper::{RecoveryReport, capture_diagnostics, recover, run_sweeper, sweep};

pub const LEASE_MINUTES_KEY: &str = "agents.lease_duration_minutes";
pub const LEASE_MAX_RENEWALS_KEY: &str = "agents.lease_max_renewals";
pub const LEASE_SWEEP_SECONDS_KEY: &str = "agents.lease_sweep_seconds";

pub const DEFAULT_LEASE_MINUTES: i64 = 30;
pub const DEFAULT_MAX_RENEWALS: i64 = 8;
pub const DEFAULT_SWEEP_SECONDS: u64 = 15;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lease {
    pub id: LeaseId,
    pub task_id: TaskId,
    pub agent_id: AgentId,
    pub fencing_token: i64,
    pub acquired_at: i64,
    pub expires_at: i64,
    pub renewals: i64,
    pub released_at: Option<i64>,
    pub release_reason: Option<String>,
}

/// What a claim hands back to the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseGrant {
    pub lease_id: LeaseId,
    pub fencing_token: i64,
    pub expires_at: i64,
}

pub fn lease_duration_ms(conn: &Connection) -> HubResult<i64> {
    let minutes = setting_i64(conn, LEASE_MINUTES_KEY, DEFAULT_LEASE_MINUTES)?.max(1);
    Ok(minutes * 60_000)
}

pub fn max_renewals(conn: &Connection) -> HubResult<i64> {
    Ok(setting_i64(conn, LEASE_MAX_RENEWALS_KEY, DEFAULT_MAX_RENEWALS)?.max(0))
}

/// Background sweep interval from settings (`agents.lease_sweep_seconds`).
pub fn sweep_interval_seconds(conn: &Connection) -> HubResult<u64> {
    Ok(
        setting_i64(conn, LEASE_SWEEP_SECONDS_KEY, DEFAULT_SWEEP_SECONDS as i64)?.clamp(1, 3_600)
            as u64,
    )
}

/// Sweep interval for a Hub, falling back to the default on any error.
pub fn sweep_interval(hub: &crate::Hub) -> u64 {
    hub.db()
        .read(sweep_interval_seconds)
        .unwrap_or(DEFAULT_SWEEP_SECONDS)
}

fn setting_i64(conn: &Connection, key: &str, default: i64) -> HubResult<i64> {
    match settings::get_in_conn(conn, Scope::Computer, None, key)? {
        Some(serde_json::Value::Number(number)) => Ok(number.as_i64().unwrap_or(default)),
        _ => Ok(default),
    }
}

/// Grant a lease to `agent` for a just-claimed task. Call inside the claim tx.
pub fn grant_in_tx(
    tx: &Transaction<'_>,
    task: TaskId,
    agent: AgentId,
    now: i64,
) -> HubResult<LeaseGrant> {
    let fencing_token: i64 = tx.query_row(
        "SELECT coalesce(max(fencing_token), 0) + 1 FROM leases WHERE task_id = ?1",
        [task.to_string()],
        |row| row.get(0),
    )?;
    let expires_at = now + lease_duration_ms(tx)?;
    let lease = Lease {
        id: LeaseId::new(),
        task_id: task,
        agent_id: agent,
        fencing_token,
        acquired_at: now,
        expires_at,
        renewals: 0,
        released_at: None,
        release_reason: None,
    };
    tx.execute(
        "INSERT INTO leases (id, task_id, agent_id, fencing_token, acquired_at, expires_at, renewals)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
        params![
            lease.id.to_string(),
            task.to_string(),
            agent.to_string(),
            fencing_token,
            now,
            expires_at
        ],
    )?;
    Ok(LeaseGrant {
        lease_id: lease.id,
        fencing_token,
        expires_at,
    })
}

/// The active (unreleased) lease of a task.
pub fn active_for_task(conn: &Connection, task: TaskId) -> HubResult<Option<Lease>> {
    Ok(conn
        .query_row(
            "SELECT id, task_id, agent_id, fencing_token, acquired_at, expires_at, renewals,
                    released_at, release_reason
             FROM leases WHERE task_id = ?1 AND released_at IS NULL
             ORDER BY fencing_token DESC LIMIT 1",
            [task.to_string()],
            lease_from_row,
        )
        .optional()?)
}

/// Release the active lease. Idempotent.
pub fn release_in_tx(tx: &Transaction<'_>, task: TaskId, reason: &str, now: i64) -> HubResult<()> {
    tx.execute(
        "UPDATE leases SET released_at = ?2, release_reason = ?3
         WHERE task_id = ?1 AND released_at IS NULL",
        params![task.to_string(), now, reason],
    )?;
    Ok(())
}

/// Extend a lease from now. The fencing token must match the active lease.
pub fn renew(
    hub: &crate::Hub,
    task: TaskId,
    fencing_token: i64,
    actor: &crate::actor::Actor,
) -> HubResult<Lease> {
    let now = hub.clock().now_ms();
    let lease = hub.db().write(|tx| {
        let task_state: String = tx
            .query_row(
                "SELECT state FROM tasks WHERE id = ?1",
                [task.to_string()],
                |row| row.get(0),
            )
            .map_err(|_| HubError::TaskNotFound {
                id: task.to_string(),
            })?;
        if !matches!(task_state.as_str(), "claimed" | "in_progress") {
            return Err(HubError::IllegalTransition {
                task_id: task.to_string(),
                from: task_state,
                event: "renew".into(),
            });
        }

        let mut lease = active_for_task(tx, task)?.ok_or_else(|| HubError::LeaseNotFound {
            task_id: task.to_string(),
        })?;
        if lease.fencing_token != fencing_token
            || actor.id_str() != Some(lease.agent_id.to_string().as_str())
        {
            return Err(HubError::LeaseStale {
                task_id: task.to_string(),
            });
        }
        // An expired lease is stale even before the sweeper reclaims it.
        if lease.expires_at <= now {
            return Err(HubError::LeaseStale {
                task_id: task.to_string(),
            });
        }
        let cap = max_renewals(tx)?;
        if lease.renewals >= cap {
            return Err(HubError::LeaseRenewalLimit {
                task_id: task.to_string(),
            });
        }

        lease.renewals += 1;
        lease.expires_at = now + lease_duration_ms(tx)?;
        tx.execute(
            "UPDATE leases SET renewals = ?2, expires_at = ?3 WHERE id = ?1",
            params![lease.id.to_string(), lease.renewals, lease.expires_at],
        )?;
        // Locks are tied to the active lease and must not expire before it.
        crate::locks::set_expiry_in_tx(tx, task, Some(lease.expires_at))?;
        // Every mutation is audited in the same transaction (D10).
        let project_id = crate::task::repo::project_of_task(tx, task)?.map(|(id, _)| id);
        let mut entry = crate::audit::AuditEntry::new(
            now,
            actor.kind.audit_type(),
            "task.lease_renewed",
            "task",
        )
        .entity_id(task.to_string())
        .payload(json!({
            "fencingToken": lease.fencing_token,
            "expiresAt": lease.expires_at,
            "renewals": lease.renewals,
        }));
        if let Some(project_id) = project_id {
            entry = entry.project(project_id);
        }
        crate::audit::append(tx, entry)?;
        Ok(lease)
    })?;

    hub.events().publish(crate::events::HubEvent::new(
        now,
        "task.lease_renewed",
        crate::events::EntityRef::new("task", task.to_string()),
        serde_json::json!({
            "fencingToken": lease.fencing_token,
            "expiresAt": lease.expires_at,
            "renewals": lease.renewals,
        }),
    ));
    Ok(lease)
}

fn lease_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Lease> {
    Ok(Lease {
        id: parse_uuid(row.get::<_, String>(0)?, 0)?,
        task_id: parse_uuid(row.get::<_, String>(1)?, 1)?,
        agent_id: parse_uuid(row.get::<_, String>(2)?, 2)?,
        fencing_token: row.get(3)?,
        acquired_at: row.get(4)?,
        expires_at: row.get(5)?,
        renewals: row.get(6)?,
        released_at: row.get(7)?,
        release_reason: row.get(8)?,
    })
}

fn parse_uuid<T: std::str::FromStr<Err = uuid::Error>>(
    raw: String,
    column: usize,
) -> rusqlite::Result<T> {
    raw.parse().map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(err),
        )
    })
}
