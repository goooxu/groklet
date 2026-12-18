//! Session-actor side `StatusDispatcher` for MCP client events.
//!
//! Receives [`xai_grok_mcp::servers::McpClientEvent`]s emitted by:
//! - per-client transport-liveness watchers ([`xai_grok_mcp::liveness`]),
//! - the [`xai_grok_mcp::servers::GrokClientHandler`] (server-pushed `tools/list_changed` and `resources/list_changed`),
//! - the `ensure_initialized` success/failure path,
//! - the session MCP config diff path (`UpdateMcpServers` / toggle).
//!
//! Coalesces events in a **50 ms tumbling window** keyed by `(server_name, McpClientEventKind)`.
//! Two events with the same key collapse into the latest one.
//! An MCP server bursting 100 `tools/list_changed` notifications inside 10 ms produces exactly one ACP push.
//!
//! Each surviving entry is emitted as an ACP [`agent_client_protocol::ExtNotification`] with method `x.ai/mcp/server_status`.
//! The payload schema is defined by [`McpServerStatusPayload`].
//!
//! ## Contract
//!
//! - `ConfigDiff` is fanned out per-server, **not** stored as a single event in the buffer.
//! - After a flush, the dispatcher hands each `TransportClosed` / `HandshakeFailed` key to [`crate::session::mcp_restart::maybe_schedule_restart`].
//!   That gate applies the stdio-only, shutting-down, and configured-and-enabled guard rails.
//!   When they pass it spawns the bounded [`crate::session::mcp_restart::auto_restart_stdio`] task.
//!   The dispatcher itself only coalesces and pushes.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol as acp;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex as TokioMutex;
use tokio::sync::mpsc::UnboundedReceiver;
use xai_grok_mcp::servers::{
    McpClientEvent, McpClientEventKind, McpServerName, McpState, mcp_server_name, mcp_transport_str,
};

use crate::extensions::mcp::{MANAGED_GATEWAY_ENTRY_PREFIX, McpServerSource};

/// Tumbling-window coalescing period. See module doc.
pub(crate) const COALESCE_WINDOW: Duration = Duration::from_millis(50);

/// Method name for the ACP push.
pub const SERVER_STATUS_METHOD: &str = "x.ai/mcp/server_status";

/// JSON payload pushed over ACP. Fields written in camelCase per ACP convention.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpServerStatusPayload {
    pub session_id: String,
    /// MCP server name (`managed_gateway:linear`, `github`, ...).
    pub name: String,
    /// `managed` for gateway catalog ids (`managed_gateway:*`), else `local`.
    pub source: McpServerSource,
    pub status: McpServerStatus,
    pub reason: McpServerStatusReason,
    /// Optional human-readable detail.
    /// Passes the full handshake / transport error reason to the UI verbatim (no sanitization or truncation) so failures are easy to debug.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Reserved for future use; always `null` today.
    /// It may later carry the post-restart tool list so the client can re-render without a follow-up `mcp/list` round-trip.
    pub tools: Option<serde_json::Value>,
}

/// Status enum sent on the wire. Lowercase serialization to match the existing pager `McpSessionStatus` family.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum McpServerStatus {
    /// Client is in [`xai_grok_mcp::servers::ClientStateKind::Ready`] and the transport is healthy.
    Ready,
    /// Per-server handshake is in flight, or a restart is being debounced.
    Initializing,
    /// Transport closed, handshake failed, or the server is disabled/unconfigured.
    Unavailable,
    /// OAuth required but not yet acquired.
    NeedsAuth,
}

/// Reason a status delta was emitted. Lowercase, snake_case serialization to keep the wire schema stable.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum McpServerStatusReason {
    TransportClosed,
    HandshakeFailed,
    ConfigAdded,
    ConfigRemoved,
    ConfigChanged,
    Disabled,
    AuthExpired,
    /// First-time successful handshake (a new server transitioned from `Initializing` to `Ready`).
    /// Every `McpClientEvent::Ready` maps to this reason.
    Initialized,
    /// A watcher fired `TransportClosed`, the auto-restart path re-handshook, and the new handshake succeeded.
    RestartSucceeded,
    /// The auto-restart path exhausted retries.
    RestartFailed,
    /// Old leaders still emit this after reactive reauth. Not produced anymore.
    ManagedTokenRefreshed,
}

