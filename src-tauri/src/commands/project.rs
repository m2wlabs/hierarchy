//! Project commands.

use hierarchy_hub::Hub;
use hierarchy_hub::actor::Actor;
use hierarchy_hub::cost;
use hierarchy_hub::error::HubError;
use hierarchy_hub::ids::{ProjectId, WorkspaceId};
use hierarchy_hub::project::{self, NewProject, Project};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use tauri::State;
use ts_rs::TS;

const MAX_LISTED_FILES: usize = 600;
const MAX_LIST_DEPTH: usize = 8;
const MAX_READ_BYTES: u64 = 512 * 1024;
const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".next",
    "dist",
    "out",
    ".turbo",
    ".venv",
    "__pycache__",
];

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ProjectFileEntryDto {
    pub rel_path: String,
    pub name: String,
    pub directory: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ProjectFileContentDto {
    pub rel_path: String,
    pub size_bytes: u64,
    pub line_count: usize,
    pub is_binary: bool,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ProjectDto {
    pub id: String,
    pub workspace_id: String,
    pub name: String,
    pub slug: String,
    pub repo_path: Option<String>,
    pub base_branch: Option<String>,
    pub status: String,
    pub current_plan_version_id: Option<String>,
    pub integration_branch: Option<String>,
    pub paused_reason: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<Project> for ProjectDto {
    fn from(project: Project) -> Self {
        Self {
            id: project.id.to_string(),
            workspace_id: project.workspace_id.to_string(),
            name: project.name,
            slug: project.slug,
            repo_path: project.repo_path,
            base_branch: project.base_branch,
            status: project.status.as_str().to_string(),
            current_plan_version_id: project.current_plan_version_id.map(|id| id.to_string()),
            integration_branch: project.integration_branch,
            paused_reason: project.paused_reason,
            created_at: project.created_at,
            updated_at: project.updated_at,
        }
    }
}

#[tauri::command]
pub async fn project_current_branch(
    state: State<'_, Arc<Hub>>,
    repo_path: String,
) -> Result<String, HubError> {
    super::hub_blocking(&state, move |_| {
        let root = hierarchy_hub::git::toplevel(Path::new(&repo_path))?;
        hierarchy_hub::git::current_branch(&root)
    })
    .await
}

#[tauri::command]
pub async fn project_create(
    state: State<'_, Arc<Hub>>,
    workspace_id: String,
    name: String,
    repo_path: String,
    base_branch: Option<String>,
) -> Result<ProjectDto, HubError> {
    let workspace_id: WorkspaceId = workspace_id.parse().map_err(|_| HubError::InvalidInput {
        field: Some("workspaceId".into()),
        message: "not a valid workspace id".into(),
    })?;
    super::hub_blocking(&state, move |hub| {
        let project = project::create(
            hub,
            NewProject {
                workspace_id,
                name,
                repo_path,
                base_branch,
            },
        )?;
        Ok(project.into())
    })
    .await
}

#[tauri::command]
pub async fn project_list(
    state: State<'_, Arc<Hub>>,
    workspace_id: String,
) -> Result<Vec<ProjectDto>, HubError> {
    let workspace_id: WorkspaceId = workspace_id.parse().map_err(|_| HubError::InvalidInput {
        field: Some("workspaceId".into()),
        message: "not a valid workspace id".into(),
    })?;
    super::hub_blocking(&state, move |hub| {
        Ok(project::list(hub, workspace_id)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn project_get(state: State<'_, Arc<Hub>>, id: String) -> Result<ProjectDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        Ok(project::get(hub, parse_project_id(&id)?)?.into())
    })
    .await
}

/// Human-only: delete (or archive when immutable history exists) a project.
#[tauri::command]
pub async fn project_delete(
    state: State<'_, Arc<Hub>>,
    project_id: String,
) -> Result<(), HubError> {
    let pid = parse_project_id(&project_id)?;
    super::hub_blocking(&state, move |hub| {
        project::delete(hub, pid, &Actor::human())
    })
    .await
}

/// Human-only: un-pause a project and resume tasks blocked by the pause.
#[tauri::command]
pub async fn project_resume(
    state: State<'_, Arc<Hub>>,
    project_id: String,
) -> Result<(), HubError> {
    super::hub_blocking(&state, move |hub| {
        cost::project_resume(hub, parse_project_id(&project_id)?, &Actor::human())
    })
    .await
}

/// List files strictly inside the project's configured `repo_path`.
#[tauri::command]
pub async fn project_files_list(
    state: State<'_, Arc<Hub>>,
    project_id: String,
) -> Result<Vec<ProjectFileEntryDto>, HubError> {
    super::hub_blocking(&state, move |hub| {
        let project = project::get(hub, parse_project_id(&project_id)?)?;
        let repo_path = project.repo_path.ok_or_else(|| HubError::InvalidInput {
            field: Some("projectId".into()),
            message: "project has no repository path".into(),
        })?;
        list_repo_files(Path::new(&repo_path))
    })
    .await
}

/// Read a single UTF-8/binary file strictly inside the project's `repo_path`.
#[tauri::command]
pub async fn project_file_read(
    state: State<'_, Arc<Hub>>,
    project_id: String,
    rel_path: String,
) -> Result<ProjectFileContentDto, HubError> {
    super::hub_blocking(&state, move |hub| {
        let project = project::get(hub, parse_project_id(&project_id)?)?;
        let repo_path = project.repo_path.ok_or_else(|| HubError::InvalidInput {
            field: Some("projectId".into()),
            message: "project has no repository path".into(),
        })?;
        read_repo_file(Path::new(&repo_path), &rel_path)
    })
    .await
}

fn list_repo_files(repo_root: &Path) -> Result<Vec<ProjectFileEntryDto>, HubError> {
    let canonical_root =
        std::fs::canonicalize(repo_root).map_err(|err| HubError::InvalidInput {
            field: Some("repoPath".into()),
            message: format!("cannot open repository folder: {err}"),
        })?;
    let mut entries = Vec::new();
    walk_dir(&canonical_root, &canonical_root, 0, &mut entries)?;
    entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(entries)
}

fn walk_dir(
    root: &Path,
    dir: &Path,
    depth: usize,
    out: &mut Vec<ProjectFileEntryDto>,
) -> Result<(), HubError> {
    if depth > MAX_LIST_DEPTH || out.len() >= MAX_LISTED_FILES {
        return Ok(());
    }
    let read_dir = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return Ok(()),
    };
    let mut children: Vec<PathBuf> = read_dir.filter_map(|e| e.ok().map(|v| v.path())).collect();
    children.sort();
    for child in children {
        if out.len() >= MAX_LISTED_FILES {
            break;
        }
        let meta = match std::fs::symlink_metadata(&child) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = match child.file_name().and_then(|n| n.to_str()) {
            Some(n) => n.to_string(),
            None => continue,
        };
        if meta.is_dir() {
            if IGNORED_DIRS.contains(&name.as_str()) {
                continue;
            }
            walk_dir(root, &child, depth + 1, out)?;
        } else if meta.is_file() {
            let Ok(rel) = child.strip_prefix(root) else {
                continue;
            };
            let rel_posix = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let directory = rel
                .parent()
                .map(|p| {
                    p.components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/")
                })
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| ".".to_string());
            out.push(ProjectFileEntryDto {
                rel_path: rel_posix,
                name,
                directory,
                size_bytes: meta.len(),
            });
        }
    }
    Ok(())
}

fn read_repo_file(repo_root: &Path, rel_path: &str) -> Result<ProjectFileContentDto, HubError> {
    let trimmed = rel_path.trim();
    if trimmed.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("relPath".into()),
            message: "file path is required".into(),
        });
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(HubError::InvalidInput {
            field: Some("relPath".into()),
            message: "path must stay inside the project repository".into(),
        });
    }
    let canonical_root =
        std::fs::canonicalize(repo_root).map_err(|err| HubError::InvalidInput {
            field: Some("repoPath".into()),
            message: format!("cannot open repository folder: {err}"),
        })?;
    let target = canonical_root.join(rel);
    let canonical_target =
        std::fs::canonicalize(&target).map_err(|err| HubError::InvalidInput {
            field: Some("relPath".into()),
            message: format!("file not found: {err}"),
        })?;
    if !canonical_target.starts_with(&canonical_root) {
        return Err(HubError::InvalidInput {
            field: Some("relPath".into()),
            message: "path escapes the project repository boundary".into(),
        });
    }
    let meta = std::fs::metadata(&canonical_target).map_err(|err| HubError::InvalidInput {
        field: Some("relPath".into()),
        message: format!("cannot inspect file: {err}"),
    })?;
    if !meta.is_file() {
        return Err(HubError::InvalidInput {
            field: Some("relPath".into()),
            message: "target is not a regular file".into(),
        });
    }
    if meta.len() > MAX_READ_BYTES {
        return Err(HubError::InvalidInput {
            field: Some("relPath".into()),
            message: format!(
                "file exceeds the {} KiB preview limit",
                MAX_READ_BYTES / 1024
            ),
        });
    }
    let bytes = std::fs::read(&canonical_target).map_err(|err| HubError::InvalidInput {
        field: Some("relPath".into()),
        message: format!("cannot read file: {err}"),
    })?;
    let rel_clean = canonical_target
        .strip_prefix(&canonical_root)
        .unwrap_or(rel)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");

    if bytes.contains(&0) {
        return Ok(ProjectFileContentDto {
            rel_path: rel_clean,
            size_bytes: meta.len(),
            line_count: 0,
            is_binary: true,
            content: String::new(),
        });
    }
    match String::from_utf8(bytes) {
        Ok(content) => {
            let line_count = if content.is_empty() {
                0
            } else {
                content.lines().count()
            };
            Ok(ProjectFileContentDto {
                rel_path: rel_clean,
                size_bytes: meta.len(),
                line_count,
                is_binary: false,
                content,
            })
        }
        Err(_) => Ok(ProjectFileContentDto {
            rel_path: rel_clean,
            size_bytes: meta.len(),
            line_count: 0,
            is_binary: true,
            content: String::new(),
        }),
    }
}

