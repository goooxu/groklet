//! Inbound frame demultiplexer.
//!
//! Frames inbound from the WebSocket fall into four buckets:
//!
//! 1. JSON-RPC **responses** correlated to a previously-issued request
//!    by `id`. Routed through the crate-internal response-waiter map.
//! 2. **`tool_call_progress` notifications** correlated to a per-call
//!    `tool_call_id` carried in `params`. Routed through the
//!    crate-internal progress-waiter map registered via
//!    `Demux::try_register_progress_waiter` (crate-internal).
//! 3. JSON-RPC **requests / notifications** carrying a `session_id` —
//!    routed to the per-session inbox registered via
//!    [`Demux::register_session_inbox`].
//! 4. Connection-level frames (handshake, ping/pong) that the
//!    connection actor handles directly without going through the demux.
//!
//! The demux owns the session inbox map, the in-flight response
//! waiters, and the per-call progress waiters; the connection actor
//! parses each text frame, classifies it,
//! and pushes it through this module.
//!
//! Routing inbound frames is non-blocking: a full session inbox or a
//! dropped receiver returns a typed [`RouteOutcome`] variant rather
//! than awaiting the inbox. Blocking on a slow consumer would back up
//! the entire connection actor and starve every other session sharing
//! the socket.

use std::sync::Arc;

use dashmap::DashMap;
use serde_json::Value;
use tokio::sync::oneshot;
use tracing::warn;

use xai_tool_protocol::{
    JsonRpcId, JsonRpcResponse, RequestId, SessionId, ToolCallId, ToolCallProgressFrame,
};

use crate::error::ClientError;

pub(crate) type HookRequestHandler = Arc<dyn Fn(xai_tool_protocol::HookFrame) + Send + Sync>;
pub(crate) type HookHandlerSlot = Arc<parking_lot::Mutex<Option<HookRequestHandler>>>;

/// Frame routed to a session inbox.
#[derive(Debug, Clone)]
pub enum InboundFrame {
    /// A request the inbox owner must answer (any session frame carrying
    /// an `id`): a `tool_call_request`, or a reverse-direction `hook`
    /// answered via `ToolHarness::send_hook_reply`. Carries raw JSON.
    Request(Value),
    /// Server-issued notification (e.g. `tool.notification`) — fire-and-
    /// forget, no reply expected.
    Notification(Value),
}

/// Outcome of [`Demux::route`].
#[derive(Debug, PartialEq, Eq)]
pub enum RouteOutcome {
    /// Matched a response waiter; the oneshot was fulfilled.
    Response,
    /// Forwarded to a session inbox.
    Session,
    /// Matched a progress waiter; the progress frame was forwarded to
    /// the per-call progress channel.
    Progress,
    /// No inbox is bound for the targeted session.
    UnknownSession,
    /// No progress waiter is parked for the targeted `tool_call_id`. The
    /// caller's stream is no longer subscribed (typical post-terminal),
    /// so the frame is dropped.
    UnknownProgress,
    /// Connection-level notification broadcast to subscribers.
    Notification,
    /// No waiter is parked for the targeted request id, OR the frame
    /// was unaddressable.
    Unrouted,
    /// The session inbox sender was full; the frame was dropped to
    /// avoid blocking the connection actor.
    InboxFull,
    /// The session inbox receiver was dropped (e.g. the consumer's
    /// run loop exited); the binding is now stale and the frame was
    /// dropped.
    SessionDropped,
    /// The progress channel was full; the frame was dropped to avoid
    /// blocking the connection actor. The caller's stream consumer
    /// fell behind on draining progress.
    ProgressFull,
    /// The progress receiver was dropped (e.g. the caller's stream was
    /// dropped); the waiter binding is now stale and the frame was
    /// dropped.
    ProgressDropped,
}

#[derive(Clone)]
struct SessionInbox {
    tx: tokio::sync::mpsc::Sender<InboundFrame>,
    /// `None` for tool servers (they answer every Request themselves).
    hook_handler: Option<HookHandlerSlot>,
}

impl std::fmt::Debug for SessionInbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionInbox")
            .field("tx", &self.tx)
            .field("has_hook_handler_slot", &self.hook_handler.is_some())
            .finish()
    }
}

