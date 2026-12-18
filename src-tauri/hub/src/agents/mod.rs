//! Agent registry and bearer tokens.
//!
//! Tokens are shown to the human exactly once. Only a salted SHA-256 digest is
//! stored; the plaintext never reaches the database, the audit log or logs.

use std::str::FromStr;

use rusqlite::{OptionalExtension, Row, params};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::AgentId;
use crate::security::Secret;
use crate::tier::Tier;

pub const TOKEN_PREFIX: &str = "hier_";
const TOKEN_BYTES: usize = 32;
const SALT_BYTES: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub id: AgentId,
    pub name: String,
    pub provider: String,
    pub model: String,
    pub tier: Tier,
    pub declared_capabilities: Vec<String>,
    pub trust_state: TrustState,
    pub status: AgentStatus,
    pub last_seen_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    Active,
    Revoked,
}

impl AgentStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            AgentStatus::Active => "active",
            AgentStatus::Revoked => "revoked",
        }
    }
}

impl FromStr for AgentStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "active" => Ok(AgentStatus::Active),
            "revoked" => Ok(AgentStatus::Revoked),
            other => Err(format!("unknown agent status '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustState {
    Unverified,
    Verified,
    Restricted,
    Revoked,
}

impl TrustState {
    pub fn as_str(self) -> &'static str {
        match self {
            TrustState::Unverified => "unverified",
            TrustState::Verified => "verified",
            TrustState::Restricted => "restricted",
            TrustState::Revoked => "revoked",
        }
    }
}

impl FromStr for TrustState {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "unverified" => Ok(TrustState::Unverified),
            "verified" => Ok(TrustState::Verified),
            "restricted" => Ok(TrustState::Restricted),
            "revoked" => Ok(TrustState::Revoked),
            other => Err(format!("unknown trust state '{other}'")),
        }
    }
}

/// Registration input for a new agent.
#[derive(Debug, Clone)]
pub struct NewAgent {
    pub name: String,
    pub provider: String,
    pub model: String,
    pub tier: Tier,
    pub declared_capabilities: Vec<String>,
}

/// The plaintext token is returned once. It is `Secret`, so it formats as `***`.
#[derive(Debug)]
pub struct IssuedToken {
    pub agent: Agent,
    pub token: Secret<String>,
}

const COLUMNS: &str = "id, name, provider, model, tier, declared_capabilities_json, \
     trust_state, status, last_seen_at, created_at";

/// Register an agent and issue its bearer token (human-only action).
pub fn issue_token(hub: &Hub, input: NewAgent) -> HubResult<IssuedToken> {
    let name = input.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(HubError::InvalidInput {
            field: Some("name".into()),
            message: "agent name must be 1-80 characters".into(),
        });
    }
    for capability in &input.declared_capabilities {
        if capability.trim().is_empty() {
            return Err(HubError::InvalidInput {
                field: Some("declared_capabilities".into()),
                message: "capability names must not be empty".into(),
            });
        }
    }

    let token = generate_token()?;
    let token_hash = hash_token(token.expose_secret());
    let now = hub.clock().now_ms();
    let id = AgentId::new();

    let agent = hub.db().write(|tx| {
        let taken: i64 = tx.query_row(
            "SELECT count(*) FROM agents WHERE name = ?1 COLLATE NOCASE",
            [&name],
            |row| row.get(0),
        )?;
        if taken > 0 {
            return Err(HubError::AgentNameTaken { name: name.clone() });
        }

        tx.execute(
            "INSERT INTO agents
                (id, name, provider, model, tier, declared_capabilities_json, trust_state,
                 token_hash, status, last_seen_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'unverified', ?7, 'active', NULL, ?8)",
            params![
                id.to_string(),
                name,
                input.provider.trim(),
                input.model.trim(),
                input.tier.as_str(),
                serde_json::to_string(&input.declared_capabilities)
                    .map_err(|err| HubError::internal(err.to_string()))?,
                token_hash,
                now
            ],
        )?;

        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "agent.token_issued", "agent")
                .entity_id(id.to_string())
                .payload(json!({ "name": name, "tier": input.tier.as_str() })),
        )?;

        get_in_conn(tx, id)?.ok_or_else(|| HubError::AgentNotFound { id: id.to_string() })
    })?;

    hub.events().publish(HubEvent::new(
        now,
        "agent.token_issued",
        EntityRef::new("agent", agent.id.to_string()),
        json!({ "name": agent.name, "tier": agent.tier.as_str() }),
    ));

    Ok(IssuedToken { agent, token })
}

