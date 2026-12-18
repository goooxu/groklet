//! Disabled remote Computer Hub WebSocket connection stub (pure local agent build).

#![allow(dead_code, unused_imports, unused_variables)]

use std::sync::{Arc, Weak};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use tokio::sync::broadcast;
use url::Url;
use xai_tool_protocol::{
    ConnectionId, ConnectionKind, JsonRpcRequest, JsonRpcResponse, Method, RequestId,
    ServeParams, ServeResult, ServerId, SessionBindServerParams, SessionId,
};

use crate::auth::{AuthProvider, PrincipalKey};
use crate::demux::Demux;
use crate::error::{ClientError, RefusalCode};

pub const CLOSE_CODE_SANDBOX_TERMINATED: u16 = 4103;
pub(crate) const AUTH_REFRESH_POLL: Duration = Duration::from_secs(30);

pub(crate) type ReconnectCallback = Box<dyn Fn(ReconnectEvent) + Send + Sync + 'static>;
pub(crate) type DisconnectCallback = Box<dyn Fn() + Send + Sync + 'static>;
pub(crate) type TerminalCloseCallback = Box<dyn Fn(u16) + Send + Sync + 'static>;
pub(crate) type HandshakeRefusedCallback =
    Box<dyn Fn(u16, Option<RefusalCode>) + Send + Sync + 'static>;
pub(crate) type ConnectCallback = Box<dyn Fn() + Send + Sync + 'static>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InitialConnectPolicy {
    pub attempt_timeout: Option<Duration>,
    pub hedge_after: Option<Duration>,
    pub deadline: Option<Duration>,
}

#[derive(Clone, Default)]
pub struct ConnectionTuning {
    pub ws_ping_interval: Option<Duration>,
    pub ws_liveness_deadline: Option<Duration>,
    pub reconnect_backoff: Option<Arc<[Duration]>>,
    pub reconnect_attempt_reset_after: Option<Duration>,
    pub reconnect_after_terminal_close_codes: Vec<u16>,
    pub initial_connect: InitialConnectPolicy,
    pub auth_refresh_poll: Option<Duration>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConnKey {
    pub url: String,
    pub principal: PrincipalKey,
}

#[derive(Debug, Clone)]
pub struct ReconnectEvent {
    pub attempt: u32,
    pub connection_id: Option<ConnectionId>,
}

pub struct ConnectionConfig {
    pub url: Url,
    pub credential: Arc<dyn AuthProvider>,
    pub kind: ConnectionKind,
    pub on_reconnect: Option<Arc<ReconnectCallback>>,
    pub on_disconnect: Option<Arc<DisconnectCallback>>,
    pub on_terminal_close: Option<Arc<TerminalCloseCallback>>,
    pub on_handshake_refused: Option<Arc<HandshakeRefusedCallback>>,
    pub on_connect: Option<Arc<ConnectCallback>>,
    pub server_id: Option<ServerId>,
    pub server_description: Option<String>,
    pub server_metadata: Option<Value>,
    pub outbound_buffer: Option<usize>,
    pub tuning: ConnectionTuning,
    pub alpha_test_key: Option<String>,
    pub allow_insecure_ws: bool,
    pub on_fatal: Option<Weak<crate::pool::HubConnectionPool>>,
}

impl std::fmt::Debug for ConnectionConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectionConfig")
            .field("url", &self.url.as_str())
            .finish_non_exhaustive()
    }
}

pub(crate) fn build_request_frame<P: Serialize>(
    _connection: &HubConnection,
    _session_id: &SessionId,
    _method: Method,
    _params: P,
) -> Result<(RequestId, String), ClientError> {
    Err(ClientError::NetworkError(
        "Remote Computer Hub is disabled in this pure-local build".to_owned(),
    ))
}

pub(crate) fn try_send_request_on_drop<P: Serialize>(
    _connection: &HubConnection,
    _session_id: &SessionId,
    _method: Method,
    _params: P,
    _what: &'static str,
) {
}

pub(crate) fn resolve_attempt_reset_after(configured: Option<Duration>) -> Duration {
    configured.unwrap_or(Duration::from_secs(60))
}

pub(crate) fn host_is_loopback(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "::1"))
}

pub struct HubConnection {
    key: ConnKey,
    kind: ConnectionKind,
    demux: Arc<Demux>,
}

impl std::fmt::Debug for HubConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubConnection")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl HubConnection {
    pub async fn connect(_config: ConnectionConfig) -> Result<Arc<Self>, ClientError> {
        Err(ClientError::NetworkError(
            "Remote Computer Hub is disabled in this pure-local build".to_owned(),
        ))
    }

    pub fn key(&self) -> &ConnKey {
        &self.key
    }

    pub fn kind(&self) -> ConnectionKind {
        self.kind
    }

    pub(crate) fn actor_id(&self) -> usize {
        0
    }

    pub async fn connection_id(&self) -> Option<ConnectionId> {
        None
    }

    pub fn supports(&self, _capability: &str) -> Option<bool> {
        Some(false)
    }

    pub fn demux(&self) -> Arc<Demux> {
        Arc::clone(&self.demux)
    }

    pub(crate) fn take_early_notifications(&self) -> Option<broadcast::Receiver<Value>> {
        None
    }

    pub(crate) fn force_reconnect(&self) {}

    pub async fn await_shutdown(&self) {}

    pub fn request_shutdown(&self) {}

    pub fn track_session(&self, _session_id: SessionId) {}

    pub fn untrack_session(&self, _session_id: &SessionId) -> Option<u64> {
        None
    }

    pub(crate) fn record_session_bind(
        &self,
        _session_id: &SessionId,
        _params: SessionBindServerParams,
    ) {
    }

    pub(crate) fn forget_session_bind(
        &self,
        _session_id: &SessionId,
        _server_id: Option<&ServerId>,
    ) {
    }

    pub(crate) fn untrack_session_and_detach(&self, _session_id: &SessionId) -> bool {
        false
    }

    pub async fn call_request<P: Serialize>(
        &self,
        _request_id: RequestId,
        _request: &JsonRpcRequest<P>,
    ) -> Result<JsonRpcResponse, ClientError> {
        Err(ClientError::NetworkError(
            "Remote Computer Hub is disabled in this pure-local build".to_owned(),
        ))
    }

    pub async fn call_request_with_timeout<P: Serialize>(
        &self,
        _request_id: RequestId,
        _request: &JsonRpcRequest<P>,
        _timeout: Duration,
    ) -> Result<JsonRpcResponse, ClientError> {
        Err(ClientError::NetworkError(
            "Remote Computer Hub is disabled in this pure-local build".to_owned(),
        ))
    }

    pub async fn send_outbound(&self, _text: String) -> Result<(), ClientError> {
        Err(ClientError::NetworkError(
            "Remote Computer Hub is disabled in this pure-local build".to_owned(),
        ))
    }

    pub(crate) fn try_send_outbound(&self, _text: String) -> Result<(), ClientError> {
        Err(ClientError::NetworkError(
            "Remote Computer Hub is disabled in this pure-local build".to_owned(),
        ))
    }

    pub fn try_alloc_request_id(&self) -> Result<RequestId, ClientError> {
        Err(ClientError::NetworkError(
            "Remote Computer Hub is disabled in this pure-local build".to_owned(),
        ))
    }

    pub fn bound_session_count(&self) -> usize {
        0
    }

    pub async fn serve(
        &self,
        _session_id: SessionId,
        _params: ServeParams,
    ) -> Result<ServeResult, ClientError> {
        Err(ClientError::NetworkError(
            "Remote Computer Hub is disabled in this pure-local build".to_owned(),
        ))
    }
}
