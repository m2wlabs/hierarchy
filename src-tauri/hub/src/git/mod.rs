//! Git integration. All operations shell out to the system `git` CLI
//! (decision D3) with argument arrays, never shell strings.

pub mod cli;
pub mod merge;
pub mod worktree;

pub use cli::{
    MIN_GIT_VERSION, current_branch, ensure_supported_version, git_version, rev_exists, run,
    run_checked, toplevel,
};
