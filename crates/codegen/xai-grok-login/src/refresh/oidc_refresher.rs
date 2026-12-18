//! Disabled OIDC token refresher stub (API-key-only build).

#![allow(dead_code, unused_variables)]

use std::sync::Arc;

use super::{AuthSnapshot, DiagnosticUploader, RefreshOutcome, RefreshReason, TokenRefresher};
use crate::error::RefreshTokenFailedReason;

pub struct OidcRefresher;

impl OidcRefresher {
    pub fn new(_auth: Arc<dyn AuthSnapshot>) -> Self {
        Self
    }

    pub fn with_diagnostic_upload(self, _uploader: DiagnosticUploader) -> Self {
        self
    }
}

#[async_trait::async_trait]
impl TokenRefresher for OidcRefresher {
    async fn refresh(&self, _reason: RefreshReason) -> RefreshOutcome {
        RefreshOutcome::permanent(RefreshTokenFailedReason::RefreshTokenRejected, None)
    }
}
