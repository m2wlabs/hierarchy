//! Projects: a governed codebase inside a workspace.

use std::path::PathBuf;
use std::str::FromStr;

use rusqlite::{OptionalExtension, Row, params};
use serde_json::json;

use crate::Hub;
use crate::audit::{self, ActorType, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::git;
use crate::ids::{PlanVersionId, ProjectId, WorkspaceId};
use crate::workspace;

pub const MAX_NAME_LEN: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectStatus {
    Draft,
    Active,
    Paused,
    Completed,
    Archived,
}

impl ProjectStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ProjectStatus::Draft => "draft",
            ProjectStatus::Active => "active",
            ProjectStatus::Paused => "paused",
            ProjectStatus::Completed => "completed",
            ProjectStatus::Archived => "archived",
        }
    }
}

impl FromStr for ProjectStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "draft" => Ok(ProjectStatus::Draft),
            "active" => Ok(ProjectStatus::Active),
            "paused" => Ok(ProjectStatus::Paused),
            "completed" => Ok(ProjectStatus::Completed),
            "archived" => Ok(ProjectStatus::Archived),
            other => Err(format!("unknown project status '{other}'")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: ProjectId,
    pub workspace_id: WorkspaceId,
    pub name: String,
    pub slug: String,
    pub repo_path: Option<String>,
    pub base_branch: Option<String>,
    pub status: ProjectStatus,
    pub current_plan_version_id: Option<PlanVersionId>,
    pub integration_branch: Option<String>,
    pub paused_reason: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewProject {
    pub workspace_id: WorkspaceId,
    pub name: String,
    pub repo_path: String,
    pub base_branch: Option<String>,
}

const COLUMNS: &str = "id, workspace_id, name, slug, repo_path, base_branch, status, \
     current_plan_version_id, integration_branch, paused_reason, created_at, updated_at";

/// Create a project bound to an existing git repository.
pub fn create(hub: &Hub, input: NewProject) -> HubResult<Project> {
    let name = input.name.trim().to_string();
    if name.is_empty() || name.chars().count() > MAX_NAME_LEN {
        return Err(HubError::InvalidInput {
            field: Some("name".into()),
            message: format!("project name must be 1-{MAX_NAME_LEN} characters"),
        });
    }

    let repo = PathBuf::from(input.repo_path.trim().trim_matches('"').trim());
    if !repo.is_dir() {
        return Err(HubError::InvalidInput {
            field: Some("repo_path".into()),
            message: format!("not a directory: {}", repo.display()),
        });
    }
    let toplevel = git::toplevel(&repo)?;

    let explicit_branch = input
        .base_branch
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty());
    let base_branch = match explicit_branch {
        Some(branch) => {
            if !git::rev_exists(&toplevel, &branch)? {
                return Err(HubError::InvalidInput {
                    field: Some("base_branch".into()),
                    message: format!("branch '{branch}' does not resolve to a commit"),
                });
            }
            branch
        }
        None => match git::current_branch(&toplevel) {
            Ok(branch) if !branch.is_empty() => branch,
            _ => "HEAD".to_string(),
        },
    };

    let slug = slugify(&name);
    let now = hub.clock().now_ms();
    let repo_path = toplevel.to_string_lossy().into_owned();

    let project = hub.db().write(|tx| {
        if workspace::repo::get(tx, input.workspace_id)?.is_none() {
            return Err(HubError::WorkspaceNotFound {
                id: input.workspace_id.to_string(),
            });
        }
        let taken: i64 = tx.query_row(
            "SELECT count(*) FROM projects WHERE workspace_id = ?1 AND slug = ?2",
            params![input.workspace_id.to_string(), slug],
            |row| row.get(0),
        )?;
        if taken > 0 {
            return Err(HubError::ProjectSlugTaken { slug: slug.clone() });
        }

        let project = Project {
            id: ProjectId::new(),
            workspace_id: input.workspace_id,
            name,
            slug,
            repo_path: Some(repo_path),
            base_branch: Some(base_branch),
            status: ProjectStatus::Active,
            current_plan_version_id: None,
            integration_branch: None,
            paused_reason: None,
            created_at: now,
            updated_at: now,
        };
        tx.execute(
            "INSERT INTO projects
                (id, workspace_id, name, slug, repo_path, base_branch, status,
                 current_plan_version_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?8)",
            params![
                project.id.to_string(),
                project.workspace_id.to_string(),
                project.name,
                project.slug,
                project.repo_path,
                project.base_branch,
                project.status.as_str(),
                project.created_at,
            ],
        )?;

        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "project.created", "project")
                .entity_id(project.id.to_string())
                .workspace(project.workspace_id)
                .project(project.id)
                .payload(json!({
                    "name": project.name,
                    "repoPath": project.repo_path,
                    "baseBranch": project.base_branch,
                })),
        )?;
        Ok(project)
    })?;

    hub.events().publish(
        HubEvent::new(
            now,
            "project.created",
            EntityRef::new("project", project.id.to_string()),
            json!({ "name": project.name }),
        )
        .workspace(project.workspace_id.to_string())
        .project(project.id.to_string()),
    );
    Ok(project)
}

