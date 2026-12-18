//! Disabled cloud WebSocket relay stub (pure local agent build).

#![allow(dead_code)]

use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use xai_grok_login::{AuthManager, GrokAuth, GrokComConfig};

#[derive(Clone, Default)]
pub struct RelayConfig;

impl RelayConfig {
    pub(crate) fn for_session(
        _session: &GrokAuth,
        _ctx: &GrokComConfig,
        _alpha_test_key: Option<String>,
        _auth_manager: Option<Arc<AuthManager>>,
    ) -> Option<Self> {
        None
    }
}

pub(crate) type FirstConnectCallback = Box<dyn FnOnce() + Send + 'static>;

pub struct RelayHandle {
    cancel: CancellationToken,
}

impl RelayHandle {
    pub fn stop(&self) {
        self.cancel.cancel();
    }

    pub fn is_running(&self) -> bool {
        false
    }
}

impl Drop for RelayHandle {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub fn spawn_relay_connection(
    config: RelayConfig,
    to_agent_tx: mpsc::UnboundedSender<String>,
    parent_cancel: CancellationToken,
) -> (mpsc::UnboundedSender<String>, RelayHandle) {
    spawn_relay_connection_with_callback(config, to_agent_tx, Some(parent_cancel), None)
}

pub(crate) fn spawn_relay_connection_with_callback(
    _config: RelayConfig,
    _to_agent_tx: mpsc::UnboundedSender<String>,
    parent_cancel: Option<CancellationToken>,
    _on_first_connect: Option<FirstConnectCallback>,
) -> (mpsc::UnboundedSender<String>, RelayHandle) {
    let cancel = parent_cancel.map_or(CancellationToken::new(), |c| c.child_token());
    let (agent_to_ws_tx, _rx) = mpsc::unbounded_channel();
    (agent_to_ws_tx, RelayHandle { cancel })
}
