//! Disabled cloud upload recovery stub (pure local agent build).

use std::path::Path;
use std::time::Duration;
use xai_file_utils::queue::UploadQueue;

pub const DEFAULT_SESSION_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

pub(crate) fn init_metrics() {}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RecoveryReport {
    pub sidecars_scanned: u32,
    pub recovered: u32,
    pub lost: u32,
    pub expired: u32,
    pub reenqueue_failures: u32,
}

pub async fn run_startup_recovery(_workspace_home: &Path, _queue: &UploadQueue) -> RecoveryReport {
    RecoveryReport::default()
}

pub fn purge_spilled_items(_workspace_home: &Path) -> u32 {
    0
}

pub async fn cleanup_stale_sessions(_workspace_home: &Path, _max_age: Duration) {}