pub fn get(hub: &Hub, id: ProjectId) -> HubResult<Project> {
    hub.db()
        .read(|conn| {
            let sql = format!("SELECT {COLUMNS} FROM projects WHERE id = ?1");
            Ok(conn
                .query_row(&sql, [id.to_string()], project_from_row)
                .optional()?)
        })?
        .ok_or_else(|| HubError::ProjectNotFound { id: id.to_string() })
}

pub fn list(hub: &Hub, workspace_id: WorkspaceId) -> HubResult<Vec<Project>> {
    hub.db().read(|conn| {
        let sql = format!(
            "SELECT {COLUMNS} FROM projects WHERE workspace_id = ?1 AND status != 'archived' ORDER BY created_at, id"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map([workspace_id.to_string()], project_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
}

/// Human-only: delete a project from the workspace. If the project has
/// append-only history (usage events, plans, or locked graph snapshots),
/// remove its conversations and archive the project row while freeing its slug
/// so audit & ledger integrity remain intact.
pub fn delete(hub: &Hub, project_id: ProjectId, actor: &crate::actor::Actor) -> HubResult<()> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "delete project".into(),
            actor: actor.kind.as_str().into(),
        });
    }
    let existing = get(hub, project_id)?;
    let pid = project_id.to_string();
    let now = hub.clock().now_ms();

    let mode = hub.db().write(|tx| {
        let usage_count: i64 = tx.query_row(
            "SELECT count(*) FROM usage_events WHERE project_id = ?1",
            [&pid],
            |row| row.get(0),
        )?;
        let plan_count: i64 = tx.query_row(
            "SELECT count(*) FROM plan_versions WHERE project_id = ?1",
            [&pid],
            |row| row.get(0),
        )?;
        let snap_count: i64 = tx.query_row(
            "SELECT count(*) FROM graph_snapshots WHERE project_id = ?1",
            [&pid],
            |row| row.get(0),
        )?;

        tx.execute("DELETE FROM conversations WHERE project_id = ?1", [&pid])?;

        let mode = if usage_count == 0 && plan_count == 0 && snap_count == 0 {
            tx.execute(
                "DELETE FROM graph_drift_violations WHERE project_id = ?1",
                [&pid],
            )?;
            tx.execute(
                "DELETE FROM graph_change_orders WHERE project_id = ?1",
                [&pid],
            )?;
            tx.execute("DELETE FROM graph_edges WHERE project_id = ?1", [&pid])?;
            tx.execute(
                "UPDATE graph_nodes SET parent_id = NULL, blueprint_node_id = NULL WHERE project_id = ?1",
                [&pid],
            )?;
            tx.execute("DELETE FROM graph_nodes WHERE project_id = ?1", [&pid])?;
            tx.execute("DELETE FROM memory_entries WHERE project_id = ?1", [&pid])?;
            tx.execute("DELETE FROM projects WHERE id = ?1", [&pid])?;
            "hard_deleted"
        } else {
            let short_id = pid.chars().take(8).collect::<String>();
            let archived_slug = format!("{}-archived-{short_id}", existing.slug);
            tx.execute(
                "UPDATE projects SET status = 'archived', slug = ?2, updated_at = ?3 WHERE id = ?1",
                params![&pid, archived_slug, now],
            )?;
            "archived"
        };

        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "project.deleted", "project")
                .entity_id(pid.clone())
                .workspace(existing.workspace_id)
                .project(project_id)
                .payload(json!({
                    "name": existing.name,
                    "repoPath": existing.repo_path,
                    "mode": mode,
                })),
        )?;
        Ok(mode)
    })?;

    hub.events().publish(
        HubEvent::new(
            now,
            "project.deleted",
            EntityRef::new("project", pid),
            json!({ "name": existing.name, "mode": mode }),
        )
        .workspace(existing.workspace_id.to_string())
        .project(project_id.to_string()),
    );
    Ok(())
}

