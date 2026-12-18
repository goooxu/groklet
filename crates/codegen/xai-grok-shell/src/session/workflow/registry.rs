//! Disabled workflow registry stub (workflows removed).

#![allow(dead_code, unused_variables)]

use std::path::{Path, PathBuf};

use super::WorkflowMeta;

pub(crate) const MAX_WORKFLOW_SOURCE_BYTES: u64 = 1024 * 1024;

pub(crate) struct BuiltinWorkflow {
    pub name: &'static str,
    pub script: &'static str,
    pub path: &'static str,
}

pub(crate) const BUILTIN_WORKFLOWS: &[BuiltinWorkflow] = &[];

#[derive(Debug, Clone)]
pub(crate) struct ResolvedWorkflow {
    pub meta: WorkflowMeta,
    pub script: String,
    pub source: WorkflowSource,
}

#[derive(Debug, Clone)]
pub(crate) enum WorkflowSource {
    Inline,
    File(PathBuf),
    Builtin(&'static str),
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ResolveError {
    #[error("local workflows are disabled in this lightweight build")]
    Disabled,
}

pub(crate) fn project_root(session_cwd: &Path) -> PathBuf {
    session_cwd.to_path_buf()
}

pub(crate) fn user_workflow_dir() -> PathBuf {
    xai_grok_config::grok_home().join("workflows")
}

pub(crate) fn bundled_workflow_dir() -> PathBuf {
    xai_grok_config::grok_home().join("bundled").join("workflows")
}

#[derive(Debug, Default, Clone)]
pub(crate) struct WorkflowRegistry;

pub(crate) fn warm_builtin_cache() {}

impl WorkflowRegistry {
    pub(crate) fn scan(_session_cwd: Option<&Path>) -> Self {
        Self
    }

    pub(crate) fn resolve_by_name(&self, _name: &str) -> Result<ResolvedWorkflow, ResolveError> {
        Err(ResolveError::Disabled)
    }

    pub(crate) fn list(&self) -> Vec<WorkflowListing> {
        Vec::new()
    }
}

pub(crate) fn bundled_file_is_managed(_path: &Path) -> bool {
    false
}

pub(crate) fn resolve_by_name(
    _name: &str,
    _session_cwd: Option<&Path>,
) -> Result<ResolvedWorkflow, ResolveError> {
    Err(ResolveError::Disabled)
}

pub(crate) fn resolve_by_path(
    _path: &Path,
    _session_cwd: &Path,
    _session_dir: Option<&Path>,
) -> Result<ResolvedWorkflow, ResolveError> {
    Err(ResolveError::Disabled)
}

pub(crate) fn resolve_inline(_script: String) -> Result<ResolvedWorkflow, ResolveError> {
    Err(ResolveError::Disabled)
}

pub(crate) fn validate_workflow_name(_name: &str) -> Result<(), ResolveError> {
    Err(ResolveError::Disabled)
}

pub(crate) fn save_project_workflow(
    _session_cwd: &Path,
    _name: &str,
    _script: &str,
) -> Result<PathBuf, ResolveError> {
    Err(ResolveError::Disabled)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct WorkflowListing {
    pub name: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
    pub source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

pub(crate) fn list_workflows(_session_cwd: Option<&Path>) -> Vec<WorkflowListing> {
    Vec::new()
}

pub(crate) fn workflow_snapshot(
    _session_cwd: Option<&Path>,
) -> (WorkflowRegistry, Vec<WorkflowListing>) {
    (WorkflowRegistry, Vec::new())
}