pub(crate) fn parse_project_id(raw: &str) -> Result<ProjectId, HubError> {
    raw.parse().map_err(|_| HubError::InvalidInput {
        field: Some("projectId".into()),
        message: "not a valid project id".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn lists_and_reads_files_while_blocking_traversal() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "hierarchy-proj-test-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(root.join("src")).expect("mkdir src");
        std::fs::create_dir_all(root.join(".git")).expect("mkdir .git");
        std::fs::create_dir_all(root.join("node_modules/pkg")).expect("mkdir node_modules");
        std::fs::write(root.join("README.md"), "# Hello\nWorld\n").expect("write readme");
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").expect("write main");
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").expect("write git");
        std::fs::write(
            root.join("node_modules/pkg/index.js"),
            "module.exports = {};",
        )
        .expect("write nm");

        let listed = list_repo_files(&root).expect("list");
        let paths: Vec<&str> = listed.iter().map(|e| e.rel_path.as_str()).collect();
        assert_eq!(paths, vec!["README.md", "src/main.rs"]);

        let readme = read_repo_file(&root, "README.md").expect("read readme");
        assert!(!readme.is_binary);
        assert_eq!(readme.line_count, 2);
        assert!(readme.content.contains("# Hello"));

        assert!(read_repo_file(&root, "../outside.txt").is_err());
        assert!(read_repo_file(&root, "/etc/passwd").is_err());

        let _ = std::fs::remove_dir_all(&root);
    }
}