fn project_from_row(row: &Row<'_>) -> rusqlite::Result<Project> {
    let status_raw: String = row.get(6)?;
    let status = status_raw.parse().map_err(|err: String| {
        rusqlite::Error::FromSqlConversionFailure(
            6,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
        )
    })?;
    Ok(Project {
        id: row.get::<_, String>(0)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?,
        workspace_id: row.get::<_, String>(1)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(err))
        })?,
        name: row.get(2)?,
        slug: row.get(3)?,
        repo_path: row.get(4)?,
        base_branch: row.get(5)?,
        status,
        current_plan_version_id: row
            .get::<_, Option<String>>(7)?
            .map(|raw| raw.parse())
            .transpose()
            .map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    7,
                    rusqlite::types::Type::Text,
                    Box::new(err),
                )
            })?,
        integration_branch: row.get(8)?,
        paused_reason: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

/// Lowercase ASCII slug: runs of non-alphanumerics collapse to one dash.
fn slugify(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        "project".to_string()
    } else {
        slug
    }
}

/// Human-only: pause a project and block every task that is still working.
pub fn pause(
    hub: &Hub,
    project_id: ProjectId,
    reason: Option<&str>,
    actor: &crate::actor::Actor,
) -> HubResult<Project> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "pause project".into(),
            actor: actor.kind.as_str().into(),
        });
    }
    let now = hub.clock().now_ms();
    let reason_text = reason
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("paused_by_human");
    hub.db().write(|tx| {
        let changed = tx.execute(
            "UPDATE projects SET status = 'paused', paused_reason = ?2, updated_at = ?3
             WHERE id = ?1 AND status != 'paused'",
            params![project_id.to_string(), reason_text, now],
        )?;
        if changed == 0 {
            return Err(HubError::InvalidInput {
                field: Some("project_id".into()),
                message: "project is already paused or missing".into(),
            });
        }
        audit::append(
            tx,
            AuditEntry::new(now, ActorType::Human, "project.paused", "project")
                .entity_id(project_id.to_string())
                .project(project_id)
                .payload(json!({ "reason": reason_text })),
        )?;
        Ok(())
    })?;
    let tasks = hub
        .db()
        .read(|conn| crate::task::repo::list_by_project(conn, project_id))?;
    for task in tasks {
        if !matches!(
            task.state,
            crate::state::TaskState::Approved | crate::state::TaskState::Blocked
        ) && let Err(err) = hub.apply_event(
            task.id,
            crate::state::TaskEvent::ProjectPause,
            &crate::actor::Actor::system(),
            crate::state::EventInput {
                reason: Some(reason_text.to_string()),
                ..Default::default()
            },
        ) {
            tracing::warn!(task = %task.id, error = %err, "could not pause task");
        }
    }
    hub.events().publish(crate::events::HubEvent::new(
        now,
        "project.paused",
        crate::events::EntityRef::new("project", project_id.to_string()),
        json!({ "reason": reason_text }),
    ));
    get(hub, project_id)
}

/// Read the explicitly registered loopback dev ports allowed for browser testing
/// on a project (`projects.dev_ports_json`).
pub fn get_dev_ports(hub: &Hub, project_id: ProjectId) -> HubResult<Vec<u16>> {
    let raw: Option<String> = hub.db().read(|conn| {
        Ok(conn
            .query_row(
                "SELECT dev_ports_json FROM projects WHERE id = ?1",
                [project_id.to_string()],
                |row| row.get(0),
            )
            .optional()?)
    })?;
    let Some(raw) = raw else {
        return Err(HubError::ProjectNotFound {
            id: project_id.to_string(),
        });
    };
    let mut ports: Vec<u16> = serde_json::from_str(&raw).unwrap_or_default();
    ports.retain(|port| *port > 0);
    ports.sort_unstable();
    ports.dedup();
    Ok(ports)
}