/// Revoke an agent's token and status (human-only action).
pub fn revoke_token(hub: &Hub, id: AgentId) -> HubResult<Agent> {
    let now = hub.clock().now_ms();
    let agent = hub.db().write(|tx| {
        let changed = tx.execute(
            "UPDATE agents SET status = 'revoked', token_hash = NULL, trust_state = 'revoked'
             WHERE id = ?1",
            [id.to_string()],
        )?;
        if changed == 0 {
            return Err(HubError::AgentNotFound { id: id.to_string() });
        }
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "agent.token_revoked", "agent")
                .entity_id(id.to_string()),
        )?;
        get_in_conn(tx, id)?.ok_or_else(|| HubError::AgentNotFound { id: id.to_string() })
    })?;

    hub.events().publish(HubEvent::new(
        now,
        "agent.token_revoked",
        EntityRef::new("agent", id.to_string()),
        json!({}),
    ));
    Ok(agent)
}

/// List agents. Token hashes are never exposed.
pub fn list(hub: &Hub) -> HubResult<Vec<Agent>> {
    hub.db().read(|conn| {
        let sql = format!("SELECT {COLUMNS} FROM agents ORDER BY created_at, id");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map([], agent_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
}

pub fn get(hub: &Hub, id: AgentId) -> HubResult<Agent> {
    hub.db()
        .read(|conn| get_in_conn(conn, id))?
        .ok_or_else(|| HubError::AgentNotFound { id: id.to_string() })
}

/// Exchange a bearer token for an Actor. Unknown/revoked tokens are rejected
/// before any tool runs.
pub fn authenticate(hub: &Hub, token: &str) -> HubResult<Actor> {
    if token.trim().is_empty() {
        return Err(HubError::InvalidToken);
    }
    let now = hub.clock().now_ms();

    let matched: Option<Agent> = hub.db().read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, name, provider, model, tier, declared_capabilities_json, trust_state,
                    status, last_seen_at, created_at, token_hash
             FROM agents WHERE status = 'active' AND token_hash IS NOT NULL",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((agent_from_row(row)?, row.get::<_, String>(10)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .into_iter()
            .find(|(_, stored)| verify_token(token, stored))
            .map(|(agent, _)| agent))
    })?;

    let agent = matched.ok_or(HubError::InvalidToken)?;
    hub.db().write(|tx| {
        tx.execute(
            "UPDATE agents SET last_seen_at = ?2 WHERE id = ?1",
            params![agent.id.to_string(), now],
        )?;
        Ok(())
    })?;

    Ok(Actor::agent(agent.id.to_string(), agent.tier))
}

fn generate_token() -> HubResult<Secret<String>> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes)
        .map_err(|err| HubError::internal(format!("OS CSPRNG failed: {err}")))?;
    Ok(Secret::new(format!("{TOKEN_PREFIX}{}", hex::encode(bytes))))
}

/// Stored form: `sha256$<salt hex>$<digest hex>`.
fn hash_token(token: &str) -> String {
    let mut salt = [0u8; SALT_BYTES];
    // A failure here is catastrophic but practically impossible; use zeros
    // rather than panicking inside a data path.
    let _ = getrandom::fill(&mut salt);
    let digest = digest_with_salt(&salt, token);
    format!("sha256${}${}", hex::encode(salt), hex::encode(digest))
}

fn verify_token(token: &str, stored: &str) -> bool {
    let mut parts = stored.split('$');
    let (Some("sha256"), Some(salt), Some(expected), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let Ok(salt) = hex::decode(salt) else {
        return false;
    };
    let Ok(expected) = hex::decode(expected) else {
        return false;
    };
    constant_time_eq(&digest_with_salt(&salt, token), &expected)
}

fn digest_with_salt(salt: &[u8], token: &str) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(token.as_bytes());
    hasher.finalize().to_vec()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    diff == 0
}

pub(crate) fn get_in_conn(conn: &rusqlite::Connection, id: AgentId) -> HubResult<Option<Agent>> {
    let sql = format!("SELECT {COLUMNS} FROM agents WHERE id = ?1");
    Ok(conn
        .query_row(&sql, [id.to_string()], agent_from_row)
        .optional()?)
}

fn agent_from_row(row: &Row<'_>) -> rusqlite::Result<Agent> {
    Ok(Agent {
        id: row.get::<_, String>(0)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?,
        name: row.get(1)?,
        provider: row.get(2)?,
        model: row.get(3)?,
        tier: parse_text(row.get::<_, String>(4)?, 4)?,
        declared_capabilities: serde_json::from_str(&row.get::<_, String>(5)?).unwrap_or_default(),
        trust_state: parse_text(row.get::<_, String>(6)?, 6)?,
        status: parse_text(row.get::<_, String>(7)?, 7)?,
        last_seen_at: row.get(8)?,
        created_at: row.get(9)?,
    })
}

fn parse_text<T: FromStr<Err = String>>(raw: String, column: usize) -> rusqlite::Result<T> {
    raw.parse().map_err(|err: String| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
        )
    })
}

#[cfg(test)]
mod tests;
