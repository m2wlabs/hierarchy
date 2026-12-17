//! Actors: who is asking the Hub to do something.
//!
//! Phase 2 carries roles but does not enforce RBAC; Phase 8 will, inside
//! [`crate::state::guards::authorize`]. The local human is always `owner`.

use crate::audit::ActorType;
use crate::tier::Tier;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorKind {
    Human,
    Agent,
    System,
}

impl ActorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ActorKind::Human => "human",
            ActorKind::Agent => "agent",
            ActorKind::System => "system",
        }
    }

    pub fn audit_type(self) -> ActorType {
        match self {
            ActorKind::Human => ActorType::Human,
            ActorKind::Agent => ActorType::Agent,
            ActorKind::System => ActorType::System,
        }
    }
}

/// RBAC role names from the vision doc. Carried, enforced in Phase 8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Owner,
    Admin,
    Lead,
    Worker,
    Reviewer,
    Auditor,
    Observer,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Admin => "admin",
            Role::Lead => "lead",
            Role::Worker => "worker",
            Role::Reviewer => "reviewer",
            Role::Auditor => "auditor",
            Role::Observer => "observer",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub kind: ActorKind,
    pub id: Option<String>,
    pub tier: Option<Tier>,
    pub roles: Vec<Role>,
}

impl Actor {
    pub fn human() -> Self {
        Self {
            kind: ActorKind::Human,
            id: Some("local-owner".to_string()),
            tier: None,
            roles: vec![Role::Owner],
        }
    }

    pub fn agent(id: impl Into<String>, tier: Tier) -> Self {
        Self {
            kind: ActorKind::Agent,
            id: Some(id.into()),
            tier: Some(tier),
            roles: vec![Role::Worker],
        }
    }

    pub fn system() -> Self {
        Self {
            kind: ActorKind::System,
            id: Some("hub".to_string()),
            tier: None,
            roles: vec![],
        }
    }

    pub fn is_human(&self) -> bool {
        self.kind == ActorKind::Human
    }

    pub fn is_agent(&self) -> bool {
        self.kind == ActorKind::Agent
    }

    pub fn is_system(&self) -> bool {
        self.kind == ActorKind::System
    }

    pub fn id_str(&self) -> Option<&str> {
        self.id.as_deref()
    }
}
