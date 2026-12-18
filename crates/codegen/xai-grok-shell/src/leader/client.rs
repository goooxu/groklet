use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;

use super::transport::LeaderStream;
use tokio::io::{ReadHalf, WriteHalf};
use tokio::sync::{Mutex, mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;
use tracing::{debug, trace, warn};

use super::protocol::{
    ClientCapabilities, ClientMessage, ClientMode, ControlCommand, ControlPayload,
    LeaderCapabilities, ProtocolError, ServerMessage, read_message, write_message,
};
use crate::cpu_profile::ControlError;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const RECONNECT_DELAY: Duration = Duration::from_millis(100);
const MAX_RECONNECT_ATTEMPTS: u32 = 3;
/// Interval for sending keepalive pings to detect dead connections
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(30);
/// Bounds the wait for the server's registration response; without it a silent server hangs the client forever.
const REGISTRATION_RESPONSE_TIMEOUT: Duration = Duration::from_secs(10);
/// Timeout for waiting for `LeaderReady` after a `Registered { ready: false }`. The leader signals readiness right after its bounded sign-in (`STARTUP_AUTH_TIMEOUT`).
/// Prefetching models and settings runs off the readiness path, and the leader never opens a browser OAuth flow. So the timeout only needs to cover that bounded auth plus margin, matching the client connect ceiling.
const LEADER_READY_TIMEOUT: Duration = crate::http::MIN_CLIENT_CONNECT_TIMEOUT;

/// Reason the client disconnected from the leader server.
///
/// Exposed via a `watch` channel so callers (e.g., reconnection logic) can determine why the connection ended and decide whether to retry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisconnectReason {
    /// Connection is still alive (initial state).
    Connected,
    /// Server sent an explicit `Shutdown` message (planned shutdown, e.g., auto-update).
    LeaderShutdown,
    /// Connection closed without a shutdown message (crash, kill, network error).
    ConnectionLost,
    /// Client initiated the disconnect (called `cancel()`).
    ClientInitiated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaderRegistration {
    pub client_id: u64,
    pub leader_protocol_version: Option<u32>,
    pub leader_binary_version: Option<String>,
    pub leader_capabilities: Option<LeaderCapabilities>,
}

impl LeaderRegistration {
    /// Whether the connected leader advertises the `RelaunchForUpdate` control.
    pub fn supports_relaunch(&self) -> bool {
        self.leader_capabilities
            .as_ref()
            .is_some_and(|c| c.relaunch_v1)
    }
}

type ControlResponse = Result<ControlPayload, ControlError>;

/// Client-side handle for communicating with the leader server. The client maintains an IPC connection to the leader and provides send/receive channels for ACP messages.
/// It automatically handles registration and keepalive pings. When the connection ends, the reason is published to a `watch` channel accessible via [`disconnect_reason()`](Self::disconnect_reason).
/// Callers can use this to decide whether to attempt reconnection. If the server sent [`ServerMessage::ShuttingDown`] before closing, [`shutting_down_reason()`](Self::shutting_down_reason) returns the reason.
pub struct LeaderClient {
    outbound_tx: mpsc::UnboundedSender<ClientMessage>,
    acp_rx: mpsc::UnboundedReceiver<String>,
    pending_control: Arc<Mutex<HashMap<String, oneshot::Sender<ControlResponse>>>>,
    next_request_id: Arc<AtomicU64>,
    registration: LeaderRegistration,
    cancel: CancellationToken,
    disconnect_rx: watch::Receiver<DisconnectReason>,
    /// Last `ShuttingDown` reason received from the server.
    /// `None` means no `ShuttingDown` message has arrived yet (unplanned disconnect or still connected).
    shutting_down_rx: watch::Receiver<Option<super::protocol::ShutdownReason>>,
}

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("Connection failed after {0} attempts: {1}")]
    Connect(u32, std::io::Error),
    #[error("Protocol error: {0}")]
    Protocol(#[from] ProtocolError),
    #[error("Registration failed: {0}")]
    Registration(String),
    #[error("Connection timeout after {0:?}")]
    Timeout(Duration),
    #[error("Connection closed: leader server shut down or disconnected")]
    ConnectionClosed,
    #[error("Control response channel closed before a response was received")]
    ControlResponseDropped,
    #[error("Control command unsupported by connected leader: {0}")]
    UnsupportedControl(String),
}