/// Live managed connectors are gateway catalog rows (`managed_gateway:*`); everything else is local.
pub(crate) fn classify_source(name: &str) -> McpServerSource {
    if name.starts_with(MANAGED_GATEWAY_ENTRY_PREFIX) {
        McpServerSource::Managed
    } else {
        McpServerSource::Local
    }
}

/// The auto-restart task consults this set before respawning.
/// A `TransportClosed` that arrives *because* the dispatcher's `kill_on_drop` killed the child must NOT resurrect a server the user just deleted.
/// `flush_window` is the only writer: `ConfigRemoved` marks, `Ready` clears, and nothing expires entries, so a removed server stays marked for good.
#[derive(Default)]
pub(crate) struct ShutdownState {
    shutting_down: HashSet<McpServerName>,
    /// Servers with an `auto_restart_stdio` task currently in flight.
    /// A second `TransportClosed` / `HandshakeFailed` arriving while the first respawn is mid-backoff or mid-handshake is short-circuited.
    /// A duplicate task would race on `start_mcp_server` and `owned_clients.insert`, orphaning an stdio child.
    in_flight_restart: HashSet<McpServerName>,
}

impl ShutdownState {
    pub(crate) fn mark(&mut self, name: McpServerName) {
        self.shutting_down.insert(name);
    }
    /// Used by the auto-restart task: when `true`, skip respawn because the session is tearing the client down on purpose (config diff / toggle-off).
    pub(crate) fn is_shutting_down(&self, name: &str) -> bool {
        self.shutting_down.contains(name)
    }
    pub(crate) fn forget(&mut self, name: &str) {
        self.shutting_down.remove(name);
    }

    /// Atomically claim the in-flight restart slot for `name`.
    pub(crate) fn begin_restart(&mut self, name: McpServerName) -> bool {
        self.in_flight_restart.insert(name)
    }
    /// Release the in-flight restart claim taken by [`Self::begin_restart`].
    pub(crate) fn end_restart(&mut self, name: &str) {
        self.in_flight_restart.remove(name);
    }
}

/// The dispatcher loop writes: `mark` / `forget` from `flush_window`.
/// The auto-restart actions read: `is_shutting_down` from `mcp_restart::auto_restart_stdio`.
/// `std::sync::Mutex` is sufficient because every caller acquires the lock synchronously and holds it only for a `HashSet` insert / lookup.
pub(crate) type SharedShutdownState = Arc<std::sync::Mutex<ShutdownState>>;

pub(crate) fn new_shutdown_state() -> SharedShutdownState {
    Arc::new(std::sync::Mutex::new(ShutdownState::default()))
}

/// Several closes in one window could make the last-write-wins collapse discard the id that matches the registered client.
/// `closed` therefore accumulates every close identity per server.
#[derive(Default)]
pub(crate) struct CoalescedWindow {
    /// Last-write-wins per `(server, kind)`, the wire-push dedup.
    pub buf: HashMap<(McpServerName, McpClientEventKind), McpClientEvent>,
    /// All `TransportClosed` client identities per server seen in the window.
    pub closed: HashMap<McpServerName, HashSet<u64>>,
    pub completes: Vec<(McpServerName, String)>,
}

/// Coalesce the buffered events for one window flush.
/// Public so unit tests can exercise the coalescing logic without spinning up the full dispatcher task.
pub(crate) async fn collect_window(
    rx: &mut UnboundedReceiver<McpClientEvent>,
    window: Duration,
) -> Option<CoalescedWindow> {
    let first = rx.recv().await?;
    let mut win = CoalescedWindow::default();
    insert_event(&mut win, first);

    let deadline = tokio::time::Instant::now() + window;
    loop {
        match tokio::time::timeout_at(deadline, rx.recv()).await {
            Ok(Some(ev)) => insert_event(&mut win, ev),
            // Channel closed: stop collecting; the dispatcher loop will see `None` on its next `rx.recv()` and exit
            Ok(None) => break,
            // Window deadline reached.
            Err(_) => break,
        }
    }

    Some(win)
}

