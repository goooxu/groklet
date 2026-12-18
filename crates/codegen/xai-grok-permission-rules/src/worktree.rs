//! Disabled worktree-DB lookup stub (SQLite stripped).

use std::path::PathBuf;

#[allow(dead_code)]
pub(crate) fn source_repo_for_cwd(_cwd: &str) -> Option<PathBuf> {
    None
}