impl LeaderClient {
    pub async fn connect(
        socket_path: PathBuf,
        client_type: &str,
        mode: ClientMode,
        capabilities: ClientCapabilities,
    ) -> Result<Self, ClientError> {
        let stream = connect_with_retry(&socket_path).await?;
        let (reader, writer) = tokio::io::split(stream);

        let (outbound_tx, outbound_rx) = mpsc::unbounded_channel();
        let (from_server_tx, from_server_rx) = mpsc::unbounded_channel();
        let pending_control = Arc::new(Mutex::new(HashMap::new()));
        let cancel = CancellationToken::new();
        let (disconnect_tx, disconnect_rx) = watch::channel(DisconnectReason::Connected);
        // Tracks the most recent ShuttingDown reason from the server; None means none has been seen
        let (shutting_down_tx, shutting_down_rx) =
            watch::channel::<Option<super::protocol::ShutdownReason>>(None);
        let (registration, _leader_ready_at_registration) = register(
            writer,
            reader,
            client_type,
            mode,
            capabilities,
            outbound_rx,
            from_server_tx,
            pending_control.clone(),
            cancel.clone(),
            disconnect_tx,
            shutting_down_tx,
        )
        .await?;
        debug!(
            client_id = registration.client_id,
            ?mode,
            "Connected to leader"
        );

        Ok(Self {
            outbound_tx,
            acp_rx: from_server_rx,
            pending_control,
            next_request_id: Arc::new(AtomicU64::new(1)),
            registration,
            cancel,
            disconnect_rx,
            shutting_down_rx,
        })
    }

    /// `None`: no `ShuttingDown` has arrived yet (still connected, or the server closed without a planned shutdown announcement).
    /// `Some(reason)`: the server announced a planned shutdown with this reason.
    /// Use this to distinguish e.g. `AutoUpdate` (safe to reconnect immediately) from `Manual` (may indicate a deliberate stop).
    pub fn shutting_down_reason(&self) -> watch::Receiver<Option<super::protocol::ShutdownReason>> {
        self.shutting_down_rx.clone()
    }

    /// Send an ACP message payload to the leader server.
    ///
    /// Returns an error if the connection has been closed.
    pub fn send(&self, payload: String) -> Result<(), ClientError> {
        self.outbound_tx
            .send(ClientMessage::Acp { payload })
            .map_err(|_| ClientError::ConnectionClosed)
    }

    pub async fn send_control(
        &self,
        command: ControlCommand,
    ) -> Result<Result<ControlPayload, ControlError>, ClientError> {
        let protocol_version = self.registration.leader_protocol_version.ok_or_else(|| {
            ClientError::UnsupportedControl(
                "leader is legacy and does not advertise protocol metadata".into(),
            )
        })?;
        if protocol_version != super::protocol::LEADER_PROTOCOL_VERSION {
            return Err(ClientError::UnsupportedControl(format!(
                "leader uses unsupported protocol version {}",
                protocol_version
            )));
        }
        let capabilities = self
            .registration
            .leader_capabilities
            .as_ref()
            .ok_or_else(|| {
                ClientError::UnsupportedControl(
                    "leader did not advertise capabilities metadata".into(),
                )
            })?;
        if !capabilities.control_v1 {
            return Err(ClientError::UnsupportedControl(
                "leader does not advertise control_v1 support".into(),
            ));
        }

        let request_id = self
            .next_request_id
            .fetch_add(1, Ordering::Relaxed)
            .to_string();
        let (tx, rx) = oneshot::channel();
        self.pending_control
            .lock()
            .await
            .insert(request_id.clone(), tx);

        if self
            .outbound_tx
            .send(ClientMessage::Control {
                request_id: request_id.clone(),
                command,
            })
            .is_err()
        {
            self.pending_control.lock().await.remove(&request_id);
            return Err(ClientError::ConnectionClosed);
        }

        rx.await.map_err(|_| ClientError::ControlResponseDropped)
    }

    pub async fn recv(&mut self) -> Option<String> {
        self.acp_rx.recv().await
    }

    pub fn registration(&self) -> &LeaderRegistration {
        &self.registration
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    /// Get a receiver for the disconnect reason. The initial value is [`DisconnectReason::Connected`]. When the connection ends, the value changes to the specific reason (shutdown, lost, or client-initiated).
    /// Callers can use `changed().await` to wait for disconnection, or `borrow()` to check the current state.
    pub fn disconnect_reason(&self) -> watch::Receiver<DisconnectReason> {
        self.disconnect_rx.clone()
    }

    pub fn into_channels(
        self,
    ) -> (
        mpsc::UnboundedSender<String>,
        mpsc::UnboundedReceiver<String>,
    ) {
        let outbound = self.outbound_tx;
        let acp_rx = self.acp_rx;
        let (acp_tx, mut local_rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(payload) = local_rx.recv().await {
                if outbound.send(ClientMessage::Acp { payload }).is_err() {
                    break;
                }
            }
        });
        (acp_tx, acp_rx)
    }

