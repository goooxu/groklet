//! Disabled batch-dream stub (cross-session memory stripped).

#![allow(dead_code)]

use std::path::PathBuf;
use std::time::Duration;
use xai_grok_memory::SharedV2Clock;

pub const READ_BUDGET_BYTES: usize = 128 * 1024;

#[derive(Debug, Clone)]
pub struct ModelReply {
    pub text: String,
    pub truncated: bool,
}

#[derive(Clone)]
pub struct BatchDreamOptions {
    pub global_dir: PathBuf,
    pub workspace_dir: PathBuf,
    pub owner: String,
    pub clock: SharedV2Clock,
    pub max_run_time: Duration,
    pub max_calls_per_batch: usize,
    pub max_batch_note_bytes: usize,
    pub max_request_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchDreamStop {
    NothingPending,
    Completed,
    Busy,
    Cancelled,
    LimitReached(BatchDreamLimit),
    ModelError(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchDreamLimit {
    TimeBudget,
    CallBudget,
}

#[derive(Debug, Clone, Default)]
pub struct BatchDreamReport {
    pub stop: Option<BatchDreamStop>,
    pub batches: usize,
    pub model_calls: usize,
    pub repairs: usize,
    pub truncations: usize,
    pub notes_applied: usize,
    pub notes_no_change: usize,
    pub notes_deferred: usize,
}
