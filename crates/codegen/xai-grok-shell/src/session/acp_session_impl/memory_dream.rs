//! Disabled legacy memory dream/flush stub.

#![allow(dead_code, unused_imports, unused_variables)]

use std::sync::Arc;

use super::SessionActor;
use crate::extensions::memory::{MemoryDreamDisposition, MemoryDreamResponse};

pub(super) struct MemoryFlushSnapshot;

pub(super) fn build_initial_injection_backend_params(
    params: &crate::session::memory::MemoryBackendParams,
    _initial_injection_config: &crate::config::MemoryInitialInjectionConfig,
) -> (crate::session::memory::MemoryBackendParams, f64) {
    (params.clone(), 0.0)
}

impl SessionActor {
    pub(super) async fn register_memory_tools(
        &self,
        _bridge: &xai_grok_tools::bridge::ToolBridge,
    ) -> Result<(), String> {
        Ok(())
    }

    pub(super) fn emit_memory_session_summary(
        &self,
        _telem: &super::memory_state::MemoryTelemetry,
        _total_chunks_at_end: usize,
        _session_end_result: &str,
    ) {
    }

    pub(super) async fn run_session_end_memory_pipeline(
        &self,
        _log_suffix: &str,
        _timer: &xai_grok_telemetry::session_end::SharedSessionEndTimer,
    ) {
    }

    pub(super) async fn reindex_and_embed(&self, _path: &std::path::Path, _source: &str) {}

    pub(super) async fn maybe_run_dream(&self) {}

    pub(super) async fn run_dream_slash_command(self: &Arc<Self>) -> MemoryDreamResponse {
        MemoryDreamResponse::new(MemoryDreamDisposition::Disabled)
    }

    pub(super) async fn run_memory_flush(
        &self,
        _trigger: &str,
        _snapshot: Option<MemoryFlushSnapshot>,
    ) -> bool {
        false
    }

    pub(super) async fn snapshot_memory_flush_state(&self) -> MemoryFlushSnapshot {
        MemoryFlushSnapshot
    }

    pub(super) async fn handle_rewrite_memory_note(
        &self,
        _note: &str,
        _context_summary: &str,
    ) -> Result<String, String> {
        Err("Cross-session memory is disabled in this lightweight build.".to_string())
    }
}