    /// Decompose into raw channels plus the disconnect reason receiver.
    ///
    /// Like [`into_channels()`](Self::into_channels) but also returns the disconnect watch so the caller can observe why the connection ended.
    pub(crate) fn into_channels_with_disconnect(
        self,
    ) -> (
        mpsc::UnboundedSender<String>,
        mpsc::UnboundedReceiver<String>,
        watch::Receiver<DisconnectReason>,
    ) {
        let outbound = self.outbound_tx;
        let acp_rx = self.acp_rx;
        let disconnect_rx = self.disconnect_rx;
        let (acp_tx, mut local_rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(payload) = local_rx.recv().await {
                if outbound.send(ClientMessage::Acp { payload }).is_err() {
                    break;
                }
            }
        });
        (acp_tx, acp_rx, disconnect_rx)
    }
}

async fn connect_with_retry<P: AsRef<Path>>(socket_path: P) -> Result<LeaderStream, ClientError> {
    let mut attempts = 0;
    loop {
        match tokio::time::timeout(CONNECT_TIMEOUT, LeaderStream::connect(socket_path.as_ref()))
            .await
        {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(_)) if attempts < MAX_RECONNECT_ATTEMPTS => {
                attempts += 1;
                debug!(
                    attempt = attempts,
                    max = MAX_RECONNECT_ATTEMPTS,
                    "Connection failed, retrying"
                );
                tokio::time::sleep(RECONNECT_DELAY).await;
            }
            Ok(Err(e)) => return Err(ClientError::Connect(attempts + 1, e)),
            Err(_) => {
                return Err(ClientError::Timeout(CONNECT_TIMEOUT));
            }
        }
    }
}

