//! The Hub-recomputed diff of a task branch against its base commit.
//!
//! Evidence validation and hooks never trust agent-supplied diff text; they
//! read the real git diff from the task worktree.

use std::path::PathBuf;

use crate::Hub;
use crate::error::HubResult;
use crate::git;
use crate::ids::TaskId;
use crate::task::{Task, repo as task_repo};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub path: String,
    pub added_lines: Vec<String>,
    pub added_count: u32,
    pub deleted_count: u32,
    pub binary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskDiffData {
    pub files: Vec<FileDiff>,
    pub changed_paths: Vec<String>,
    pub total_added: u32,
    pub total_deleted: u32,
}

impl TaskDiffData {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() || (self.total_added == 0 && self.total_deleted == 0)
    }
}

/// Recompute the task's real diff (base commit -> worktree HEAD).
///
/// Returns `Ok(None)` for plan-only projects or before a worktree exists.
pub fn task_diff_data(_hub: &Hub, task: &Task) -> HubResult<Option<TaskDiffData>> {
    let Some(path) = task.worktree_path.as_deref() else {
        return Ok(None);
    };
    let path = PathBuf::from(path);
    if !path.is_dir() {
        return Ok(None);
    }
    let Some(base) = task.base_commit.as_deref() else {
        return Ok(None);
    };
    let output = git::run_checked(&path, &["diff", "--no-color", &format!("{base}..HEAD")])?;
    Ok(Some(parse_unified_diff(&output.stdout)))
}

pub fn task_diff_for_id(hub: &Hub, task_id: TaskId) -> HubResult<Option<TaskDiffData>> {
    let task = hub
        .db()
        .read(|conn| task_repo::get(conn, task_id))?
        .ok_or_else(|| crate::error::HubError::TaskNotFound {
            id: task_id.to_string(),
        })?;
    task_diff_data(hub, &task)
}

/// Parse `git diff` unified output into files, added lines and line counts.
pub fn parse_unified_diff(diff: &str) -> TaskDiffData {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut current: Option<FileDiff> = None;

    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if let Some(file) = current.take() {
                files.push(file);
            }
            let path = rest
                .split_whitespace()
                .last()
                .unwrap_or("unknown")
                .trim_start_matches("b/")
                .to_string();
            current = Some(FileDiff {
                path,
                added_lines: Vec::new(),
                added_count: 0,
                deleted_count: 0,
                binary: false,
            });
            continue;
        }
        let Some(file) = current.as_mut() else {
            continue;
        };
        if let Some(target) = line.strip_prefix("+++ ") {
            let target = target.trim();
            if target == "/dev/null" {
                continue;
            }
            let target = target.trim_start_matches("b/");
            if !target.is_empty() {
                file.path = target.to_string();
            }
            continue;
        }
        if line.starts_with("--- ") {
            continue;
        }
        if line.starts_with("Binary files ") || line == "GIT binary patch" {
            file.binary = true;
            continue;
        }
        if line.starts_with("@@") {
            continue;
        }
        if let Some(added) = line.strip_prefix('+') {
            file.added_count += 1;
            if file.added_lines.len() < 20_000 {
                file.added_lines.push(added.to_string());
            }
        } else if line.starts_with('-') {
            file.deleted_count += 1;
        }
    }
    if let Some(file) = current.take() {
        files.push(file);
    }

    let mut data = TaskDiffData::default();
    for file in files {
        data.total_added += file.added_count;
        data.total_deleted += file.deleted_count;
        data.changed_paths.push(file.path.clone());
        data.files.push(file);
    }
    data.changed_paths.sort();
    data.changed_paths.dedup();
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_unified_diff_files_and_added_lines() {
        let diff = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,3 @@\n line\n-old\n+new line\n+another\n";
        let data = parse_unified_diff(diff);
        assert_eq!(data.changed_paths, vec!["src/a.rs"]);
        assert_eq!(data.total_added, 2);
        assert_eq!(data.total_deleted, 1);
        assert_eq!(data.files[0].added_lines, vec!["new line", "another"]);
    }
}