/// Demux state. Cheap to construct; uses [`DashMap`] internally so
/// concurrent registers and routes never block each other.
#[derive(Debug)]
pub struct Demux {
    sessions: DashMap<SessionId, Vec<SessionInbox>>,
    waiters: DashMap<RequestId, oneshot::Sender<Result<JsonRpcResponse, ClientError>>>,
    /// Session index for `tool.call` response waiters only. Lets the SDK
    /// in-flight short-circuit fail every parked call for a session on a
    /// workspace Disconnected notification without waiting for the server.
    /// Turn-hook / session-RPC waiters are NOT indexed here, so the
    /// short-circuit never touches them.
    call_sessions: DashMap<RequestId, SessionId>,
    progress: DashMap<ToolCallId, tokio::sync::mpsc::Sender<ToolCallProgressFrame>>,
    /// Broadcast channel for connection-level notifications (no session_id).
    notifications: tokio::sync::broadcast::Sender<Value>,
    /// Clone of the connection's outbound sender. Used to synthesize the
    /// overloaded (-32016) response when a session inbox is full so a
    /// Request is rejected with an error rather than silently dropped.
    /// `None` in unit tests that construct a bare demux.
    outbound: Option<tokio::sync::mpsc::Sender<String>>,
}

impl Default for Demux {
    fn default() -> Self {
        let (notifications, _) = tokio::sync::broadcast::channel(64);
        Self {
            sessions: DashMap::new(),
            waiters: DashMap::new(),
            call_sessions: DashMap::new(),
            progress: DashMap::new(),
            notifications,
            outbound: None,
        }
    }
}

impl Demux {
    pub fn new() -> Self {
        Self::default()
    }

    /// Construct a demux wired to the connection's outbound sender so the
    /// inbox-full Request path can ship an overloaded (-32016) response.
    pub fn with_outbound(outbound: tokio::sync::mpsc::Sender<String>) -> Self {
        Self {
            outbound: Some(outbound),
            ..Self::default()
        }
    }

    /// Subscribe to connection-level notifications (no session_id).
    pub fn subscribe_notifications(&self) -> tokio::sync::broadcast::Receiver<Value> {
        self.notifications.subscribe()
    }

    /// Append `inbox` to the bindings for `session_id`.
    pub fn register_session_inbox(
        &self,
        session_id: SessionId,
        inbox: tokio::sync::mpsc::Sender<InboundFrame>,
        hook_handler: Option<HookHandlerSlot>,
    ) {
        self.sessions
            .entry(session_id)
            .or_default()
            .push(SessionInbox {
                tx: inbox,
                hook_handler,
            });
    }

    #[cfg(test)]
    pub(crate) fn session_inbox_count(&self, session_id: &SessionId) -> usize {
        self.sessions
            .get(session_id)
            .map_or(0, |inboxes| inboxes.len())
    }

    /// Remove every inbox bound to `session_id`.
    pub fn unregister_session_inbox(
        &self,
        session_id: &SessionId,
    ) -> Vec<tokio::sync::mpsc::Sender<InboundFrame>> {
        self.sessions
            .remove(session_id)
            .map(|(_, inboxes)| inboxes.into_iter().map(|inbox| inbox.tx).collect())
            .unwrap_or_default()
    }

    /// Remove only the inbox whose sender is the same channel as `expected`,
    /// so a late teardown never removes a peer harness's binding on the same
    /// session. Drops the session key once its last inbox is gone.
    pub fn unregister_session_inbox_if(
        &self,
        session_id: &SessionId,
        expected: &tokio::sync::mpsc::Sender<InboundFrame>,
    ) -> Option<tokio::sync::mpsc::Sender<InboundFrame>> {
        let removed = {
            let mut inboxes = self.sessions.get_mut(session_id)?;
            let position = inboxes
                .iter()
                .position(|inbox| inbox.tx.same_channel(expected))?;
            inboxes.remove(position).tx
        };
        self.sessions
            .remove_if(session_id, |_, inboxes| inboxes.is_empty());
        Some(removed)
    }

    /// Like [`Self::unregister_session_inbox_if`], but compares via a
    /// [`tokio::sync::mpsc::WeakSender`] so callers need not hold a strong
    /// sender that would pin the channel open.
    pub fn unregister_session_inbox_if_weak(
        &self,
        session_id: &SessionId,
        expected: &tokio::sync::mpsc::WeakSender<InboundFrame>,
    ) -> Option<tokio::sync::mpsc::Sender<InboundFrame>> {
        let expected_strong = expected.upgrade()?;
        self.unregister_session_inbox_if(session_id, &expected_strong)
    }

    /// Park a oneshot waiter for `request_id`. Crate-internal: only
    /// the connection actor allocates request ids.
    pub(crate) fn register_response_waiter(
        &self,
        request_id: RequestId,
        waiter: oneshot::Sender<Result<JsonRpcResponse, ClientError>>,
    ) {
        self.waiters.insert(request_id, waiter);
    }

