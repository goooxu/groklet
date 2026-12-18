//! Disabled bwrap read-deny verification stub (OS sandbox stripped).

use std::path::{Path, PathBuf};
use crate::profiles::ProfileName;

pub(crate) fn ensure_bwrap_sentinel_dir() -> Result<PathBuf, String> {
    Ok(std::env::temp_dir())
}

pub(crate) fn verify_bwrap_sentinel() -> Result<(), String> {
    Ok(())
}

pub fn verify_read_deny_enforced(_profile: &ProfileName, _workspace: &Path) -> Result<(), String> {
    Ok(())
}

pub fn verify_data_write_deny_enforced(
    _profile: &ProfileName,
    _workspace: &Path,
) -> Result<(), String> {
    Ok(())
}