/// Fans `ConfigDiff` out into per-server `McpClientEvent::ConfigAdded` / `ConfigRemoved` entries.
/// The rest of the pipeline then only handles per-server entries.
fn insert_event(win: &mut CoalescedWindow, ev: McpClientEvent) {
    match ev {
        McpClientEvent::ConfigDiff { added, removed } => {
            for name in added {
                win.buf.insert(
                    (name.clone(), McpClientEventKind::ConfigAdded),
                    McpClientEvent::ConfigAdded { server: name },
                );
            }
            for name in removed {
                win.buf.insert(
                    (name.clone(), McpClientEventKind::ConfigRemoved),
                    McpClientEvent::ConfigRemoved { server: name },
                );
            }
        }
        McpClientEvent::ElicitationComplete {
            server,
            elicitation_id,
        } => {
            win.completes.push((server, elicitation_id));
        }
        ev => {
            if let McpClientEvent::TransportClosed { server, client_id } = &ev {
                win.closed
                    .entry(server.clone())
                    .or_default()
                    .insert(*client_id);
            }
            let kind = kind_of(&ev);
            // server_name() returns None only for ConfigDiff, which is handled above
            // The unwrap_or is defensive: a future payload-less variant gets a deterministic key string rather than a panic
            let server = ev.server_name().unwrap_or("").to_string();
            win.buf.insert((server, kind), ev);
        }
    }
}

/// Used as the second half of the coalescing key.
fn kind_of(ev: &McpClientEvent) -> McpClientEventKind {
    match ev {
        McpClientEvent::TransportClosed { .. } => McpClientEventKind::TransportClosed,
        McpClientEvent::HandshakeFailed { .. } => McpClientEventKind::HandshakeFailed,
        McpClientEvent::ToolsChanged { .. } => McpClientEventKind::ToolsChanged,
        McpClientEvent::ResourcesChanged { .. } => McpClientEventKind::ResourcesChanged,
        McpClientEvent::ElicitationComplete { .. } => McpClientEventKind::ElicitationComplete,
        McpClientEvent::Ready { .. } => McpClientEventKind::Ready,
        McpClientEvent::ConfigAdded { .. } => McpClientEventKind::ConfigAdded,
        McpClientEvent::ConfigRemoved { .. } => McpClientEventKind::ConfigRemoved,
        McpClientEvent::ConfigDiff { .. } => {
            unreachable!(
                "ConfigDiff is fanned out into ConfigAdded/ConfigRemoved by insert_event before kind_of is called"
            )
        }
    }
}

pub(crate) fn build_payload(
    session_id: &str,
    key: &(McpServerName, McpClientEventKind),
    event: &McpClientEvent,
) -> McpServerStatusPayload {
    let (server, kind) = key;
    let source = classify_source(server);

    let (status, reason, detail) = match (kind, event) {
        (McpClientEventKind::TransportClosed, _) => (
            McpServerStatus::Unavailable,
            McpServerStatusReason::TransportClosed,
            None,
        ),
        (McpClientEventKind::HandshakeFailed, McpClientEvent::HandshakeFailed { reason, .. }) => {
            let detail = reason.clone();
            (
                McpServerStatus::Unavailable,
                McpServerStatusReason::HandshakeFailed,
                Some(detail),
            )
        }
        (McpClientEventKind::HandshakeFailed, _) => (
            McpServerStatus::Unavailable,
            McpServerStatusReason::HandshakeFailed,
            None,
        ),
        (McpClientEventKind::ToolsChanged, _) => (
            McpServerStatus::Ready,
            McpServerStatusReason::ConfigChanged,
            None,
        ),
        (McpClientEventKind::ElicitationComplete, _) => {
            unreachable!("ElicitationComplete is diverted into win.completes by insert_event")
        }
        (McpClientEventKind::ResourcesChanged, _) => (
            McpServerStatus::Ready,
            McpServerStatusReason::ConfigChanged,
            None,
        ),
        // `Ready` is only emitted from the first-time `ensure_initialized` path
        // Map it to `Initialized`, NOT `RestartSucceeded` (which is reserved for the auto-restart code path)
        (McpClientEventKind::Ready, _) => (
            McpServerStatus::Ready,
            McpServerStatusReason::Initialized,
            None,
        ),
        (McpClientEventKind::ConfigAdded, _) => (
            McpServerStatus::Initializing,
            McpServerStatusReason::ConfigAdded,
            None,
        ),
        (McpClientEventKind::ConfigRemoved, _) => (
            McpServerStatus::Unavailable,
            McpServerStatusReason::ConfigRemoved,
            None,
        ),
    };

    McpServerStatusPayload {
        session_id: session_id.to_string(),
        name: server.clone(),
        source,
        status,
        reason,
        detail,
        tools: None,
    }
}

