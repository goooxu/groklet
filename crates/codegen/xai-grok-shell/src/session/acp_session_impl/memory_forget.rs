//! Disabled memory forget stub.

use super::SessionActor;
use crate::extensions::memory::{MemoryForgetRejection, MemoryForgetResponse};

impl SessionActor {
    pub(crate) async fn memory_forget(
        &self,
        _path: &str,
        _expected_content_hash: &str,
    ) -> MemoryForgetResponse {
        MemoryForgetResponse::Rejected {
            reason: MemoryForgetRejection::MemoryDisabled,
            message: "Cross-session memory is disabled in this lightweight build.".to_string(),
        }
    }
}