/// Human-only: register loopback dev ports allowed for browser testing on a project.
pub fn set_dev_ports(
    hub: &Hub,
    project_id: ProjectId,
    ports: Vec<u16>,
    actor: &crate::actor::Actor,
) -> HubResult<Vec<u16>> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "set project dev ports".into(),
            actor: actor.kind.as_str().into(),
        });
    }
    let mut cleaned: Vec<u16> = ports.into_iter().filter(|p| *p > 0).collect();
    cleaned.sort_unstable();
    cleaned.dedup();
    if cleaned.len() > 32 {
        return Err(HubError::InvalidInput {
            field: Some("ports".into()),
            message: "at most 32 dev ports may be registered per project".into(),
        });
    }
    let serialized = serde_json::to_string(&cleaned)
        .map_err(|err| HubError::internal(format!("cannot serialize dev ports: {err}")))?;
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        let updated = tx.execute(
            "UPDATE projects SET dev_ports_json = ?2, updated_at = ?3 WHERE id = ?1",
            params![project_id.to_string(), serialized, now],
        )?;
        if updated == 0 {
            return Err(HubError::ProjectNotFound {
                id: project_id.to_string(),
            });
        }
        audit::append(
            tx,
            AuditEntry::new(
                now,
                ActorType::Human,
                "project.dev_ports_updated",
                "project",
            )
            .entity_id(project_id.to_string())
            .project(project_id)
            .payload(json!({ "devPorts": cleaned })),
        )?;
        Ok(())
    })?;
    Ok(cleaned)
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use super::*;
    use crate::clock::FakeClock;
    use crate::db::Db;
    use crate::security::{MemoryStore, Secret};

    fn test_hub() -> Hub {
        let db = Db::open_in_memory(&Secret::new([4u8; 32])).unwrap();
        db.migrate(0).unwrap();
        Hub::new(
            db,
            Arc::new(FakeClock::new(1_000)),
            Box::new(MemoryStore::new()),
            std::env::temp_dir(),
        )
    }

    fn create_workspace(hub: &Hub) -> WorkspaceId {
        workspace::create(
            hub,
            workspace::CreateWorkspace {
                name: "ws".into(),
                ..Default::default()
            },
        )
        .unwrap()
        .id
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn init_repo(dir: &Path) {
        git(dir, &["init", "-q", "-b", "main"]);
        git(
            dir,
            &[
                "-c",
                "user.email=test@example.com",
                "-c",
                "user.name=Test",
                "commit",
                "--allow-empty",
                "-m",
                "init",
            ],
        );
    }

    #[test]
    fn creates_a_project_against_a_git_repo() {
        let hub = test_hub();
        let workspace_id = create_workspace(&hub);
        let repo = tempfile::tempdir().unwrap();
        init_repo(repo.path());

        let project = create(
            &hub,
            NewProject {
                workspace_id,
                name: "My Project".into(),
                repo_path: repo.path().to_string_lossy().into_owned(),
                base_branch: None,
            },
        )
        .unwrap();

        assert_eq!(project.status, ProjectStatus::Active);
        assert_eq!(project.slug, "my-project");
        assert_eq!(project.base_branch.as_deref(), Some("main"));
        let stored = PathBuf::from(project.repo_path.clone().unwrap());
        assert_eq!(
            std::fs::canonicalize(stored).unwrap(),
            std::fs::canonicalize(repo.path()).unwrap()
        );

        assert_eq!(get(&hub, project.id).unwrap(), project);
        assert_eq!(list(&hub, workspace_id).unwrap().len(), 1);
    }

    #[test]
    fn rejects_non_git_directories() {
        let hub = test_hub();
        let workspace_id = create_workspace(&hub);
        let dir = tempfile::tempdir().unwrap();

        let err = create(
            &hub,
            NewProject {
                workspace_id,
                name: "P".into(),
                repo_path: dir.path().to_string_lossy().into_owned(),
                base_branch: None,
            },
        )
        .unwrap_err();
        assert_eq!(err.code(), crate::error::codes::GIT_NOT_A_REPO);
    }

    #[test]
    fn rejects_unknown_base_branch() {
        let hub = test_hub();
        let workspace_id = create_workspace(&hub);
        let repo = tempfile::tempdir().unwrap();
        init_repo(repo.path());

        let err = create(
            &hub,
            NewProject {
                workspace_id,
                name: "P".into(),
                repo_path: repo.path().to_string_lossy().into_owned(),
                base_branch: Some("does-not-exist".into()),
            },
        )
        .unwrap_err();
        assert_eq!(err.code(), crate::error::codes::INVALID_INPUT);
    }

    #[test]
    fn accepts_an_explicit_base_branch() {
        let hub = test_hub();
        let workspace_id = create_workspace(&hub);
        let repo = tempfile::tempdir().unwrap();
        init_repo(repo.path());
        git(repo.path(), &["branch", "develop"]);

        let project = create(
            &hub,
            NewProject {
                workspace_id,
                name: "P".into(),
                repo_path: repo.path().to_string_lossy().into_owned(),
                base_branch: Some("develop".into()),
            },
        )
        .unwrap();
        assert_eq!(project.base_branch.as_deref(), Some("develop"));
    }

    #[test]
    fn rejects_duplicate_slugs_in_a_workspace() {
        let hub = test_hub();
        let workspace_id = create_workspace(&hub);
        let repo = tempfile::tempdir().unwrap();
        init_repo(repo.path());
        let input = || NewProject {
            workspace_id,
            name: "Same Name".into(),
            repo_path: repo.path().to_string_lossy().into_owned(),
            base_branch: None,
        };
        create(&hub, input()).unwrap();
        let err = create(&hub, input()).unwrap_err();
        assert_eq!(err.code(), crate::error::codes::PROJECT_SLUG_TAKEN);
    }

    #[test]
    fn creation_is_audited() {
        let hub = test_hub();
        let workspace_id = create_workspace(&hub);
        let repo = tempfile::tempdir().unwrap();
        init_repo(repo.path());
        let project = create(
            &hub,
            NewProject {
                workspace_id,
                name: "P".into(),
                repo_path: repo.path().to_string_lossy().into_owned(),
                base_branch: None,
            },
        )
        .unwrap();

        hub.db()
            .read(|conn| {
                let (action, entity): (String, String) = conn.query_row(
                    "SELECT action, entity_id FROM audit_log ORDER BY seq DESC LIMIT 1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                assert_eq!(action, "project.created");
                assert_eq!(entity, project.id.to_string());
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn accepts_quoted_path_and_unborn_repo_without_explicit_branch() {
        let hub = test_hub();
        let workspace_id = create_workspace(&hub);
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-q", "-b", "main"]);

        let quoted = format!("\"{}\"", repo.path().to_string_lossy());
        let project = create(
            &hub,
            NewProject {
                workspace_id,
                name: "Unborn Repo".into(),
                repo_path: quoted,
                base_branch: None,
            },
        )
        .unwrap();
        assert_eq!(project.base_branch.as_deref(), Some("main"));
    }

    #[test]
    fn deletes_fresh_project_and_archives_project_with_usage_events() {
        let hub = test_hub();
        let workspace_id = create_workspace(&hub);
        let repo = tempfile::tempdir().unwrap();
        init_repo(repo.path());

        let first = create(
            &hub,
            NewProject {
                workspace_id,
                name: "Disposable".into(),
                repo_path: repo.path().to_string_lossy().into_owned(),
                base_branch: None,
            },
        )
        .unwrap();
        delete(&hub, first.id, &crate::actor::Actor::human()).unwrap();
        assert!(list(&hub, workspace_id).unwrap().is_empty());
        assert!(get(&hub, first.id).is_err());

        // Project with immutable usage_events archives cleanly and frees its slug.
        let second = create(
            &hub,
            NewProject {
                workspace_id,
                name: "Disposable".into(),
                repo_path: repo.path().to_string_lossy().into_owned(),
                base_branch: None,
            },
        )
        .unwrap();
        hub.db()
            .write(|tx| {
                tx.execute(
                    "INSERT INTO usage_events
                        (id, project_id, provider, model, input_tokens, output_tokens, cached_tokens, cost_micro_usd, source, created_at)
                     VALUES ('u1', ?1, 'subq', 'subq-savant-1.4', 10, 5, 0, 0, 'chat', 1000)",
                    [second.id.to_string()],
                )?;
                Ok(())
            })
            .unwrap();
        delete(&hub, second.id, &crate::actor::Actor::human()).unwrap();
        assert!(list(&hub, workspace_id).unwrap().is_empty());

        // Slug is freed for recreation.
        let recreated = create(
            &hub,
            NewProject {
                workspace_id,
                name: "Disposable".into(),
                repo_path: repo.path().to_string_lossy().into_owned(),
                base_branch: None,
            },
        )
        .unwrap();
        assert_eq!(list(&hub, workspace_id).unwrap().len(), 1);
        assert_eq!(recreated.slug, "disposable");
    }

    #[test]
    fn slugify_collapses_and_trims() {
        assert_eq!(slugify("  Hello, World!  "), "hello-world");
        assert_eq!(slugify("a__b--c"), "a-b-c");
        assert_eq!(slugify("!!!"), "project");
        assert_eq!(slugify("Ünïcode 42"), "n-code-42");
    }
}