/// update `shutting_down` for `ConfigRemoved` / `Ready` keys.
/// emit one ACP `x.ai/mcp/server_status` push per surviving buffer entry, via the provided gateway.
/// Failures are logged and dropped; the dispatcher must not block the session actor.
pub(crate) fn flush_window(
    session_id: &str,
    buf: HashMap<(McpServerName, McpClientEventKind), McpClientEvent>,
    shutdown: &SharedShutdownState,
    gateway: &xai_acp_lib::AcpAgentGatewaySender,
) {
    // Recover from poisoning rather than cascade-panicking: `flush_window` does non-trivial work under this lock
    // A single panic while holding it would otherwise turn every future restart-task check and dispatcher window into a panic
    // The `HashSet` state remains coherent across a panic (no half-updated invariant), so `into_inner()` is safe
    let mut shutdown_guard = shutdown.lock().unwrap_or_else(|e| e.into_inner());
    for (key, event) in buf {
        let (server, kind) = &key;
        // ONLY `ConfigRemoved` marks `shutting_down`: the mark signals user intent (config removed / toggled off), not transport death `run_dispatcher` feeds every `TransportClosed` key into `maybe_schedule_restart`.
        // Marking on `TransportClosed` would therefore classify every stdio crash as an intentional shutdown, and auto-restart would never fire.
        // `Ready` clears the mark: a server that just (re-)handshook is back, so future events on it are processed normally.
        match kind {
            McpClientEventKind::ConfigRemoved => {
                shutdown_guard.mark(server.clone());
            }
            McpClientEventKind::Ready => {
                shutdown_guard.forget(server);
            }
            _ => {}
        }

        let payload = build_payload(session_id, &key, &event);
        let raw = match serde_json::value::to_raw_value(&payload) {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(server = %server, error = %e, "failed to serialize mcp/server_status");
                continue;
            }
        };
        gateway
            .forward_fire_and_forget(acp::ExtNotification::new(SERVER_STATUS_METHOD, raw.into()));
    }
}

fn flush_elicitation_completes(
    session_id: &str,
    completes: Vec<(McpServerName, String)>,
    gateway: &xai_acp_lib::AcpAgentGatewaySender,
) {
    for (server, elicitation_id) in completes {
        let payload = xai_grok_tools::mcp_elicitation::McpElicitCompletePayload {
            session_id: session_id.to_string(),
            elicitation_id,
            server_name: Some(server.clone()),
        };
        match serde_json::value::to_raw_value(&payload) {
            Ok(raw) => {
                gateway.forward_fire_and_forget(acp::ExtNotification::new(
                    xai_grok_mcp::wire::MCP_ELICIT_COMPLETE,
                    raw.into(),
                ));
            }
            Err(e) => {
                tracing::warn!(
                    server = %server,
                    error = %e,
                    "failed to serialize mcp/elicit_complete"
                );
            }
        }
    }
}

/// A server with one or more `TransportClosed` ids in the window.
/// Produced by [`collect_close_candidates`] and consumed by [`drop_dead_clients`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeadClient {
    pub server: McpServerName,
    /// Every `TransportClosed` client id observed for this server in the window.
    /// Eviction fires when the registered client's id is in this set.
    pub closed: HashSet<u64>,
}

/// [`drop_dead_clients`] then evicts only the ones whose registered client id actually matches a close.
/// Only stdio `TransportClosed` participates.
/// An entry still present at flush time can therefore only be a freshly-handshook replacement from a remove and re-add.
pub(crate) fn collect_close_candidates(
    win: &CoalescedWindow,
    http_servers: &HashSet<McpServerName>,
) -> Vec<DeadClient> {
    win.closed
        .iter()
        .filter(|(server, _)| !http_servers.contains(*server))
        .map(|(server, closed)| DeadClient {
            server: server.clone(),
            closed: closed.clone(),
        })
        .collect()
}

