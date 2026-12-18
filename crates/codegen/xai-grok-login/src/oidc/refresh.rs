//! Disabled OIDC token refresh stub (API-key-only lightweight build).

use crate::error::RefreshTokenFailedReason;
use crate::model::GrokAuth;

pub enum OidcRefreshResult {
    Success(Box<GrokAuth>),
    TerminalError { reason: RefreshTokenFailedReason },
    Failed { network_unreachable: bool },
}

pub(super) fn classify_terminal(error_code: &str) -> Option<RefreshTokenFailedReason> {
    match error_code {
        "invalid_grant" => Some(RefreshTokenFailedReason::RefreshTokenRejected),
        "invalid_client" => Some(RefreshTokenFailedReason::ClientRejected),
        _ => None,
    }
}

pub(super) struct SuspendProbe;

impl SuspendProbe {
    pub(super) fn start() -> Self {
        Self
    }

    pub(super) fn straddled_past_grace(&self) -> bool {
        false
    }

    pub(super) fn suspended_ms(&self) -> u64 {
        0
    }
}

pub async fn oidc_token_exchange(_auth: &GrokAuth) -> OidcRefreshResult {
    OidcRefreshResult::TerminalError {
        reason: RefreshTokenFailedReason::RefreshTokenRejected,
    }
}
