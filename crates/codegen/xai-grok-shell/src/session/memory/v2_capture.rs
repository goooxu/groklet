//! Disabled memory-v2 capture stub.

#![allow(dead_code)]

pub(crate) const PROMPT_VERSION: &str = "memory-v2-capture-1";
pub(crate) const FLUSH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(4 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaptureActivity {
    Queued,
    Running,
    Completed,
    Noop,
    Retry,
    Failed,
}

impl CaptureActivity {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Noop => "no_op",
            Self::Retry => "retry",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FlushResult {
    Success,
    RetryableFailure(xai_grok_telemetry::memory_telemetry::MemoryV2FailureClass),
    TerminalFailure(xai_grok_telemetry::memory_telemetry::MemoryV2FailureClass),
    Timeout,
}

impl FlushResult {
    pub(crate) fn message(&self, target: u32) -> String {
        match self {
            Self::Success => format!("captured and indexed through turn {target}"),
            Self::RetryableFailure(_) => format!("capture retry required through turn {target}"),
            Self::TerminalFailure(_) => format!("capture failed through turn {target}"),
            Self::Timeout => format!("timed out waiting for capture through turn {target}"),
        }
    }
}