/// Names eligible for in-place HTTP recovery: enabled HTTP/SSE config entries.
/// MUST match the recovery gate (`SessionActor::is_http_server_configured`).
/// If the two predicates diverge, a disabled HTTP server still in `configs` is kept here (not evicted) yet rejected by the gate (not recovered).
pub(crate) fn recoverable_http_servers(
    configs: &[acp::McpServer],
    disabled: &HashSet<String>,
) -> HashSet<McpServerName> {
    configs
        .iter()
        .filter(|c| {
            matches!(
                c,
                acp::McpServer::Http(acp::McpServerHttp { .. })
                    | acp::McpServer::Sse(acp::McpServerSse { .. })
            )
        })
        .map(|c| mcp_server_name(c).to_string())
        .filter(|name| !disabled.contains(name))
        .collect()
}

/// Server names with a `TransportClosed` event whose transport is HTTP.
/// These are the candidates for in-place HTTP recovery, kept (not evicted) by [`collect_close_candidates`].
pub(crate) fn collect_http_transport_closed(
    buf: &HashMap<(McpServerName, McpClientEventKind), McpClientEvent>,
    http_servers: &HashSet<McpServerName>,
) -> Vec<McpServerName> {
    buf.keys()
        .filter(|(server, kind)| {
            matches!(kind, McpClientEventKind::TransportClosed) && http_servers.contains(server)
        })
        .map(|(server, _)| server.clone())
        .collect()
}

/// Drop dead clients from `McpState::owned_clients`.
/// A close for id N must not evict a replacement (id M ≠ N) registered under the same name while the event sat in the coalesce window.
/// The caller must strip those buffered entries so a stale event is fully inert: no `unavailable` push, no disconnect span, no spurious restart.
pub(crate) async fn drop_dead_clients(
    mcp_state: &Arc<TokioMutex<McpState>>,
    dead: &[DeadClient],
) -> Vec<McpServerName> {
    let mut stale = Vec::new();
    if dead.is_empty() {
        return stale;
    }
    let mut state = mcp_state.lock().await;
    for d in dead {
        let Some(current) = state.owned_clients.get(&d.server) else {
            // Nothing registered: nothing to evict, and the death status is still accurate, so don't mark stale
            continue;
        };
        if d.closed.contains(&current.client_id()) {
            state.owned_clients.remove(&d.server);
            tracing::info!(
                server = %d.server,
                closed_ids = ?d.closed,
                "mcp status dispatcher dropped dead client from owned_clients",
            );
        } else {
            stale.push(d.server.clone());
            tracing::info!(
                server = %d.server,
                closed_ids = ?d.closed,
                current_client_id = current.client_id(),
                "mcp status dispatcher: stale TransportClosed for a replaced client, keeping current client",
            );
        }
    }
    stale
}

