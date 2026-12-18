//! Disabled worktree seed stub (worktrees removed in this lightweight build).

#![allow(dead_code, unused_variables)]

use std::path::Path;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct SeedOptions {
    pub base_ref: Option<String>,
    pub branch: Option<String>,
}

impl SeedOptions {
    pub(crate) fn validate(&self) -> Result<(), String> {
        Err("Git worktrees are disabled in this lightweight build.".to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct BranchOutcome {
    pub branch: String,
    pub created: bool,
}

pub(crate) async fn fetch_base_ref(_source_repo: &Path, _base_ref: &str) -> bool {
    false
}
