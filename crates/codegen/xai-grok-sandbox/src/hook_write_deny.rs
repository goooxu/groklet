//! Disabled hook-write-deny bwrap stub (OS sandbox stripped).

use std::path::{Path, PathBuf};
use xai_grok_config::GlobalHookSource;
use crate::profiles::ProfileName;

pub fn profile_enforces_hook_write_deny(_profile: &ProfileName) -> bool {
    false
}

#[derive(Debug, thiserror::Error)]
pub enum HookWriteDenyError {
    #[error("hook write deny is disabled in this lightweight build")]
    Disabled,
}

#[derive(Debug, Clone)]
pub struct PathIdentity;

#[derive(Debug, Clone)]
pub struct DirJsonSnapshot;

#[derive(Debug, Clone, Default)]
pub struct HookWriteDenyBwrapPlan;

#[derive(Debug, Clone)]
pub enum HookWriteDenyPrepare {
    NotRequired,
    Plan(HookWriteDenyBwrapPlan),
}

pub fn resolve_hook_write_deny_snapshot() -> Result<Vec<GlobalHookSource>, HookWriteDenyError> {
    Ok(Vec::new())
}

pub fn prepare_hook_write_deny(
    _profile: &ProfileName,
) -> Result<HookWriteDenyPrepare, HookWriteDenyError> {
    Ok(HookWriteDenyPrepare::NotRequired)
}

pub fn profile_hook_write_deny(_profile: &ProfileName) -> anyhow::Result<Vec<GlobalHookSource>> {
    Ok(Vec::new())
}

pub fn enforcement_leaf_paths(_sources: &[GlobalHookSource]) -> Vec<PathBuf> {
    Vec::new()
}

pub fn build_bwrap_plan(_sources: &[GlobalHookSource]) -> Result<HookWriteDenyBwrapPlan, HookWriteDenyError> {
    Ok(HookWriteDenyBwrapPlan)
}

pub fn revalidate_plan(_plan: &HookWriteDenyBwrapPlan) -> Result<(), HookWriteDenyError> {
    Ok(())
}

pub fn append_hook_plan_binds(
    _cmd: &mut std::process::Command,
    _plan: &HookWriteDenyBwrapPlan,
) -> Result<(), HookWriteDenyError> {
    Ok(())
}

pub fn path_is_effectively_readonly(_path: &Path) -> Result<bool, HookWriteDenyError> {
    Ok(false)
}

pub fn verify_required_hook_write_denies(_paths: &[PathBuf]) -> Result<(), HookWriteDenyError> {
    Ok(())
}

pub(crate) fn ensure_namespace_lockdown() -> Result<(), String> {
    Ok(())
}

pub fn verify_hook_write_deny_enforced() -> Result<(), String> {
    Ok(())
}

pub fn maybe_install_namespace_lockdown_inside_bwrap(_workspace: &Path) -> Result<(), String> {
    Ok(())
}