/// Spawned via `tokio::task::spawn_local` from the session actor's LocalSet (the gateway is `!Send`, so this MUST run on a LocalSet).
/// `drop_dead_clients`: remove `TransportClosed` entries from [`McpState::owned_clients`] BEFORE pushing status notifications.
/// Skipped entirely when `restart_actions` is `None`.
pub(crate) async fn run_dispatcher(
    session_id: String,
    mut rx: UnboundedReceiver<McpClientEvent>,
    gateway: xai_acp_lib::AcpAgentGatewaySender,
    mcp_state: Arc<TokioMutex<McpState>>,
    shutdown: SharedShutdownState,
    restart_actions: Option<Rc<dyn crate::session::mcp_restart::RestartActions>>,
    cwd: std::path::PathBuf,
) {
    // Cancellation source for spawned `auto_restart_stdio` tasks.
    // The dispatcher exiting (channel closed) means the session is shutting down, so we cancel.
    // An in-flight backoff sleep then aborts promptly instead of running for up to 21s and pushing status through a gateway that is tearing down.
    let restart_cancel = tokio_util::sync::CancellationToken::new();
    loop {
        let Some(mut win) = collect_window(&mut rx, COALESCE_WINDOW).await else {
            tracing::debug!(
                session_id = %session_id,
                "mcp status dispatcher channel closed; exiting",
            );
            break;
        };
        let completes = std::mem::take(&mut win.completes);
        // Completes are independent fire-and-forget notifications, so they flush here regardless of whether any status entries survive below
        flush_elicitation_completes(&session_id, completes, &gateway);
        if win.buf.is_empty() {
            continue;
        }
        let has_transport_closed = win
            .buf
            .keys()
            .any(|(_, k)| matches!(k, McpClientEventKind::TransportClosed));
        let has_config_removed = win
            .buf
            .keys()
            .any(|(_, k)| matches!(k, McpClientEventKind::ConfigRemoved));

        // Classify each configured server's transport (single lock).
        // `http_servers` decides recover-in-place vs evict; `transport_map` feeds the disconnect telemetry below `recoverable_http_servers` excludes disabled names so it stays in lockstep with the recovery gate.
        // Otherwise a disabled HTTP server would be neither evicted nor recovered.
        let (http_servers, transport_map): (
            HashSet<McpServerName>,
            HashMap<McpServerName, &'static str>,
        ) = if has_transport_closed || has_config_removed {
            let disabled = crate::util::config::disabled_mcp_server_names(&cwd);
            let state = mcp_state.lock().await;
            let http = recoverable_http_servers(&state.configs, &disabled);
            let tmap = state
                .configs
                .iter()
                .map(|c| (mcp_server_name(c).to_string(), mcp_transport_str(c)))
                .collect();
            (http, tmap)
        } else {
            (HashSet::new(), HashMap::new())
        };

        // Evict dead stdio clients, gated on client identity (see [`collect_close_candidates`])
        // HTTP `TransportClosed` clients are KEPT for in-place recovery
        // `ConfigRemoved` is not evicted here (the config diff already dropped the old client)
        let dead = collect_close_candidates(&win, &http_servers);
        let stale = drop_dead_clients(&mcp_state, &dead).await;
        // Strip stale closes BEFORE the restart-key capture, the disconnect telemetry, and the status flush below
        // The healthy replacement is then neither reported unavailable nor respawned
        for server in &stale {
            win.buf
                .remove(&(server.clone(), McpClientEventKind::TransportClosed));
        }
        let buf = win.buf;
        if buf.is_empty() {
            continue;
        }
        // Capture restart/recovery candidates BEFORE flush_window consumes `buf` so we don't need to clone events
        //
        // stdio respawn: `TransportClosed` (non-HTTP) and `HandshakeFailed`
        let restart_keys: Vec<(McpServerName, McpClientEventKind)> = if restart_actions.is_some() {
            buf.keys()
                .filter(|(server, k)| match k {
                    McpClientEventKind::TransportClosed => !http_servers.contains(server),
                    McpClientEventKind::HandshakeFailed => true,
                    _ => false,
                })
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        // in-place HTTP recovery: `TransportClosed` for HTTP servers.
        let http_recover: Vec<McpServerName> = if restart_actions.is_some() {
            collect_http_transport_closed(&buf, &http_servers)
        } else {
            Vec::new()
        };

        // Runtime disconnect spans (status=disconnected), enriched with transport and scope from the live config, data flush_window can't reach
        // Emitted before flush_window consumes `buf`
        if has_transport_closed {
            for (server, kind) in buf.keys() {
                if matches!(kind, McpClientEventKind::TransportClosed) {
                    crate::session::telemetry::emit_mcp_connection_span(
                        "disconnected",
                        server.as_str(),
                        transport_map
                            .get(server.as_str())
                            .copied()
                            .unwrap_or("unknown"),
                        crate::util::config::mcp_server_scope(server, &cwd),
                        None,
                        None,
                        None,
                    );
                }
            }
        }
        flush_window(&session_id, buf, &shutdown, &gateway);
        if let Some(actions) = restart_actions.as_ref() {
            for (server, kind) in restart_keys {
                let _ = crate::session::mcp_restart::maybe_schedule_restart(
                    Rc::clone(actions),
                    session_id.clone(),
                    server,
                    kind,
                    restart_cancel.clone(),
                )
                .await;
            }
            for server in http_recover {
                let _ = crate::session::mcp_restart::maybe_schedule_http_recovery(
                    Rc::clone(actions),
                    server,
                    restart_cancel.clone(),
                )
                .await;
            }
        }
    }
    // Channel closed means the session is shutting down. Cancel any in-flight auto-restart backoff sleeps so they don't outlive the dispatcher.
    restart_cancel.cancel();
}

