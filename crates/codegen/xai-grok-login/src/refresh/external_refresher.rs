//! Disabled external binary token refresher stub (API-key-only build).

#![allow(dead_code, unused_variables)]

use std::sync::Arc;

use super::{AuthSnapshot, ExternalCommandRunner, RefreshOutcome, RefreshReason, TokenRefresher};
use crate::error::RefreshTokenFailedReason;

pub struct ExternalBinaryRefresher;

impl ExternalBinaryRefresher {
    pub fn new(
        _runner: Arc<dyn ExternalCommandRunner>,
        _snapshot: Arc<dyn AuthSnapshot>,
        _command: String,
    ) -> Self {
        Self
    }
}

#[async_trait::async_trait]
impl TokenRefresher for ExternalBinaryRefresher {
    async fn refresh(&self, _reason: RefreshReason) -> RefreshOutcome {
        RefreshOutcome::permanent(RefreshTokenFailedReason::ProviderInteractiveRequired, None)
    }
}
