//! Single-flight guard for interactive login.
//!
//! At most one device-code or loopback wait runs at a time.
//! Starting a new attempt (or an explicit `x.ai/auth/cancel`) cancels the previous one, so a remint or retry cannot stack device-code flows.
//!
//! The attempt owns **all** attempt-scoped state: the cancellation token and the code/url channels.
//! Replacing an attempt therefore swaps everything atomically.
//! A cancelled predecessor that finishes late structurally cannot touch its successor's channels.
//! Generations guard `end()` the same way: a stale finisher must not clear a newer attempt.
//! Client `request_seq` scopes explicit cancels so a delayed `x.ai/auth/cancel` cannot tear down a successor login.

use std::cell::{Cell, RefCell};
use tokio_util::sync::CancellationToken;

use super::flow::AuthUrlInfo;

/// Channels wired between the ACP ext handlers and one interactive auth flow.
/// `None` for headless attempts (no URL to show, no code to paste).
pub struct AttemptChannels {
    /// Forwards pasted codes from `x.ai/auth/submit_code` to the flow.
    code_tx: tokio::sync::mpsc::Sender<String>,
    /// Yields the auth URL to `x.ai/auth/get_url`.
    /// `Option` so [`AuthSingleFlight::take_url_rx`] can move it out while the attempt lives on (one-shot read).
    url_rx: Option<tokio::sync::oneshot::Receiver<AuthUrlInfo>>,
}

struct Attempt {
    token: CancellationToken,
    channels: Option<AttemptChannels>,
    /// Pager `request_seq` for this attempt (scopes delayed cancel RPCs).
    client_seq: Option<u64>,
}

/// Why [`AuthSingleFlight::submit_code`] failed.
#[derive(Debug)]
pub enum SubmitCodeError {
    /// No interactive attempt is waiting for a code (idle or headless).
    NoPendingAttempt,
    /// Channel send failed (attempt channels already closed).
    SendFailed(tokio::sync::mpsc::error::TrySendError<String>),
}

#[derive(Default)]
pub struct AuthSingleFlight {
    active: RefCell<Option<Attempt>>,
    generation: Cell<u64>,
}

/// RAII end for a [`AuthSingleFlight::begin`] generation.
/// Calls [`AuthSingleFlight::end`] on drop so an aborted authenticate future cannot leak attempt state.
pub struct AuthAttemptGuard<'a> {
    sf: &'a AuthSingleFlight,
    generation: u64,
    ended: Cell<bool>,
}

impl AuthAttemptGuard<'_> {
    /// Explicit end (same as drop). Idempotent.
    pub fn end(&self) {
        if !self.ended.replace(true) {
            self.sf.end(self.generation);
        }
    }

    #[cfg(test)]
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

impl Drop for AuthAttemptGuard<'_> {
    fn drop(&mut self) {
        self.end();
    }
}

impl AuthSingleFlight {
    /// Start a new attempt, cancelling any prior in-flight one. Returns the new attempt's token and an [`AuthAttemptGuard`] that ends this generation on drop (the guard is the only closer).
    /// `client_seq` is the pager auth `request_seq`, when known. [`Self::cancel_for_client_seq`] uses it so a delayed cancel cannot kill a successor attempt.
    pub fn begin(
        &self,
        channels: Option<AttemptChannels>,
        client_seq: Option<u64>,
    ) -> (CancellationToken, AuthAttemptGuard<'_>) {
        let generation = self.generation.get().wrapping_add(1);
        self.generation.set(generation);
        let token = CancellationToken::new();
        if let Some(prev) = self.active.borrow_mut().replace(Attempt {
            token: token.clone(),
            channels,
            client_seq,
        }) {
            tracing::info!("auth: cancelling prior interactive auth for single-flight");
            prev.token.cancel();
        }
        (
            token,
            AuthAttemptGuard {
                sf: self,
                generation,
                ended: Cell::new(false),
            },
        )
    }

    /// Finish an attempt: drops its token *and channels* only if `generation` is still the active one.
    /// A stale finisher must not clear a newer attempt's state.
    pub fn end(&self, generation: u64) {
        if self.generation.get() == generation {
            *self.active.borrow_mut() = None;
        }
    }

    /// Cancel the active attempt, if any. Idempotent.
    /// Prefer [`Self::cancel_for_client_seq`] when the caller has a pager `request_seq` so a delayed cancel cannot tear down a newer login.
    pub fn cancel(&self) {
        if let Some(prev) = self.active.borrow_mut().take() {
            tracing::info!("auth: interactive auth cancelled");
            prev.token.cancel();
        }
    }

    /// Cancel only if the active attempt was started for `client_seq`.
    /// A stale cancel (successor already began) is a no-op.
    pub fn cancel_for_client_seq(&self, client_seq: u64) {
        let mut active = self.active.borrow_mut();
        match active.as_ref() {
            Some(a) if a.client_seq == Some(client_seq) => {
                if let Some(prev) = active.take() {
                    tracing::info!(
                        client_seq,
                        "auth: interactive auth cancelled for client request_seq"
                    );
                    prev.token.cancel();
                }
            }
            Some(a) => {
                tracing::debug!(
                    client_seq,
                    active_client_seq = ?a.client_seq,
                    "auth: ignoring stale cancel for superseded request_seq"
                );
            }
            None => {
                tracing::debug!(
                    client_seq,
                    "auth: cancel_for_client_seq with no active attempt"
                );
            }
        }
    }

    /// Forward a pasted code to the active attempt's flow.
    pub fn submit_code(&self, code: String) -> Result<(), SubmitCodeError> {
        match self
            .active
            .borrow()
            .as_ref()
            .and_then(|a| a.channels.as_ref())
        {
            Some(ch) => ch
                .code_tx
                .try_send(code)
                .map_err(SubmitCodeError::SendFailed),
            None => Err(SubmitCodeError::NoPendingAttempt),
        }
    }

    /// Take the active attempt's URL receiver (one-shot; subsequent calls return `None`, as does an idle or headless attempt).
    pub fn take_url_rx(&self) -> Option<tokio::sync::oneshot::Receiver<AuthUrlInfo>> {
        self.active
            .borrow_mut()
            .as_mut()
            .and_then(|a| a.channels.as_mut().and_then(|ch| ch.url_rx.take()))
    }
}

impl AttemptChannels {
    pub fn new(
        code_tx: tokio::sync::mpsc::Sender<String>,
        url_rx: tokio::sync::oneshot::Receiver<AuthUrlInfo>,
    ) -> Self {
        Self {
            code_tx,
            url_rx: Some(url_rx),
        }
    }
}