async fn register(
    mut writer: WriteHalf<LeaderStream>,
    mut reader: ReadHalf<LeaderStream>,
    client_type: &str,
    mode: ClientMode,
    capabilities: ClientCapabilities,
    mut outbound_rx: mpsc::UnboundedReceiver<ClientMessage>,
    from_server_tx: mpsc::UnboundedSender<String>,
    pending_control: Arc<Mutex<HashMap<String, oneshot::Sender<ControlResponse>>>>,
    cancel: CancellationToken,
    disconnect_tx: watch::Sender<DisconnectReason>,
    shutting_down_tx: watch::Sender<Option<super::protocol::ShutdownReason>>,
) -> Result<(LeaderRegistration, bool), ClientError> {
    write_message(
        &mut writer,
        &ClientMessage::Register {
            client_type: client_type.into(),
            mode,
            capabilities,
        },
    )
    .await?;

    // Wait for confirmation with timeout to prevent indefinite hangs
    let response: ServerMessage = match tokio::time::timeout(
        REGISTRATION_RESPONSE_TIMEOUT,
        read_message(&mut reader),
    )
    .await
    {
        Ok(Ok(msg)) => msg,
        Ok(Err(e)) => return Err(e.into()),
        Err(_) => {
            return Err(ClientError::Timeout(REGISTRATION_RESPONSE_TIMEOUT));
        }
    };
    let (registration, leader_ready_at_registration) = match response {
        ServerMessage::Registered {
            client_id,
            ready,
            leader_protocol_version,
            leader_binary_version,
            leader_capabilities,
        } => (
            LeaderRegistration {
                client_id,
                leader_protocol_version,
                leader_binary_version,
                leader_capabilities,
            },
            ready,
        ),
        ServerMessage::Error { message, .. } => {
            return Err(ClientError::Registration(message));
        }
        _ => return Err(ClientError::Registration("Unexpected response".into())),
    };

    let client_id = registration.client_id;

    // If the leader was still initialising at registration time, block here until it signals `LeaderReady`
    // `connect_or_spawn` then only returns once the leader can forward ACP traffic
    // Callers never need retry logic for `leader_starting` errors on their initial `initialize` request
    if !leader_ready_at_registration {
        debug!(
            client_id,
            "Waiting for LeaderReady (leader still initialising)"
        );
        let ready_msg = tokio::time::timeout(LEADER_READY_TIMEOUT, read_message(&mut reader)).await;
        match ready_msg {
            Ok(Ok(ServerMessage::LeaderReady)) => {
                debug!(client_id, "Received LeaderReady; proceeding");
            }
            Ok(Ok(ServerMessage::Shutdown)) | Ok(Err(ProtocolError::ConnectionClosed)) => {
                // Leader startup failed (auth error, crash, etc.).
                return Err(ClientError::ConnectionClosed);
            }
            Ok(Ok(ServerMessage::ShuttingDown { .. })) => {
                // ShuttingDown precedes Shutdown; read one more message to confirm
                match read_message(&mut reader).await {
                    Ok(ServerMessage::Shutdown) | Err(ProtocolError::ConnectionClosed) => {
                        return Err(ClientError::ConnectionClosed);
                    }
                    _ => return Err(ClientError::ConnectionClosed),
                }
            }
            Ok(Ok(other)) => {
                warn!(?other, "Unexpected message while waiting for LeaderReady");
                return Err(ClientError::Registration(
                    "Unexpected message while waiting for leader readiness".into(),
                ));
            }
            Ok(Err(e)) => return Err(e.into()),
            Err(_) => return Err(ClientError::Timeout(LEADER_READY_TIMEOUT)),
        }
    }

    // Spawn read/write tasks
    let cancel_read = cancel.clone();
    let disconnect_tx_read = disconnect_tx.clone();
    let pending_control_read = pending_control.clone();
    tokio::spawn(async move {
        let reason = loop {
            tokio::select! {
                biased;
                _ = cancel_read.cancelled() => break DisconnectReason::ClientInitiated,
                msg_result = read_message::<_, ServerMessage>(&mut reader) => {
                    match msg_result {
                        Ok(ServerMessage::Acp { payload }) => {
                            if from_server_tx.send(payload).is_err() {
                                break DisconnectReason::ClientInitiated;
                            }
                        }
                        Ok(ServerMessage::ControlResult { request_id, result }) => {
                            if let Some(tx) = pending_control_read.lock().await.remove(&request_id) {
                                let _ = tx.send(result);
                            }
                        }
                        Ok(ServerMessage::Pong) => {
                            trace!("Received keepalive pong from server");
                        }
                        Ok(ServerMessage::ShuttingDown { reason, delay_ms }) => {
                            warn!(?reason, delay_ms, "Leader server shutting down (advance notice)");
                            // Cache the reason so callers can tell AutoUpdate from Manual shutdowns without inspecting the ACP stream
                            let _ = shutting_down_tx.send(Some(reason));
                            // Don't break yet; wait for the actual Shutdown message
                            // Callers watching disconnect_rx will see LeaderShutdown when the Shutdown message arrives
                        }
                        Ok(ServerMessage::Shutdown) => {
                            warn!("Leader server shutdown received");
                            break DisconnectReason::LeaderShutdown;
                        }
                        Ok(ServerMessage::Registered { client_id, .. }) => {
                            warn!(client_id, "Unexpected Registered message after initial registration");
                        }
                        Ok(ServerMessage::LeaderReady) => {
                            // Benign: can arrive if readiness transitions between the borrow-check and the wait_for in run_client_session
                            // Safe to ignore here; ACP is already forwarding
                            trace!("Received LeaderReady after connect (already ready)");
                        }
                        Ok(ServerMessage::Error { code, message }) => {
                            warn!(code, message, "Server error received");
                        }
                        Err(ProtocolError::ConnectionClosed) => {
                            debug!("Connection closed by server");
                            break DisconnectReason::ConnectionLost;
                        }
                        Err(e) => {
                            warn!(error = %e, "Read error on IPC connection");
                            break DisconnectReason::ConnectionLost;
                        }
                    }
                }
            }
        };
        debug!(?reason, "Client read loop ended");
        pending_control_read.lock().await.clear();
        let _ = disconnect_tx_read.send(reason);
    });

    // Write task with keepalive pings
    tokio::spawn(async move {
        let mut keepalive = tokio::time::interval(KEEPALIVE_INTERVAL);
        // Don't send immediately
        keepalive.tick().await;

        let reason = loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    let _ = write_message(&mut writer, &ClientMessage::Disconnect).await;
                    break DisconnectReason::ClientInitiated;
                }
                Some(msg) = outbound_rx.recv() => {
                    if write_message(&mut writer, &msg).await.is_err() {
                        break DisconnectReason::ConnectionLost;
                    }
                }
                _ = keepalive.tick() => {
                    trace!("Sending keepalive ping to server");
                    if write_message(&mut writer, &ClientMessage::Ping).await.is_err() {
                        debug!("Failed to send keepalive ping, connection may be dead");
                        break DisconnectReason::ConnectionLost;
                    }
                }
            }
        };
        // Only set if the read loop hasn't already set a more specific reason
        // LeaderShutdown is more informative than ConnectionLost from a write failure caused by the socket already closing
        if *disconnect_tx.borrow() == DisconnectReason::Connected {
            let _ = disconnect_tx.send(reason);
        }
    });

    Ok((registration, leader_ready_at_registration))
}