    /// Park a `tool.call` response waiter and record its `session_id` so the
    /// SDK in-flight short-circuit ([`Self::fail_calls_for_session`]) can
    /// resolve it on a workspace Disconnected notification. Crate-internal.
    pub(crate) fn register_call_response_waiter(
        &self,
        request_id: RequestId,
        session_id: SessionId,
        waiter: oneshot::Sender<Result<JsonRpcResponse, ClientError>>,
    ) {
        self.call_sessions.insert(request_id.clone(), session_id);
        self.waiters.insert(request_id, waiter);
    }

    /// Pop the waiter for `request_id`, if any. Also drops the session index
    /// entry so the two maps stay consistent. Crate-internal.
    pub(crate) fn take_response_waiter(
        &self,
        request_id: &RequestId,
    ) -> Option<oneshot::Sender<Result<JsonRpcResponse, ClientError>>> {
        self.call_sessions.remove(request_id);
        self.waiters.remove(request_id).map(|(_, waiter)| waiter)
    }

    /// Fail every in-flight `tool.call` waiter bound to `session_id`,
    /// completing each with `result_factory`. Returns the number resolved.
    ///
    /// Drives the SDK in-flight short-circuit: on a workspace
    /// `ToolServerStatusChanged(Disconnected)` notification the harness fails
    /// its parked calls for that session promptly instead of parking until
    /// `rpc_ttl_ms`. Idempotent with the server-side cancel — each waiter is
    /// taken at most once, so a call already resolved by the server is skipped.
    pub(crate) fn fail_calls_for_session<F>(
        &self,
        session_id: &SessionId,
        result_factory: F,
    ) -> usize
    where
        F: Fn() -> ClientError,
    {
        // Snapshot the matching request ids first so we never hold a DashMap
        // shard lock across the oneshot send.
        let request_ids: Vec<RequestId> = self
            .call_sessions
            .iter()
            .filter(|kv| kv.value() == session_id)
            .map(|kv| kv.key().clone())
            .collect();
        let mut resolved = 0;
        for request_id in request_ids {
            if let Some(waiter) = self.take_response_waiter(&request_id)
                && waiter.send(Err(result_factory())).is_ok()
            {
                resolved += 1;
            }
        }
        resolved
    }

    /// Park a per-call progress sender keyed by `tool_call_id`.
    /// Returns `Err(progress)` (handing the not-yet-inserted sender
    /// back) when another in-flight call already owns the id, leaving
    /// the prior waiter intact. The caller drops the matching
    /// receiver to terminate the subscription — subsequent inbound
    /// progress for the same id is silently dropped via
    /// [`RouteOutcome::ProgressDropped`].
    ///
    /// Atomic check-then-insert under a single shard lock so a
    /// concurrent caller cannot observe a transient empty slot.
    pub(crate) fn try_register_progress_waiter(
        &self,
        tool_call_id: ToolCallId,
        progress: tokio::sync::mpsc::Sender<ToolCallProgressFrame>,
    ) -> Result<(), tokio::sync::mpsc::Sender<ToolCallProgressFrame>> {
        use dashmap::mapref::entry::Entry;
        match self.progress.entry(tool_call_id) {
            Entry::Occupied(_) => Err(progress),
            Entry::Vacant(slot) => {
                slot.insert(progress);
                Ok(())
            }
        }
    }

    /// Remove the progress sender bound to `tool_call_id`. Crate-internal;
    /// called by the harness once the terminal frame for `tool_call_id`
    /// has been observed.
    pub(crate) fn unregister_progress_waiter(
        &self,
        tool_call_id: &ToolCallId,
    ) -> Option<tokio::sync::mpsc::Sender<ToolCallProgressFrame>> {
        self.progress.remove(tool_call_id).map(|(_, tx)| tx)
    }

    /// Drain every parked waiter, completing each with `result_factory`.
    /// Used by the reconnect path to fast-fail in-flight calls with
    /// [`ClientError::NetworkError`]. Crate-internal.
    pub(crate) fn drain_waiters_with<F>(&self, result_factory: F)
    where
        F: Fn() -> ClientError,
    {
        // Snapshot keys, then remove individually so we never hold
        // a DashMap shard lock across the oneshot send.
        let keys: Vec<RequestId> = self.waiters.iter().map(|kv| kv.key().clone()).collect();
        for key in keys {
            if let Some((_, waiter)) = self.waiters.remove(&key) {
                self.call_sessions.remove(&key);
                let _ = waiter.send(Err(result_factory()));
            }
        }
    }

