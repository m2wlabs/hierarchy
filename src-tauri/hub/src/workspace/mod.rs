//! Workspaces: the top-level container for projects.

pub mod repo;
pub mod service;

use std::str::FromStr;

pub use service::{CreateWorkspace, archive, create, get, list, open, recent, rename, unarchive};

/// A local workspace row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub id: crate::ids::WorkspaceId,
    pub name: String,
    pub description: Option<String>,
    pub root_path: Option<String>,
    pub status: WorkspaceStatus,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_opened_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceStatus {
    Active,
    Archived,
}

impl WorkspaceStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            WorkspaceStatus::Active => "active",
            WorkspaceStatus::Archived => "archived",
        }
    }
}

impl FromStr for WorkspaceStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "active" => Ok(WorkspaceStatus::Active),
            "archived" => Ok(WorkspaceStatus::Archived),
            other => Err(format!("unknown workspace status '{other}'")),
        }
    }
}
