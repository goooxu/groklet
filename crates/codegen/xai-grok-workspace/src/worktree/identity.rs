//! Worktree identity stub (git/worktree integration disabled).

use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeIdentity {
    pub label: String,
    pub source_workspace_dir: Option<String>,
}

pub fn worktree_identity_for_cwd(_cwd: &str) -> Option<WorktreeIdentity> {
    None
}

pub fn worktree_identity_in(_worktrees_dir: &Path, _cwd: &str) -> Option<WorktreeIdentity> {
    None
}