    /// Drop every parked progress sender. Used by the reconnect path
    /// after [`Self::drain_waiters_with`]: the response waiter resolves
    /// with `NetworkError` and the matching progress channel closes,
    /// so any in-flight harness call stream terminates promptly
    /// instead of stalling on a half-empty progress channel.
    pub(crate) fn drain_progress(&self) {
        let keys: Vec<ToolCallId> = self.progress.iter().map(|kv| kv.key().clone()).collect();
        for key in keys {
            self.progress.remove(&key);
        }
    }

    /// Route a parsed JSON value. Classification rules:
    ///
    /// - presence of `result`/`error` → response, routed to waiter;
    /// - method == `tool_call_progress` notification → progress waiter
    ///   keyed by `params.tool_call_id`;
    /// - presence of `session_id` → session inbox, request vs.
    ///   notification distinguished by the presence of `id`;
    /// - otherwise → [`RouteOutcome::Unrouted`].
    ///
    /// Routing to a session inbox or progress channel uses non-blocking
    /// `try_send`. A full inbox or progress channel returns the matching
    /// `*Full` variant; a dropped receiver returns the matching
    /// `*Dropped` variant. Either way the frame is dropped without
    /// awaiting the consumer, so a slow handler never starves other
    /// sessions or calls multiplexed onto the same connection.
    pub fn route(&self, frame: Value) -> RouteOutcome {
        crate::metrics::demux_inbox_depth_set(self.sessions.len() as i64);
        if frame.get("result").is_some() || frame.get("error").is_some() {
            return self.route_response(frame);
        }
        if frame.get("method").and_then(Value::as_str) == Some("tool_call_progress") {
            return self.route_progress(frame);
        }
        if frame.get("session_id").is_some() {
            return self.route_session(frame);
        }
        // Connection-level notification (e.g. session.bind, session.unbind).
        if frame.get("method").is_some() {
            let _ = self.notifications.send(frame);
            return RouteOutcome::Notification;
        }
        RouteOutcome::Unrouted
    }

