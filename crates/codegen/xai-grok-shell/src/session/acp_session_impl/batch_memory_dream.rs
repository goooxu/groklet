//! Disabled batch-v2-dream stub.

use super::SessionActor;
use crate::extensions::memory::{MemoryDreamDisposition, MemoryDreamResponse};
use xai_grok_memory::SharedV2Clock;

impl SessionActor {
    pub(super) async fn execute_batch_v2_dream(
        &self,
        _cancel: tokio_util::sync::CancellationToken,
        _clock: SharedV2Clock,
    ) -> MemoryDreamResponse {
        MemoryDreamResponse::new(MemoryDreamDisposition::Disabled)
    }
}
