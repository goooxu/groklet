//! Disabled memory control stub.

#![allow(dead_code, unused_imports, unused_variables)]

use std::sync::Arc;

use super::SessionActor;
use crate::extensions::memory::{
    MemoryDreamDisposition, MemoryDreamResponse, MemoryFlushDisposition, MemoryFlushResponse,
    MemoryListing, MemoryToggleResponse,
};
use crate::session::memory::MemoryStorage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MemoryPromptSync {
    Unchanged,
    Updated,
    RenderFailed,
}

#[derive(Debug, Clone)]
pub(crate) struct V2MemoryInitFailure {
    pub stage: &'static str,
    pub error: String,
}

pub(crate) async fn initialize_v2_memory(
    _storage: &MemoryStorage,
    _legacy_carryover: bool,
) -> Result<xai_grok_tools::types::memory_v2::MemoryV2AccessResource, V2MemoryInitFailure> {
    Err(V2MemoryInitFailure {
        stage: "disabled",
        error: "cross-session memory is disabled in this lightweight build".to_string(),
    })
}

impl SessionActor {
    pub(crate) fn memory_listing(&self) -> Result<MemoryListing, String> {
        Ok(MemoryListing {
            files: Vec::new(),
            enabled: false,
            disabled_reason: None,
            capture_enabled: false,
            dream_enabled: false,
        })
    }

    pub(crate) async fn memory_toggle_and_list(
        self: &Arc<Self>,
        _enabled: bool,
    ) -> MemoryToggleResponse {
        MemoryToggleResponse {
            message: "Cross-session memory is disabled in this lightweight build.".to_string(),
            enabled: false,
            disabled_reason: None,
            listing: self.memory_listing().ok(),
        }
    }

    pub(crate) async fn memory_toggle(self: &Arc<Self>, _enabled: bool) -> String {
        "Cross-session memory is disabled in this lightweight build.".to_string()
    }

    pub(super) async fn sync_v2_memory_prompt(&self) -> MemoryPromptSync {
        MemoryPromptSync::Unchanged
    }

    pub(crate) async fn memory_flush_command(self: &Arc<Self>) -> MemoryFlushResponse {
        MemoryFlushResponse {
            flushed: false,
            disposition: MemoryFlushDisposition::Disabled,
            through_turn: None,
        }
    }

    pub(crate) async fn memory_dream_command(self: &Arc<Self>) -> MemoryDreamResponse {
        MemoryDreamResponse::new(MemoryDreamDisposition::Disabled)
    }
}