    fn route_progress(&self, frame: Value) -> RouteOutcome {
        let Some(params) = frame.get("params") else {
            return RouteOutcome::Unrouted;
        };
        let Some(call_id_str) = params.get("tool_call_id").and_then(Value::as_str) else {
            return RouteOutcome::Unrouted;
        };
        let Ok(tool_call_id) = ToolCallId::new(call_id_str) else {
            return RouteOutcome::Unrouted;
        };
        let Some(sender) = self.progress.get(&tool_call_id) else {
            return RouteOutcome::UnknownProgress;
        };
        let tx = sender.value().clone();
        drop(sender);
        let progress_frame: ToolCallProgressFrame = match serde_json::from_value(params.clone()) {
            Ok(p) => p,
            Err(err) => {
                warn!(%tool_call_id, ?err, "failed to decode tool_call_progress params");
                return RouteOutcome::Unrouted;
            }
        };
        match tx.try_send(progress_frame) {
            Ok(()) => RouteOutcome::Progress,
            Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                warn!(%tool_call_id, "progress channel full; dropping inbound progress frame");
                RouteOutcome::ProgressFull
            }
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => {
                self.progress.remove(&tool_call_id);
                RouteOutcome::ProgressDropped
            }
        }
    }

    fn route_response(&self, frame: Value) -> RouteOutcome {
        let Some(id_value) = frame.get("id") else {
            return RouteOutcome::Unrouted;
        };
        let request_id = match id_value {
            Value::String(s) => RequestId::new(s.as_str()).ok(),
            Value::Number(n) => RequestId::new(n.to_string()).ok(),
            _ => None,
        };
        let Some(request_id) = request_id else {
            return RouteOutcome::Unrouted;
        };
        let Some(waiter) = self.take_response_waiter(&request_id) else {
            return RouteOutcome::Unrouted;
        };
        let parsed: Result<JsonRpcResponse, ClientError> =
            serde_json::from_value::<JsonRpcResponse>(frame).map_err(ClientError::from);
        let _ = waiter.send(parsed);
        RouteOutcome::Response
    }

    fn route_session(&self, frame: Value) -> RouteOutcome {
        let Some(sid_str) = frame.get("session_id").and_then(Value::as_str) else {
            return RouteOutcome::Unrouted;
        };
        let Ok(session_id) = SessionId::new(sid_str) else {
            return RouteOutcome::Unrouted;
        };
        let Some(session_inboxes) = self.sessions.get(&session_id) else {
            return RouteOutcome::UnknownSession;
        };
        let inboxes = session_inboxes.value().clone();
        drop(session_inboxes);

        if frame.get("id").is_some() {
            self.route_session_request(&session_id, frame, &inboxes)
        } else {
            self.route_session_notification(&session_id, frame, &inboxes)
        }
    }

    fn route_session_notification(
        &self,
        session_id: &SessionId,
        frame: Value,
        inboxes: &[SessionInbox],
    ) -> RouteOutcome {
        let Some((last, rest)) = inboxes.split_last() else {
            return RouteOutcome::UnknownSession;
        };
        let mut delivered = false;
        let mut full = false;
        let mut deliver = |inbox: &SessionInbox, value: Value| match inbox
            .tx
            .try_send(InboundFrame::Notification(value))
        {
            Ok(()) => delivered = true,
            Err(tokio::sync::mpsc::error::TrySendError::Full(frame)) => {
                self.reject_inbox_full(session_id, frame);
                full = true;
            }
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => {
                warn!(%session_id, "session inbox dropped; binding stale");
                self.unregister_session_inbox_if(session_id, &inbox.tx);
            }
        };
        for inbox in rest {
            deliver(inbox, frame.clone());
        }
        deliver(last, frame);

        if delivered {
            RouteOutcome::Session
        } else if full {
            RouteOutcome::InboxFull
        } else {
            RouteOutcome::SessionDropped
        }
    }

    fn route_session_request(
        &self,
        session_id: &SessionId,
        frame: Value,
        inboxes: &[SessionInbox],
    ) -> RouteOutcome {
        // Newest inbox with a live hook handler first, so an owner harness
        // answers ahead of a consumer that subscribed later. Handler-less
        // inboxes stay reachable as fallback so a genuinely unanswered hook
        // still surfaces the harness-side "no handler registered" warn.
        let has_handler: Vec<bool> = inboxes
            .iter()
            .map(|inbox| {
                inbox
                    .hook_handler
                    .as_ref()
                    .is_some_and(|slot| slot.lock().is_some())
            })
            .collect();
        let newest_first = (0..inboxes.len()).rev();
        let candidates = newest_first
            .clone()
            .filter(|&i| has_handler[i])
            .chain(newest_first.filter(|&i| !has_handler[i]));

        let mut frame = InboundFrame::Request(frame);
        for index in candidates {
            let inbox = &inboxes[index];
            match inbox.tx.try_send(frame) {
                Ok(()) => return RouteOutcome::Session,
                Err(tokio::sync::mpsc::error::TrySendError::Full(returned)) => {
                    self.reject_inbox_full(session_id, returned);
                    return RouteOutcome::InboxFull;
                }
                Err(tokio::sync::mpsc::error::TrySendError::Closed(returned)) => {
                    warn!(%session_id, "session inbox dropped; binding stale");
                    self.unregister_session_inbox_if(session_id, &inbox.tx);
                    frame = returned;
                }
            }
        }
        RouteOutcome::SessionDropped
    }

    /// Handle a full session inbox without blocking the reader.
    ///
    /// A Request (has an `id`) is rejected with the shared overloaded
    /// (-32016 "tool_busy") response on a best-effort `try_send`; if the
    /// outbound is *also* full the rejection itself is dropped and metered
    /// (`inbox_full_reject_send_failed`). A Notification (no `id`) stays
    /// fire-and-forget and is metered (`inbox_full_notification_dropped`).
    fn reject_inbox_full(&self, session_id: &SessionId, frame: InboundFrame) {
        let InboundFrame::Request(value) = frame else {
            crate::metrics::inbox_full_notification_dropped();
            return;
        };
        crate::metrics::inbox_full_request_rejected();
        warn!(%session_id, "session inbox full; rejecting request with tool_busy");
        let Some(out) = &self.outbound else {
            return;
        };
        // A `Request` always carries an `id` (that is how `route_session`
        // classifies it). A well-formed id deserializes into a `JsonRpcId`;
        // a malformed id (object/array/bool/null) cannot, but the request
        // must STILL get an overloaded response rather than be silently
        // dropped, so we fall back to echoing the raw id JSON as a string.
        let raw_id = value.get("id");
        let id = raw_id
            .and_then(|v| serde_json::from_value::<JsonRpcId>(v.clone()).ok())
            .unwrap_or_else(|| {
                JsonRpcId::new_string(raw_id.map(ToString::to_string).unwrap_or_default())
            });
        let response = crate::admission::overloaded_response(id, session_id.clone());
        let Ok(text) = serde_json::to_string(&response) else {
            return;
        };
        if out.try_send(text).is_err() {
            crate::metrics::inbox_full_reject_send_failed();
        }
    }
}

