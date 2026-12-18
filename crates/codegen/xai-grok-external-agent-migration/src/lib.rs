//! Disabled external-agent migration stub.

#![allow(dead_code)]
#![deny(clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

mod config_values;
mod error;

pub use config_values::{
    ClaudeSettingsSnapshot, ImportPatternMode, ImportPermission, ImportPlan, ImportResult,
    ImportRuleAction, ImportScope, ImportTool, ImportableItem, PathKind,
};
pub use error::MigrationError;

impl ImportPlan {
    pub fn summary(&self, _cwd: &Path) -> String {
        String::new()
    }
}

pub fn find_project_root(cwd: &Path) -> PathBuf {
    cwd.to_path_buf()
}

pub fn write_import_marker(_grok_home: &Path) -> Result<(), MigrationError> {
    Ok(())
}

pub fn apply_import(_plan: &ImportPlan, _cwd: &Path) -> Result<ImportResult, MigrationError> {
    Ok(ImportResult::default())
}

pub fn scan_importable_settings(
    _cwd: &Path,
    _settings_paths: &[PathBuf],
    _snapshot: impl FnMut(&Path) -> Option<ClaudeSettingsSnapshot>,
    _mcp_json_files: &[PathBuf],
) -> ImportPlan {
    ImportPlan::default()
}
