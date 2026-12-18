//! Disabled v2 memory dream stub.

#![allow(dead_code, unused_imports, unused_variables)]

use std::sync::Arc;

use super::SessionActor;
use crate::extensions::memory::{MemoryDreamDisposition, MemoryDreamResponse};

pub(super) fn dream_notice(_disposition: MemoryDreamDisposition) -> &'static str {
    "Memory is disabled."
}

impl SessionActor {
    pub(super) async fn promote_v2_hidden_observations(
        &self,
        _retry_deferred: bool,
        _clock: xai_grok_memory::SharedV2Clock,
    ) {
    }

    pub(super) async fn on_v2_capture_completed(
        self: &Arc<Self>,
        _cancel: tokio_util::sync::CancellationToken,
        _clock: xai_grok_memory::SharedV2Clock,
    ) {
    }

    pub(super) fn schedule_v2_dream_check_after_turn(self: &Arc<Self>) {}

    pub(super) async fn run_v2_dream_slash_command(self: &Arc<Self>) -> MemoryDreamResponse {
        MemoryDreamResponse::new(MemoryDreamDisposition::Disabled)
    }
}
