//! Server integration for the workspace, over a single [`ToolServer`] connection.
//!
//! **Provider direction:** The workspace exposes its session tools to the server via [`ToolServer`] and [`WorkspaceToolHandler`].
//! When the server receives a `tool_call_request` it routes to the workspace's handler.
//! The handler dispatches to the workspace session matching the `session_id`.
//! Sessions are created on demand via `session.bind`; there is no privileged "main" session.
//!
//! **Session multiplexing:** Multiple sessions can be bound to the same workspace server concurrently.
//! Each gets its own workspace session (isolated CWD, shell state, toolset).
//! Sessions are created when the server sends a `session.bind` notification, and cleaned up on disconnect or explicit unbind.
//!
//! **Notifications:** The same `ToolServer` connection is used for subscribing to notifications (tool changes).
//! It also sends workspace events / tool notifications back to the server.
//!
//! The [`HubConnectionPool`] and auth credential are shared, so everything multiplexes over one WebSocket per `(url, principal)`.
//!
//! # Security considerations
//!
//! - **Provider direction** returns full `result.prompt_text` to the remote server.
//!   This may contain sensitive workspace data (file contents, env vars).
//!   Callers must ensure the server endpoint is trusted.
//! - **Consumer direction** remote tools are merged with `kind: None` and are only visible under `CapabilityMode::All`.
//!   They are dropped in subagent sessions with restricted capability modes.
use crate::error::{WorkspaceError, WorkspaceResult};
use crate::handle::WorkspaceHandle;
use async_trait::async_trait;
use serde_json::Value;
use std::sync::Arc;
use tokio::task::JoinHandle;
use url::Url;
use xai_computer_hub_sdk::{
    AuthProvider, CLOSE_CODE_SANDBOX_TERMINATED, ClientError, HubConnectionPool,
    InitialConnectPolicy, RefusalCode, ToolServer, ToolServerBuilder, ToolServerHandler,
};
use xai_grok_tools::registry::types::ToolConfig;
use xai_tool_protocol::ToolId;
use xai_tool_runtime::{
    ToolCallContext, ToolError, ToolErrorKind, ToolStream, ToolStreamItem, TypedToolOutput,
    terminal_only,
};
use xai_tool_types::ToolDescription;
/// Configuration for connecting to a server instance, via [`WorkspaceConfig::hub_config`](crate::config::WorkspaceConfig::hub_config).
/// When `Some`, connect after construction via [`WorkspaceHandle::connect_hub`](crate::handle::WorkspaceHandle::connect_hub).
#[derive(Clone)]
pub struct HubConfig {
    /// Server WebSocket URL (`ws://` or `wss://`).
    pub url: Url,
    pub auth: Arc<dyn AuthProvider>,
    /// Activity tracker to poke on reconnect so the status publisher sends an immediate heartbeat (prevents status reverting to null).
    pub activity_tracker: Option<Arc<crate::activity::ActivityTracker>>,
    /// Stable server ID for `register_server` / `servers.list` / `server.bind`.
    /// When `None`, the SDK default (`"workspace-server"`) is used.
    /// Set to the sandbox `session_id` in production so each workspace server has a unique, predictable identity.
    pub server_id: Option<String>,
    /// Optional extra access key attached on the server connection when the non-production feature set is enabled.
    /// `None` on prod / local-dev.
    pub alpha_test_key: Option<String>,
    /// Permit a plaintext `ws://` server on a non-loopback host (mesh-secured).
    pub allow_insecure_ws: bool,
    /// Told when a reconnect's upgrade is refused `401`/`403` (with the policy code a `403` names);
    /// the connection is over, and an owner that supervises it acts at once rather than at its
    /// next liveness sweep.
    pub on_handshake_refused: Option<HandshakeRefused>,
}
/// See [`HubConfig::on_handshake_refused`].
pub type HandshakeRefused = Arc<dyn Fn(u16, Option<RefusalCode>) + Send + Sync>;
impl std::fmt::Debug for HubConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubConfig")
            .field("url", &self.url.as_str())
            .field("auth", &"<redacted>")
            .field("server_id", &self.server_id)
            .finish()
    }
}
/// Live handle to a server connection, tool server, and notification listener.
/// Stored on [`WorkspaceShared`](crate::session::WorkspaceShared); created by [`WorkspaceHandle::connect_hub`](crate::handle::WorkspaceHandle::connect_hub).
pub(crate) struct HubHandle {
    /// The tool server exposing workspace tools to the server (provider direction).
    /// Also used for subscribing to and sending notifications.
    pub(crate) server: ToolServer,
    /// Kept alive so the underlying WebSocket connection is not dropped.
    /// Dropping this last reference tears down the connection.
    #[allow(dead_code)]
    pub(crate) pool: Arc<HubConnectionPool>,
    /// Background tool server run loop task handle.
    server_task: Option<JoinHandle<()>>,
    /// Background notification listener task handle.
    notification_task: Option<JoinHandle<()>>,
    /// Background task that forwards `WorkspaceEvent`s as `tool.notify` custom frames through the server.
    event_publisher_task: Option<JoinHandle<()>>,
    /// Background drain feeding the `ActivityTracker` from the session tool-notification stream (see `run_activity_feed`).
    activity_feed_task: Option<JoinHandle<()>>,
    /// Background task that publishes `tool_server.status` to the server.
    status_publisher_task: Option<JoinHandle<()>>,
    /// Background task that listens for `session.bind` and creates workspace sessions.
    session_bind_task: Option<JoinHandle<()>>,
    /// Background codebase-index event forwarder.
    /// Tracked so shutdown aborts it (it holds the `events` sender and cannot self-terminate).
    codebase_index_forwarder_task: Option<JoinHandle<()>>,
    /// Background client ext-notification forwarder.
    client_ext_forwarder_task: Option<JoinHandle<()>>,
    /// Background tool-definitions event forwarder.
    /// Tracked so shutdown aborts it; otherwise a reconnect would stack a second subscriber processing every workspace event.
    tool_defs_forwarder_task: Option<JoinHandle<()>>,
    /// Background `FsChanged` producer for the exposed root. It holds the only strong reference to
    /// the shared OS watcher, so the handle aborts it on drop: a `HubHandle` that goes away without
    /// `shutdown` still releases the watch.
    fs_change_producer_task: Option<tokio_util::task::AbortOnDropHandle<()>>,
}
impl std::fmt::Debug for HubHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubHandle")
            .field("server", &self.server)
            .field(
                "server_task",
                if self.server_task.is_some() {
                    &"Some(<running>)"
                } else {
                    &"None"
                },
            )
            .field(
                "notification_task",
                if self.notification_task.is_some() {
                    &"Some(<running>)"
                } else {
                    &"None"
                },
            )
            .field(
                "event_publisher_task",
                if self.event_publisher_task.is_some() {
                    &"Some(<running>)"
                } else {
                    &"None"
                },
            )
            .field(
                "activity_feed_task",
                if self.activity_feed_task.is_some() {
                    &"Some(<running>)"
                } else {
                    &"None"
                },
            )
            .field(
                "status_publisher_task",
                if self.status_publisher_task.is_some() {
                    &"Some(<running>)"
                } else {
                    &"None"
                },
            )
            .field(
                "session_bind_task",
                if self.session_bind_task.is_some() {
                    &"Some(<running>)"
                } else {
                    &"None"
                },
            )
            .field(
                "codebase_index_forwarder_task",
                if self.codebase_index_forwarder_task.is_some() {
                    &"Some(<running>)"
                } else {
                    &"None"
                },
            )
            .field(
                "client_ext_forwarder_task",
                if self.client_ext_forwarder_task.is_some() {
                    &"Some(<running>)"
                } else {
                    &"None"
                },
            )
            .finish()
    }
}
/// WS timing knobs forwarded from [`crate::StatusConfig`] into the SDK builder.
#[derive(Clone)]
pub(crate) struct HubWsTiming {
    pub ping: std::time::Duration,
    pub reconnect_backoff: Option<Vec<std::time::Duration>>,
    pub liveness_deadline: Option<std::time::Duration>,
    pub initial_connect: InitialConnectPolicy,
}
impl HubWsTiming {
    pub(crate) fn from_status(cfg: &crate::StatusConfig) -> Self {
        Self {
            ping: cfg.ws_ping,
            reconnect_backoff: cfg.ws_reconnect_backoff.clone(),
            liveness_deadline: cfg.ws_liveness_deadline,
            initial_connect: InitialConnectPolicy {
                attempt_timeout: None,
                hedge_after: cfg.hub_connect_hedge_after,
                deadline: cfg.hub_connect_deadline,
            },
        }
    }
}
impl HubHandle {
    /// Build the connection pool and tool server and return a handle. Sessions are bound later via `session.bind`.
    /// The run loop and notification listener are not started here; set those tasks after spawning.
    pub(crate) async fn connect(
        config: &HubConfig,
        ws: HubWsTiming,
        tool_handlers: Vec<std::sync::Arc<dyn ToolServerHandler>>,
        server_metadata: Option<serde_json::Value>,
        session_handler_resolver: Option<xai_computer_hub_sdk::SessionHandlerResolver>,
        on_session_unbound: Option<std::sync::Arc<xai_computer_hub_sdk::SessionUnboundCallback>>,
    ) -> Result<Self, ClientError> {
        let pool = HubConnectionPool::new();
        let server_url = config.url.clone();
        let mut server_builder = ToolServerBuilder::default()
            .pool(pool.clone())
            .url(server_url)
            .auth_provider(config.auth.clone())
            .allow_insecure_ws(config.allow_insecure_ws)
            .binary_version(xai_grok_version::VERSION)
            .image_capabilities(
                crate::image_capabilities::image_capabilities()
                    .wire()
                    .to_vec(),
            )
            .with_ws_ping_interval(ws.ping)
            .with_initial_connect(ws.initial_connect);
        if let Some(schedule) = ws.reconnect_backoff {
            server_builder = server_builder.with_reconnect_backoff(schedule);
        }
        if let Some(deadline) = ws.liveness_deadline {
            server_builder = server_builder.with_ws_liveness_deadline(deadline);
        }
        let activity_tracker = config.activity_tracker.clone();
        if activity_tracker.is_some() {
            server_builder = server_builder.on_reconnect(move |_| {
                if let Some(tracker) = &activity_tracker {
                    tracker.poke();
                }
            });
        }
        if let Some(refused) = config.on_handshake_refused.clone() {
            server_builder =
                server_builder.on_handshake_refused(move |status, code| refused(status, code));
        }
        if let Some(ref id) = config.server_id {
            server_builder = server_builder.server_id(parse_server_id(id)?);
        }
        for handler in tool_handlers {
            server_builder = server_builder.tool_dyn(handler);
        }
        if let Some(meta) = server_metadata {
            server_builder = server_builder.metadata(meta);
        }
        if let Some(resolver) = session_handler_resolver {
            server_builder = server_builder.session_handler_resolver(resolver);
        }
        if let Some(cb) = on_session_unbound {
            server_builder = server_builder.on_session_unbound(move |sid| cb(sid));
        }
        let server = server_builder.build().await?;
        Ok(Self {
            server,
            pool,
            server_task: None,
            notification_task: None,
            event_publisher_task: None,
            activity_feed_task: None,
            status_publisher_task: None,
            session_bind_task: None,
            codebase_index_forwarder_task: None,
            client_ext_forwarder_task: None,
            tool_defs_forwarder_task: None,
            fs_change_producer_task: None,
        })
    }
    /// Attach the background tool server run loop task.
    pub(crate) fn set_server_task(&mut self, task: JoinHandle<()>) {
        self.server_task = Some(task);
    }
    /// Attach the background notification listener task.
    pub(crate) fn set_notification_task(&mut self, task: JoinHandle<()>) {
        self.notification_task = Some(task);
    }
    /// Attach the background workspace event publisher task.
    pub(crate) fn set_event_publisher_task(&mut self, task: JoinHandle<()>) {
        self.event_publisher_task = Some(task);
    }
    /// Attach the background activity-feed drain task.
    pub(crate) fn set_activity_feed_task(&mut self, task: JoinHandle<()>) {
        self.activity_feed_task = Some(task);
    }
    /// Attach the background status publisher task.
    pub(crate) fn set_status_publisher_task(&mut self, task: JoinHandle<()>) {
        self.status_publisher_task = Some(task);
    }
    /// Attach the background codebase-index event forwarder task.
    pub(crate) fn set_codebase_index_forwarder_task(&mut self, task: JoinHandle<()>) {
        self.codebase_index_forwarder_task = Some(task);
    }
    /// Attach the background client ext-notification forwarder task.
    pub(crate) fn set_client_ext_forwarder_task(&mut self, task: JoinHandle<()>) {
        self.client_ext_forwarder_task = Some(task);
    }
    /// Attach the background tool-definitions event forwarder task.
    pub(crate) fn set_tool_defs_forwarder_task(&mut self, task: JoinHandle<()>) {
        self.tool_defs_forwarder_task = Some(task);
    }
    /// Attach the background `FsChanged` producer task.
    pub(crate) fn set_fs_change_producer_task(
        &mut self,
        task: tokio_util::task::AbortOnDropHandle<()>,
    ) {
        self.fs_change_producer_task = Some(task);
    }
    /// Cooperative shutdown: unregister tools and sessions, then abort background tasks.
    /// Guarded by a 5-second timeout so an unreachable server cannot block indefinitely.
    pub(crate) async fn shutdown(self) {
        const SHUTDOWN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
        match tokio::time::timeout(SHUTDOWN_TIMEOUT, self.server.shutdown()).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!(error = %e, "tool server shutdown error"),
            Err(_) => tracing::warn!("tool server shutdown timed out"),
        }
        if let Some(task) = self.server_task {
            task.abort();
            let _ = task.await;
        }
        if let Some(task) = self.notification_task {
            task.abort();
            let _ = task.await;
        }
        if let Some(task) = self.event_publisher_task {
            task.abort();
            let _ = task.await;
        }
        if let Some(task) = self.activity_feed_task {
            task.abort();
            let _ = task.await;
        }
        if let Some(task) = self.status_publisher_task {
            task.abort();
            let _ = task.await;
        }
        if let Some(task) = self.session_bind_task {
            task.abort();
            let _ = task.await;
        }
        if let Some(task) = self.codebase_index_forwarder_task {
            task.abort();
            let _ = task.await;
        }
        if let Some(task) = self.client_ext_forwarder_task {
            task.abort();
            let _ = task.await;
        }
        if let Some(task) = self.tool_defs_forwarder_task {
            task.abort();
            let _ = task.await;
        }
        if let Some(task) = self.fs_change_producer_task {
            task.abort();
            let _ = task.await;
        }
    }
}
/// Per-tool handler dispatched to the session matching `session_id`. The server routes by `tool_id` with no meta-wrapper.
/// Sessions must be bound via `session.bind` first; there is no implicit default session.
pub(crate) struct SessionRoutedToolHandler {
    tool_id: ToolId,
    desc: ToolDescription,
    schema: Option<Value>,
    workspace: WorkspaceHandle,
}
impl SessionRoutedToolHandler {
    pub(crate) fn new(
        name: String,
        desc: ToolDescription,
        schema: Option<Value>,
        workspace: WorkspaceHandle,
    ) -> Result<Self, xai_tool_protocol::IdError> {
        Ok(Self {
            tool_id: ToolId::new(name)?,
            desc,
            schema,
            workspace,
        })
    }
    fn name(&self) -> &str {
        self.tool_id.as_str()
    }
}
/// RAII guard for a tool call's activity accounting. Start fires at stream construction; [`Drop`] completes it.
/// Completion runs whether the stream finishes or the consumer drops it early.
struct CallCompletedGuard {
    tracker: Arc<crate::activity::ActivityTracker>,
    call_id: String,
    session_id: Option<String>,
    outcome: xai_grok_session_events::ToolOutcome,
}
impl CallCompletedGuard {
    fn new(
        tracker: Arc<crate::activity::ActivityTracker>,
        call_id: String,
        session_id: Option<String>,
    ) -> Self {
        Self {
            tracker,
            call_id,
            session_id,
            outcome: xai_grok_session_events::ToolOutcome::Cancelled,
        }
    }
    fn set_outcome(&mut self, outcome: xai_grok_session_events::ToolOutcome) {
        self.outcome = outcome;
    }
}
impl Drop for CallCompletedGuard {
    fn drop(&mut self) {
        self.tracker
            .tool_call_completed(&self.call_id, self.session_id.as_deref(), self.outcome);
    }
}
#[async_trait]
impl ToolServerHandler for SessionRoutedToolHandler {
    fn tool_id(&self) -> ToolId {
        self.tool_id.clone()
    }
    fn description(&self) -> ToolDescription {
        self.desc.clone()
    }
    fn input_schema(&self) -> Option<Value> {
        self.schema.clone()
    }
    async fn handle_call(&self, ctx: ToolCallContext, args: Value) -> ToolStream<TypedToolOutput> {
        let tool_id = self.tool_id();
        let hub_session = ctx
            .extensions
            .get::<xai_tool_runtime::SessionContext>()
            .map(|s| s.0.clone());
        let tracker = &self.workspace.shared.activity_tracker;
        if tracker.is_draining() {
            return terminal_only(Err(ToolError::new(
                ToolErrorKind::TerminalError,
                "workspace is draining — no new tool calls accepted",
            )));
        }
        let session_id = match &hub_session {
            Some(sid) => sid.as_str(),
            None => {
                return terminal_only(Err(ToolError::new(
                    ToolErrorKind::InvalidArguments,
                    "tool_call_request missing session_id",
                )));
            }
        };
        let session = match self.workspace.session(session_id) {
            Some(s) => s,
            None => {
                return terminal_only(Err(ToolError::new(
                    ToolErrorKind::InvalidArguments,
                    format!("session not bound: {session_id}"),
                )));
            }
        };
        let call_id = ctx.call_id.to_string();
        let (sandbox, mode) = match self.workspace.shared.sandbox() {
            Some(sandbox) => match sandbox.engage_unless_off().await {
                crate::sandbox::SandboxMode::Off => (None, None),
                mode => (Some(sandbox), Some(mode)),
            },
            None => (None, None),
        };
        let tool = session
            .toolset()
            .get_tool_metadata(self.name())
            .map(|tool| (tool.kind(), tool.tool_namespace()));
        let path = crate::permission::SandboxPath::for_tool(tool, mode)
            .for_call(
                self.workspace.shared.tool_approval,
                &session,
                self.name(),
                &args,
            )
            .await;
        if self.workspace.shared.tool_approval == crate::permission::ToolApprovalGate::Enforced
            && let Err(denied) = crate::permission::approve_hub_call(
                &self.workspace,
                &session,
                self.name(),
                &call_id,
                &args,
                path.prompt_gate(),
            )
            .await
        {
            return terminal_only(Err(denied));
        }
        if path.follows_result_path()
            && let (Some(sandbox), Some(mode)) = (&sandbox, mode)
            && let Err(error) = sandbox.pin_mode(
                &xai_grok_sandbox::command::CallId::tool(call_id.as_str()),
                mode,
            )
        {
            if path == crate::permission::SandboxPath::Gated
                || !matches!(error, crate::sandbox::WorkspaceSandboxError::CallTableFull)
            {
                return terminal_only(Err(ToolError::new(
                    ToolErrorKind::ConcurrencyLimit,
                    error.to_string(),
                )));
            }
            if !sandbox.floor_mode(
                &xai_grok_sandbox::command::CallId::tool(call_id.as_str()),
                mode,
            ) {
                return terminal_only(Err(ToolError::new(
                    ToolErrorKind::ConcurrencyLimit,
                    error.to_string(),
                )));
            }
            tracing::warn!(
                call_id = %call_id,
                %error,
                "no room to pin the call; it runs unpinned, no weaker than its dispatch mode"
            );
        }
        if path == crate::permission::SandboxPath::None
            && let Some(sandbox) = &sandbox
            && let Err(refused) =
                crate::permission::refuse_mode_layer_write(sandbox, &session, self.name(), &args)
                    .await
        {
            return terminal_only(Err(refused));
        }
        tracing::debug!(
            tool = %self.name(),
            call_id = %call_id,
            session = %session_id,
            "dispatching tool call"
        );
        tracker.tool_call_started(&call_id, self.name(), hub_session.as_deref());
        let virt = session.path_virtualization().cloned();
        let args = match &virt {
            Some(v) => v.rewrite_json_inbound(args),
            None => args,
        };
        let tracker = self.workspace.shared.activity_tracker.clone();
        let name = self.name().to_owned();
        let session_label = session_id.to_owned();
        let guard = CallCompletedGuard::new(tracker, call_id.clone(), Some(session_label.clone()));
        let dispatch_session = session.clone();
        let dispatch_name = name.clone();
        let dispatch_call_id = call_id.clone();
        let inner = if path.follows_result_path() {
            let command = args
                .get("command")
                .and_then(Value::as_str)
                .map(str::to_owned);
            crate::sandbox::result_path::run_shell_call_with_replay(
                self.workspace.clone(),
                session,
                call_id,
                command,
                path == crate::permission::SandboxPath::Gated,
                move || {
                    dispatch_session.toolset().call_streaming(
                        &dispatch_name,
                        args.clone(),
                        &dispatch_call_id,
                        None,
                    )
                },
            )
        } else {
            dispatch_session
                .toolset()
                .call_streaming(&dispatch_name, args, &dispatch_call_id, None)
        };
        Box::pin(async_stream::stream! {
            use futures::StreamExt;
            let mut _guard = guard;
            let mut inner = inner;
            while let Some(item) = inner.next().await {
                match item {
                    ToolStreamItem::Progress(p) => {
                        let p = match &virt {
                            Some(v) => v.rewrite_progress(p),
                            None => p,
                        };
                        yield ToolStreamItem::Progress(p);
                    }
                    ToolStreamItem::Terminal(Ok(run_result)) => {
                        _guard.set_outcome(xai_grok_session_events::ToolOutcome::Success);
                        let output = run_result.into_typed_tool_output(tool_id);
                        let output = match &virt {
                            Some(v) => v.rewrite_typed_output(output),
                            None => output,
                        };
                        yield ToolStreamItem::Terminal(Ok(output));
                        return;
                    }
                    ToolStreamItem::Terminal(Err(e)) => {
                        tracing::error!(
                            tool = %name,
                            session = %session_label,
                            error = %e,
                            kind = %e.variant_name(),
                            "tool call failed"
                        );
                        _guard.set_outcome(xai_grok_session_events::ToolOutcome::Error);
                        let e = match &virt {
                            Some(v) => v.rewrite_error(e),
                            None => e,
                        };
                        yield ToolStreamItem::Terminal(Err(e));
                        return;
                    }
                }
            }
            yield ToolStreamItem::Terminal(Err(ToolError::new(
                ToolErrorKind::TerminalError,
                "tool stream ended without a terminal",
            )));
        })
    }
}
/// Each remote tool gets a `hub:`-prefixed id (no collision with baseline/MCP), `kind: None`, and a bare `name_override`.
/// Remote-origin `kind: None` tools are dropped under non-`All` modes, matching MCP; only the main session's `All` keeps them.
pub(crate) fn hub_tool_ids_to_tool_configs(tool_ids: &[ToolId]) -> Vec<ToolConfig> {
    if !tool_ids.is_empty() {
        tracing::info!(
            count = tool_ids.len(),
            tools = ?tool_ids.iter().map(|id| id.as_str()).collect::<Vec<_>>(),
            "Registering remote tools"
        );
    }
    tool_ids
        .iter()
        .map(|id| {
            let name = id.as_str().to_owned();
            let mut tc = ToolConfig::from_id(format!("hub:{name}"));
            tc.name_override = Some(name);
            tc
        })
        .collect()
}
/// Apply a `ToolsChanged` notification to the current remote tools snapshot.
///
/// Returns the new snapshot.
pub(crate) fn apply_tools_changed(
    current: &[ToolConfig],
    added: &[ToolId],
    removed: &[ToolId],
    updated: &[ToolId],
) -> Vec<ToolConfig> {
    let evicted: std::collections::HashSet<String> = removed
        .iter()
        .chain(updated.iter())
        .map(|id| format!("hub:{}", id.as_str()))
        .collect();
    let mut new_tools: Vec<ToolConfig> = current
        .iter()
        .filter(|t| !evicted.contains(&t.id))
        .cloned()
        .collect();
    let mut to_add = Vec::with_capacity(added.len() + updated.len());
    to_add.extend_from_slice(added);
    to_add.extend_from_slice(updated);
    let added_configs = hub_tool_ids_to_tool_configs(&to_add);
    let existing_ids: std::collections::HashSet<String> =
        new_tools.iter().map(|t| t.id.clone()).collect();
    for tc in added_configs {
        if !existing_ids.contains(&tc.id) {
            new_tools.push(tc);
        }
    }
    new_tools
}
fn parse_server_id(id: &str) -> Result<xai_tool_protocol::ServerId, ClientError> {
    xai_tool_protocol::ServerId::new(id)
        .map_err(|e| ClientError::InvalidConfig(format!("invalid server_id {id:?}: {e}")))
}
/// Map a [`ClientError`] into a [`WorkspaceError::HubError`].
pub(crate) fn client_error_to_workspace(err: ClientError) -> WorkspaceError {
    match err {
        ClientError::HandshakeAuthFailed { status, refusal } => {
            WorkspaceError::HubRefused { status, refusal }
        }
        other => WorkspaceError::HubError(other.to_string()),
    }
}
/// Map a server connection failure into a [`WorkspaceResult`].
pub(crate) fn hub_result<T>(result: Result<T, ClientError>) -> WorkspaceResult<T> {
    result.map_err(client_error_to_workspace)
}
