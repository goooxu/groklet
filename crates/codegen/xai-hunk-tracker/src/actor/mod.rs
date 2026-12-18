//! No-op HunkTrackerActor stub (git/hunk tracking disabled).

use std::path::PathBuf;
use tokio::sync::mpsc;

use crate::events::HunkEvent;
use crate::handle::HunkTrackerHandle;
use crate::types::TrackingMode;

pub(crate) mod state {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
    pub enum FileContentState {
        #[default]
        Missing,
        Binary {
            byte_len: Option<usize>,
        },
        TooLarge {
            byte_len: usize,
        },
        LfsPointer {
            byte_len: usize,
        },
        Symlink,
        Full(String),
    }
}

pub const REFRESH_SCAN_LOG_PREFIX: &str = "hunk_tracker_refresh_scan";
pub const REFRESH_SKIP_LOG_PREFIX: &str = "hunk_tracker_refresh_skip";

pub struct HunkTrackerActor;

impl HunkTrackerActor {
    pub fn spawn(
        _session_id: String,
        _working_dir: PathBuf,
        _event_tx: mpsc::UnboundedSender<HunkEvent>,
        _mode: TrackingMode,
        _cancellation_token: tokio_util::sync::CancellationToken,
    ) -> HunkTrackerHandle {
        HunkTrackerHandle::noop()
    }
}
