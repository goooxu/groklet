//! Git status stub (git integration disabled).

use crate::file_system::FsError;
use crate::file_system::fsmonitor::FsmonitorOverride;
use std::path::PathBuf;

pub async fn git_status(_working_directory: impl Into<PathBuf>) -> Result<String, FsError> {
    Ok(String::new())
}

pub async fn git_status_short_pinned(
    _working_directory: impl Into<PathBuf>,
    _fsmonitor: FsmonitorOverride,
) -> Result<String, FsError> {
    Ok(String::new())
}
