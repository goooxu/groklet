//! Disabled memory-v2 capture session stub.

#![allow(dead_code, unused_imports, unused_variables)]

use std::sync::Arc;

use super::{PromptTurnResult, SessionActor, State};
use crate::session::memory::v2_capture::FlushResult;

pub(super) fn is_capturable_turn_result(_result: &PromptTurnResult) -> bool {
    false
}

pub(super) fn resolve_memory_model_and_effort(
    session_model: &str,
    session_effort: Option<xai_grok_sampling_types::ReasoningEffort>,
    _override_model: Option<&str>,
    _override_effort: Option<xai_grok_sampling_types::ReasoningEffort>,
) -> (String, Option<xai_grok_sampling_types::ReasoningEffort>) {
    (session_model.to_string(), session_effort)
}

impl SessionActor {
    pub(super) fn v2_capture_enabled(&self) -> bool {
        false
    }

    pub(super) fn is_capturable_front(_state: &State, _prompt_id: &str) -> bool {
        false
    }

    pub(super) async fn enqueue_v2_turn_capture(self: &Arc<Self>, _source_prompt_index: usize) {}

    pub(super) async fn resume_v2_capture(self: &Arc<Self>) {}

    pub(super) async fn flush_v2_capture(self: &Arc<Self>) -> (FlushResult, Option<u32>) {
        (FlushResult::Success, None)
    }
}
