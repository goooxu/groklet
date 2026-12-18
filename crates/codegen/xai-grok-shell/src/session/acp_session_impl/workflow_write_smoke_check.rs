//! Disabled workflow write smoke check stub (workflows removed).

#![allow(dead_code, unused_variables)]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use xai_grok_tools::types::tool::ToolKind;

pub(super) const MAX_CONCURRENT_CHECKS: usize = 1;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct WorkflowSmokeCheckFailure {
    pub(super) path: PathBuf,
    pub(super) detail: String,
}

#[derive(Debug)]
pub(super) struct AuthoredWorkflowSnapshot {
    path: PathBuf,
}

pub(super) fn path_param_names_for_kind(
    _kind: ToolKind,
    _param_names: &HashMap<ToolKind, HashMap<String, String>>,
) -> Vec<String> {
    Vec::new()
}

pub(super) fn workflow_param_name(
    canonical: &str,
    _param_names: &HashMap<ToolKind, HashMap<String, String>>,
) -> String {
    canonical.to_owned()
}

pub(super) fn authored_workflow_arg_path<'a>(
    _tool_kind: Option<ToolKind>,
    _args: &'a serde_json::Value,
    _path_param_names: &[String],
) -> Option<&'a str> {
    None
}

pub(super) fn last_smoke_check_indices<I>(_targets: I) -> HashSet<usize>
where
    I: IntoIterator<Item = (usize, Option<String>)>,
{
    HashSet::new()
}

pub(super) async fn snapshot_authored_workflow(
    _tool_kind: Option<ToolKind>,
    _args: &serde_json::Value,
    _path_param_names: &[String],
    _cwd: &Path,
    _display_cwd: Option<&Path>,
    _session_dir: &Path,
) -> Option<Result<AuthoredWorkflowSnapshot, WorkflowSmokeCheckFailure>> {
    None
}

pub(super) async fn check_snapshot(
    _snapshot: AuthoredWorkflowSnapshot,
    _permits: &Arc<tokio::sync::Semaphore>,
) -> Option<WorkflowSmokeCheckFailure> {
    None
}

pub(super) fn append_validation_warning(
    _prompt_text: &mut String,
    _failure: &WorkflowSmokeCheckFailure,
    _workflow_tool_name: &str,
    _script_path_param: &str,
    _validate_only_param: &str,
) {
}
