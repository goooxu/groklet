//! What it takes to get a session back to a usable credential, and the one
//! bounded unattended attempt the startup paths make before asking the user.
use super::{AuthManager, RefreshReason};
use crate::error::AuthError;
use crate::model::GrokAuth;
use crate::token_type::TokenType;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
/// The way back to a usable credential, as of right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthRemedy {
    /// A later unattended refresh can still succeed; in the field, almost always a launch seconds after wake, before the network is up.
    SelfHealing,
    /// Only an interactive run of the operator's auth provider can mint one.
    ProviderLogin { label: Option<String> },
    /// Only a user-driven login can.
    ManualLogin,
}
impl AuthRemedy {
    pub fn is_self_healing(&self) -> bool {
        matches!(self, Self::SelfHealing)
    }
    /// `error_type` for a turn that died on this credential.
    pub fn turn_error_type(&self) -> &'static str {
        match self {
            Self::SelfHealing => "auth_transient",
            Self::ProviderLogin { .. } | Self::ManualLogin => "auth",
        }
    }
    /// The same remedy, for a turn that has already spent its automatic retries.
    /// [`Self::SelfHealing`] cannot survive that: its whole message is "retry in a few seconds", exactly what just failed several times over.
    /// What is left is a plain re-authentication, no advice of our own, and classified so the client offers its own way back.
    pub fn after_retries_exhausted(self) -> Self {
        match self {
            Self::SelfHealing => Self::ManualLogin,
            provider_or_manual => provider_or_manual,
        }
    }
    /// What to tell the user beyond the failure itself.
    pub fn advice(&self) -> Option<String> {
        match self {
            Self::SelfHealing => Some(
                "Authentication is temporarily unavailable (often a network blip right \
                 after wake). Your session is still signed in and will recover \
                 automatically — retry in a few seconds; no need to run /login."
                    .to_owned(),
            ),
            Self::ProviderLogin { label } => {
                Some(crate::error::provider_login_message(label.as_deref()).into_owned())
            }
            Self::ManualLogin => None,
        }
    }
}
/// Outcome of a bounded best-effort mint.
/// Callers must distinguish "the deadline elapsed with the exchange still in flight" (spawned, not dropped) from a refresh that resolved.
/// Forcing a second mint after a deadline only queues behind the detached exchange for up to another full budget.
pub enum BoundedRefresh {
    /// The chain finished inside the budget with this result.
    /// Boxed like [`SilentRefresh::Renewed`]: `GrokAuth` is large and the other variant is unit-sized.
    Resolved(Box<Result<GrokAuth, AuthError>>),
    /// The spawned chain outlived the budget and continues in the background (persisting and hot-swapping any minted token when it lands).
    DeadlineElapsed,
}
/// What a [`AuthManager::silent_refresh`] attempt leaves the caller holding.
#[derive(Debug, Clone)]
pub enum SilentRefresh {
    /// The credential [`AuthManager::auth`] vouched for, the one the next request would carry.
    /// Carried, not re-read: `auth()` also succeeds on its grace arm, serving a token still wire-valid but inside the early-invalidation buffer. [`AuthManager::current`] hides exactly that token.
    /// A caller that answered `Renewed` with `current()` would reject the session this outcome just accepted. It would also disagree with the `Failed(SelfHealing)` arm on the very same credential.
    Renewed(Box<GrokAuth>),
    Failed(AuthRemedy),
}
impl AuthManager {
    /// Attempt one unattended refresh, bounded because the caller's response gates the client's first draw. Spawned rather than awaited inline.
    /// Dropping the future at the deadline abandons an IdP exchange whose rotated refresh token the server may already have burned. That is how a suspend mid-refresh revoked whole token families in the field.
    pub async fn silent_refresh(self: &Arc<Self>) -> SilentRefresh {
        self.silent_refresh_within(xai_grok_http::STARTUP_AUTH_REFRESH_TIMEOUT)
            .await
    }
    /// [`Self::silent_refresh`] with the caller's budget.
    pub(crate) async fn silent_refresh_within(self: &Arc<Self>, budget: Duration) -> SilentRefresh {
        let manager = Arc::clone(self);
        let attempt = tokio::spawn(async move { manager.auth().await });
        let outcome = match tokio::time::timeout(budget, attempt).await {
            Ok(Ok(Ok(auth))) => SilentRefresh::Renewed(Box::new(auth)),
            _ => SilentRefresh::Failed(self.auth_remedy()),
        };
        let logged = match &outcome {
            SilentRefresh::Renewed(_) => "Renewed".to_owned(),
            SilentRefresh::Failed(remedy) => format!("Failed({remedy:?})"),
        };
        xai_grok_telemetry::unified_log::info(
            "auth: silent refresh",
            None,
            Some(serde_json::json!({ "outcome": logged })),
        );
        outcome
    }
    /// Never blocks the caller; a no-op when the credential needs no refresh.
    /// `cancel` (the agent's teardown token) stops the task, but an exchange already in flight is abandoned, not dropped, and may still land after teardown ([`AuthManager::silent_refresh`]'s rotated-token safety).
    pub fn prewarm_auth_refresh(self: &Arc<Self>, cancel: CancellationToken) {
        let manager = Arc::clone(self);
        tokio::spawn(async move {
            tokio::select! {
                // A cancel that lands before the first poll must win, so a
                // failed spawn never starts an exchange at all.
                biased;
                _ = cancel.cancelled() => {}
                _ = manager.silent_refresh() => {}
            }
        });
    }
    /// Bounded best-effort mint for RPC paths that must answer promptly.
    /// Thin wrapper over [`AuthManager::refresh_chain_bounded_outcome`] for callers that treat a deadline like any other retryable failure.
    pub async fn refresh_chain_bounded(
        self: &Arc<Self>,
        token_type: TokenType,
        reason: RefreshReason,
        budget: Duration,
    ) -> Result<GrokAuth, AuthError> {
        match self
            .refresh_chain_bounded_outcome(token_type, reason, budget)
            .await
        {
            BoundedRefresh::Resolved(result) => *result,
            BoundedRefresh::DeadlineElapsed => Err(AuthError::transient(
                "bounded refresh deadline elapsed; refresh continues in background",
            )),
        }
    }
    /// Bounded best-effort mint, deadline distinguished (see [`BoundedRefresh`]). Spawned rather than awaited inline, like [`AuthManager::silent_refresh`].
    /// Dropping the future at the deadline abandons an IdP exchange whose rotated refresh token the server may already have burned. On deadline the spawned chain runs to completion, persisting and hot-swapping any minted token.
    /// The caller gets [`BoundedRefresh::DeadlineElapsed`].
    pub async fn refresh_chain_bounded_outcome(
        self: &Arc<Self>,
        token_type: TokenType,
        reason: RefreshReason,
        budget: Duration,
    ) -> BoundedRefresh {
        let manager = Arc::clone(self);
        let attempt = tokio::spawn(async move { manager.refresh_chain(token_type, reason).await });
        let (result, outcome) = match tokio::time::timeout(budget, attempt).await {
            Ok(Ok(Ok(auth))) => (BoundedRefresh::Resolved(Box::new(Ok(auth))), "ok"),
            Ok(Ok(Err(err))) => (BoundedRefresh::Resolved(Box::new(Err(err))), "err"),
            Ok(Err(join_error)) => {
                tracing::error!(
                    is_panic = join_error.is_panic(),
                    "bounded refresh task failed"
                );
                xai_grok_telemetry::unified_log::error(
                    "auth: bounded refresh task failed",
                    None,
                    Some(serde_json::json!({
                        "reason": format!("{reason:?}"),
                        "is_panic": join_error.is_panic(),
                    })),
                );
                if let Some(key) = self.attempted_verdict_key(reason) {
                    self.record_permanent_failure(
                        key,
                        crate::error::RefreshTokenFailedReason::Other.into(),
                    );
                }
                (
                    BoundedRefresh::Resolved(Box::new(Err(AuthError::permanent(
                        crate::error::RefreshTokenFailedReason::Other,
                    )))),
                    "join_error",
                )
            }
            Err(_) => (BoundedRefresh::DeadlineElapsed, "timeout"),
        };
        xai_grok_telemetry::unified_log::info(
            "auth: bounded refresh",
            None,
            Some(serde_json::json!({
                "reason": format!("{reason:?}"),
                "outcome": outcome,
            })),
        );
        result
    }
    /// Classify the current credential's way back.
    /// The provider arm deliberately ignores the recorded verdict.
    /// Real interactive-only binaries block until something kills them, so their run routinely ends with nothing recorded at all.
    pub fn auth_remedy(&self) -> AuthRemedy {
        let provider_mints_sessions = self.is_external_provider_refresh_authority();
        let user_must_act = self.requires_manual_reauth()
            || (provider_mints_sessions && self.current_wire_valid().is_none());
        match (user_must_act, provider_mints_sessions) {
            (false, _) => AuthRemedy::SelfHealing,
            (true, true) => AuthRemedy::ProviderLogin {
                label: self.grok_com_config().auth_provider_label.clone(),
            },
            (true, false) => AuthRemedy::ManualLogin,
        }
    }
}
