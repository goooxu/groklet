//! Bounded stdio MCP auto-restart.
//!
//! Auto-restart triggers on [`McpClientEventKind::TransportClosed`] and [`McpClientEventKind::HandshakeFailed`] keys for **stdio** MCP servers.
//! When [`crate::session::mcp_dispatcher::run_dispatcher`] processes a window containing such a key, it hands the key to [`maybe_schedule_restart`].
//! That function applies the guard rails listed below; if all pass, it spawns a one-shot [`auto_restart_stdio`] task.
//! The task sleeps and respawns up to three times before parking the server as `unavailable`.
//!
//! ## Backoff
//!
//! Three attempts at exactly:
//!
//! ```text
//! attempt 1 → +1s  (t=1s)
//! attempt 2 → +4s  (t=5s)
//! attempt 3 → +16s (t=21s)
//! ```
//!
//! Encoded as [`BACKOFF`]. The full window before exhaustion is 21 s.
//!
//! ## Guard rails (skip conditions)
//!
//! Both check sites read the same ground truth, BUT the **check order differs by design**; see the comparison table below.
//!
//! 1. **Non-restart event kind**: `maybe_schedule_restart` short-circuits for anything other than `TransportClosed` / `HandshakeFailed`.
//!    The auto-restart loop does not see other kinds (it's never invoked for them), so this gate appears only at schedule time.
//! 2. **HTTP / HttpAuth**: auto-restart is **stdio-only**.
//!    HTTP/OAuth transports go through `reset_transport` on the next tool call, which is the existing and correct recovery path.
//!    [`RestartActions::is_stdio_server_configured`] returns `false` for any non-stdio configured entry.
//!    That single check doubles as the HTTP filter, so no separate `is_http` check is needed.
//! 3. **`kill_on_drop` from config diff**:
//!    In its `acp::McpServer::Stdio` arm, [`xai_grok_mcp::servers::start_mcp_server`] sets `kill_on_drop(true)` on the child it spawns.
//!    When `McpState::update_configs_diff` drops the `Arc<McpClient>`, the child is SIGKILLed.
//!    The liveness watcher eventually emits `TransportClosed`.
//!    The dispatcher's [`crate::session::mcp_dispatcher::ShutdownState`], set on `ConfigRemoved` events, records that the teardown was intentional.
//!    We consult it via [`RestartActions::is_in_shutting_down`] at both check sites.
//! 4. **Disabled / not currently configured**: `update_configs_diff` or `ToggleMcpServer enabled=false` removes the stdio entry.
//!    We consult [`RestartActions::is_stdio_server_configured`], which already folds in the disabled-list check.
//!    On `false` mid-loop we emit one final [`crate::session::mcp_dispatcher::McpServerStatusReason::Disabled`] push and stop.
//! 5. **Already-Empty**: see the [`xai_grok_mcp::servers::ClientStateKind::Empty`] doc: a previous handshake exhausted attempts.
//!    Recovery from `Empty` is via the explicit `Refresh` button, not auto-restart.
//!    Enforced upstream: the liveness watcher emits `TransportClosed` only from `Ready` / `Initializing`, never from `Empty`.
//!
//! ### Check-order difference
//!
//! | Site                       | First check                        | Then                              |
//! |----------------------------|------------------------------------|-----------------------------------|
//! | [`maybe_schedule_restart`] | `is_in_shutting_down` (cheap, sync)| `is_stdio_server_configured` (async, may hit disk) |
//! | [`auto_restart_stdio`] loop| `is_stdio_server_configured`       | `is_in_shutting_down`             |
//!
//! At schedule time we shed the cheap sync check first so we never pay the async and disk hit for an event we'll skip anyway.
//! Inside the loop the priority inverts: the "user removed it" path needs a wire push (`Reason::Disabled`) before we exit, so we check it first.
//! The `shutting_down` exit needs no push; the upstream `ConfigRemoved` flush already emitted one.
//!
//! ## Telemetry
//!
//! Emitted via `tracing::info!` with the metric name in the `target:` field (`metrics.mcp.auto_restart.<counter>`), one target per metric.
//!
//! | Metric                              | Labels                                                      |
//! |-------------------------------------|-------------------------------------------------------------|
//! | `mcp.auto_restart.attempted`        | `server`, `attempt`                                         |
//! | `mcp.auto_restart.succeeded`        | `server`, `attempt ∈ {1,2,3}`                               |
//! | `mcp.auto_restart.exhausted`        | `server`                                                    |
//! | `mcp.auto_restart.skipped`          | `server`, `reason ∈ {shutting_down, not_configured, disabled}` |
//!
//! `attempted` is counted once per actual `respawn_stdio` call (after the in-loop guards pass and the backoff sleep elapses), not at task entry.
//! That way it stays honest if the configured set flips mid-sleep.

use std::rc::Rc;
use std::time::Duration;

use agent_client_protocol as acp;
use async_trait::async_trait;
use xai_grok_mcp::servers::{McpClientEventKind, McpServerName};

use crate::session::mcp_dispatcher::{
    McpServerStatus, McpServerStatusPayload, McpServerStatusReason, SERVER_STATUS_METHOD,
    classify_source,
};

/// Exponential backoff for the three respawn attempts.
/// Wall-clock targets: `t=1s, t=5s, t=21s` (cumulative).
pub(crate) const BACKOFF: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(4),
    Duration::from_secs(16),
];

/// Backoff between HTTP recovery attempts (first attempt is immediate).
/// Longer than the stdio [`BACKOFF`] because an HTTP MCP server (e.g. `http-mcp-server`) usually drops on a rolling redeploy.
/// That takes minutes to bring a healthy replica back; retrying across ~2.5 min lets it self-heal instead of parking until the next tool call.
pub(crate) const HTTP_RECOVERY_BACKOFF: [Duration; 7] = [
    Duration::from_secs(1),
    Duration::from_secs(4),
    Duration::from_secs(16),
    Duration::from_secs(30),
    Duration::from_secs(30),
    Duration::from_secs(30),
    Duration::from_secs(30),
];

/// Skip-reason label values surfaced on `mcp.auto_restart.skipped`.
///
/// The `NotConfigured` vs `Disabled` split lets operators tell "flipped off mid-restart" from "stale event".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SkipReason {
    /// Server is in the dispatcher's `shutting_down` set ([`crate::session::mcp_dispatcher::ShutdownState`]).
    ShuttingDown,
    /// `is_stdio_server_configured` returned `false` at schedule time.
    NotConfigured,
    /// `is_stdio_server_configured` returned `false` inside the backoff loop.
    Disabled,
    /// A restart task for this server is already in flight ([`RestartActions::begin_restart`] returned `false`).
    /// A second `TransportClosed` / `HandshakeFailed` can arrive while the first respawn is still sleeping or mid-handshake.
    InProgress,
    /// The server moved on under a newer owner (a sign-in, a fresh init pass, a removal) during the respawn.
    Superseded,
}

impl SkipReason {
    fn as_label(self) -> &'static str {
        match self {
            Self::ShuttingDown => "shutting_down",
            Self::NotConfigured => "not_configured",
            Self::Disabled => "disabled",
            Self::InProgress => "in_progress",
            Self::Superseded => "superseded",
        }
    }
}

/// How a respawn ended when it did not fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Respawn {
    Installed,
    /// The server moved on under a newer owner, which reports its status; nothing was installed.
    Superseded,
}

/// The production impl holds `Arc<SessionActor>` (!Send) and the dispatcher's `AcpAgentGatewaySender` (!Send via `acp::AgentSideConnection`).
/// Callers MUST drive these functions from a future running inside a `LocalSet` (the session-actor pattern).
/// Any future `RestartActions` impl that claims `Send + Sync` does NOT relax this requirement.
#[async_trait(?Send)]
pub(crate) trait RestartActions {
    /// Returns `true` iff the server still has a stdio entry in `McpState::configs` AND is enabled (not on the disabled list).
    /// Used both at schedule time and at the top of each backoff loop.
    async fn is_stdio_server_configured(&self, server: &str) -> bool;

    /// Returns `true` iff the server name is in the dispatcher's `shutting_down` set.
    /// The set is populated by `flush_window` when it observes an `McpClientEventKind::ConfigRemoved` event (see `mcp_dispatcher.rs`).
    fn is_in_shutting_down(&self, server: &str) -> bool;

    /// Drive the handshake to completion, start the liveness watcher, and atomically swap the new `Arc<McpClient>` into `McpState::owned_clients`.
    /// Stdio-only. Callers gate on [`Self::is_stdio_server_configured`]; HTTP / HttpAuth never reach this method.
    async fn respawn_stdio(&self, server: &str) -> Result<Respawn, String>;

    /// Push an already-built `x.ai/mcp/server_status` payload to the pager.
    /// The production impl wraps the dispatcher's gateway sender via [`forward_status`].
    fn push_status(&self, payload: &McpServerStatusPayload);

    /// Atomically claim the single in-flight restart slot for `server`.
    /// Returns `true` if the claim succeeded (no other restart task is running for this server) and `false` if a restart task is already in flight.
    /// Default impl is a no-op claim so mocks keep compiling; production backs it with a `HashSet` beside `ShutdownState`.
    fn begin_restart(&self, _server: &str) -> bool {
        true
    }

    /// Release the in-flight restart claim taken by [`Self::begin_restart`].
    /// Default impl is a no-op (pairs with the default `begin_restart`).
    fn end_restart(&self, _server: &str) {}

    /// Returns `true` iff the server still has an HTTP / SSE entry in `McpState::configs` AND is enabled (not on the disabled list).
    /// HTTP analog of [`Self::is_stdio_server_configured`]; gates [`maybe_schedule_http_recovery`].
    /// Default `false` for mocks.
    async fn is_http_server_configured(&self, _server: &str) -> bool {
        false
    }

    /// Recover a dead HTTP client in place: reset transport, re-handshake, restart the liveness watcher.
    /// The `Arc<McpClient>` stays in `owned_clients` (tools stay valid).
    /// Status is emitted by `ensure_initialized`, not here.
    async fn reset_http_client(&self, _server: &str) -> Result<(), String> {
        Err("reset_http_client not implemented".to_string())
    }

    /// Drop `server`'s tools from the bridge after stdio restart exhaustion, so the model stops calling a `not found` server.
    /// Default no-op for mocks.
    fn unregister_server_tools(&self, _server: &str) {}
}

/// Decide whether to schedule an [`auto_restart_stdio`] task for the given event.
/// Returns `true` iff a task was spawned; `false` for any guard-rail rejection or non-restart kind.
/// Calls `tokio::task::spawn_local`, so it MUST run inside a `LocalSet`; in production the dispatcher's `run_dispatcher` task is.
pub(crate) async fn maybe_schedule_restart(
    actions: Rc<dyn RestartActions>,
    session_id: String,
    server: McpServerName,
    kind: McpClientEventKind,
    cancel: tokio_util::sync::CancellationToken,
) -> bool {
    // Guard 1: only transport-dead events trigger a restart.
    if !matches!(
        kind,
        McpClientEventKind::TransportClosed | McpClientEventKind::HandshakeFailed
    ) {
        return false;
    }

    // Guard 2: intentional teardown from a config diff / toggle (cheap sync check before the async configured-set probe)
    if actions.is_in_shutting_down(&server) {
        record_skipped(&server, SkipReason::ShuttingDown);
        return false;
    }

    // Guard 3: must be currently configured as stdio
    // HTTP/HttpAuth are out of scope (their `is_stdio_server_configured` impl returns false for non-stdio entries)
    // A server removed from `configs` between the event firing and us checking also lands here
    if !actions.is_stdio_server_configured(&server).await {
        record_skipped(&server, SkipReason::NotConfigured);
        return false;
    }

    // Guard 4: dedup against an already-in-flight restart.
    // Two tasks would each `start_mcp_server` and race on `owned_clients.insert`, orphaning a stdio child.
    // The claim is atomic: no `.await` between here and the `spawn_local` below.
    if !actions.begin_restart(&server) {
        record_skipped(&server, SkipReason::InProgress);
        return false;
    }

    let task_actions = Rc::clone(&actions);
    tokio::task::spawn_local(async move {
        // RAII: release the in-flight claim taken above when the task exits for any reason
        let _in_flight = RestartInFlightGuard {
            actions: Rc::clone(&task_actions),
            server: server.clone(),
        };
        auto_restart_stdio(task_actions, session_id, server, cancel).await;
    });
    true
}

/// RAII guard that releases the in-flight restart claim taken by [`maybe_schedule_restart`] via [`RestartActions::begin_restart`].
/// Dropped when the spawned [`auto_restart_stdio`] task exits (on success, exhaustion, a guard-rail skip, cancellation, or a panic).
/// That lets a future `TransportClosed` for the same server schedule a fresh restart.
struct RestartInFlightGuard {
    actions: Rc<dyn RestartActions>,
    server: McpServerName,
}

impl Drop for RestartInFlightGuard {
    fn drop(&mut self) {
        self.actions.end_restart(&self.server);
    }
}

/// One-shot task: sleep, re-check guard rails, respawn, repeat (at most 3 attempts), emitting the `mcp.auto_restart.*` metrics.
/// Must run inside a `LocalSet` (the production `RestartActions` holds `!Send` types).
/// `respawn_stdio` wires `set_event_tx` AFTER `ensure_initialized`, so the dispatcher's mapping from `Ready` to `Initialized` does not fire.
pub(crate) async fn auto_restart_stdio(
    actions: Rc<dyn RestartActions>,
    session_id: String,
    server: McpServerName,
    cancel: tokio_util::sync::CancellationToken,
) {
    for (idx, wait) in BACKOFF.iter().enumerate() {
        let attempt = idx + 1;

        // On graceful shutdown the dispatcher cancels this token
        // Select on it so the backoff sleep aborts promptly instead of delaying shutdown or pushing through a tearing-down gateway
        tokio::select! {
            _ = tokio::time::sleep(*wait) => {}
            _ = cancel.cancelled() => {
                tracing::debug!(
                    server = %server,
                    attempt,
                    "auto-restart cancelled during backoff (session shutdown)",
                );
                return;
            }
        }

        // Also short-circuit before the (multi-second) respawn call if cancellation landed between the sleep completing and now
        if cancel.is_cancelled() {
            tracing::debug!(
                server = %server,
                attempt,
                "auto-restart cancelled before respawn (session shutdown)",
            );
            return;
        }

        // HTTP/HttpAuth are filtered at schedule time
        // The `Reason::Disabled` push below only fires for user-driven removal (toggle-off / config diff)
        if !actions.is_stdio_server_configured(&server).await {
            tracing::info!(
                server = %server,
                attempt,
                "auto-restart aborted: server no longer configured",
            );
            record_skipped(&server, SkipReason::Disabled);
            push(
                &*actions,
                &session_id,
                &server,
                McpServerStatus::Unavailable,
                McpServerStatusReason::Disabled,
                None,
            );
            return;
        }
        if actions.is_in_shutting_down(&server) {
            tracing::info!(
                server = %server,
                attempt,
                "auto-restart aborted: server in shutting_down set",
            );
            record_skipped(&server, SkipReason::ShuttingDown);
            return;
        }

        record_attempted(&server, attempt);

        match actions.respawn_stdio(&server).await {
            Ok(Respawn::Superseded) => {
                record_skipped(&server, SkipReason::Superseded);
                return;
            }
            Ok(Respawn::Installed) => {
                tracing::info!(
                    server = %server,
                    attempt,
                    "auto-restart succeeded",
                );
                record_succeeded(&server, attempt);
                push(
                    &*actions,
                    &session_id,
                    &server,
                    McpServerStatus::Ready,
                    McpServerStatusReason::RestartSucceeded,
                    None,
                );
                return;
            }
            Err(reason) => {
                tracing::warn!(
                    server = %server,
                    attempt,
                    %reason,
                    "auto-restart attempt failed",
                );
                push(
                    &*actions,
                    &session_id,
                    &server,
                    McpServerStatus::Unavailable,
                    McpServerStatusReason::RestartFailed,
                    Some(format!(
                        "attempt {} of {}: {}",
                        attempt,
                        BACKOFF.len(),
                        reason
                    )),
                );
            }
        }
    }

    // All three attempts failed; park the server
    record_exhausted(&server);
    push(
        &*actions,
        &session_id,
        &server,
        McpServerStatus::Unavailable,
        McpServerStatusReason::RestartFailed,
        Some(format!("exhausted after {} attempts", BACKOFF.len())),
    );
    // The evicted client was never replaced; its tools are still registered.
    actions.unregister_server_tools(&server);
}

/// HTTP counterpart to [`maybe_schedule_restart`]: retries `reset_http_client` on the [`HTTP_RECOVERY_BACKOFF`] ladder.
/// Pushes no status (`ensure_initialized` owns it).
/// Returns `true` iff a task was spawned; must run inside a `LocalSet`.
pub(crate) async fn maybe_schedule_http_recovery(
    actions: Rc<dyn RestartActions>,
    server: McpServerName,
    cancel: tokio_util::sync::CancellationToken,
) -> bool {
    // Guard: intentional teardown (config diff / toggle-off).
    if actions.is_in_shutting_down(&server) {
        record_http_recovery_skipped(&server, SkipReason::ShuttingDown);
        return false;
    }

    // Guard: must still be an enabled HTTP/SSE entry.
    if !actions.is_http_server_configured(&server).await {
        record_http_recovery_skipped(&server, SkipReason::NotConfigured);
        return false;
    }

    // Guard: dedup. Shares the `in_flight_restart` slot with stdio respawn.
    // Atomic: no `.await` between the claim and `spawn_local`.
    if !actions.begin_restart(&server) {
        record_http_recovery_skipped(&server, SkipReason::InProgress);
        return false;
    }

    let task_actions = Rc::clone(&actions);
    tokio::task::spawn_local(async move {
        // RAII: release the in-flight claim on every exit path.
        let _in_flight = RestartInFlightGuard {
            actions: Rc::clone(&task_actions),
            server: server.clone(),
        };
        http_recovery_loop(task_actions, server, cancel).await;
    });
    true
}

/// Retry loop backing [`maybe_schedule_http_recovery`]: immediate attempt, then back off on [`HTTP_RECOVERY_BACKOFF`], re-checking guards each time.
/// Returns on success, a tripped guard, or cancellation; parks the server (metric only) once exhausted.
/// Must run in a `LocalSet`.
async fn http_recovery_loop(
    actions: Rc<dyn RestartActions>,
    server: McpServerName,
    cancel: tokio_util::sync::CancellationToken,
) {
    // `wait_before` is the delay before each attempt: `None` for the immediate first, then each `HTTP_RECOVERY_BACKOFF` step
    let waits = std::iter::once(None).chain(HTTP_RECOVERY_BACKOFF.iter().map(Some));
    let total = HTTP_RECOVERY_BACKOFF.len() + 1;

    for (idx, wait_before) in waits.enumerate() {
        let attempt = idx + 1;

        if let Some(wait) = wait_before {
            // Abort the sleep promptly on shutdown instead of holding the claim.
            tokio::select! {
                _ = tokio::time::sleep(*wait) => {}
                _ = cancel.cancelled() => return,
            }
        }
        if cancel.is_cancelled() {
            return;
        }

        // Re-check guards each attempt: a config toggle-off / shutdown can land between attempts (same LocalSet)
        if actions.is_in_shutting_down(&server) {
            record_http_recovery_skipped(&server, SkipReason::ShuttingDown);
            return;
        }
        if !actions.is_http_server_configured(&server).await {
            record_http_recovery_skipped(&server, SkipReason::Disabled);
            return;
        }

        record_http_recovery_attempted(&server);
        match actions.reset_http_client(&server).await {
            Ok(()) => {
                tracing::info!(
                    server = %server,
                    attempt,
                    "in-place HTTP transport recovery succeeded",
                );
                record_http_recovery_succeeded(&server);
                return;
            }
            Err(reason) => {
                // Keep retrying; the `Pending` client keeps lazy recovery alive.
                tracing::warn!(
                    server = %server,
                    attempt,
                    %reason,
                    "in-place HTTP transport recovery attempt failed",
                );
            }
        }
    }

    // Ladder exhausted; park the server
    // A later tool call still triggers lazy recovery via `ensure_initialized`
    record_http_recovery_exhausted(&server);
    tracing::warn!(
        server = %server,
        attempts = total,
        "in-place HTTP transport recovery exhausted; server parked until next tool call",
    );
}

/// Build a wire payload and hand it to the actions' `push_status` hook.
fn push(
    actions: &dyn RestartActions,
    session_id: &str,
    server: &str,
    status: McpServerStatus,
    reason: McpServerStatusReason,
    detail: Option<String>,
) {
    let payload = McpServerStatusPayload {
        session_id: session_id.to_string(),
        name: server.to_string(),
        source: classify_source(server),
        status,
        reason,
        detail,
        tools: None,
    };
    actions.push_status(&payload);
}

/// Serialize a [`McpServerStatusPayload`] and send it to the gateway as an ACP `x.ai/mcp/server_status` notification.
/// Failures are logged and dropped; restart-task pushes must not block the session actor.
/// Public so production impls and tests can wrap a gateway sender without reaching into private dispatcher internals.
pub(crate) fn forward_status(
    gateway: &xai_acp_lib::AcpAgentGatewaySender,
    payload: &McpServerStatusPayload,
) {
    let raw = match serde_json::value::to_raw_value(payload) {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(
                server = %payload.name,
                error = %e,
                "auto-restart: failed to serialize mcp/server_status payload",
            );
            return;
        }
    };
    gateway.forward_fire_and_forget(acp::ExtNotification::new(SERVER_STATUS_METHOD, raw.into()));
}

// ── telemetry helpers (tracing-as-metrics; see module doc § Telemetry) ──

fn record_attempted(server: &str, attempt: usize) {
    tracing::info!(
        target: "metrics.mcp.auto_restart.attempted",
        server = %server,
        attempt,
    );
}
fn record_succeeded(server: &str, attempt: usize) {
    tracing::info!(target: "metrics.mcp.auto_restart.succeeded", server = %server, attempt);
}
fn record_exhausted(server: &str) {
    tracing::info!(target: "metrics.mcp.auto_restart.exhausted", server = %server);
}
fn record_skipped(server: &str, reason: SkipReason) {
    tracing::info!(
        target: "metrics.mcp.auto_restart.skipped",
        server = %server,
        reason = reason.as_label(),
    );
}

// ── in-place HTTP recovery metrics (kept separate from auto_restart.* so
//    operators can distinguish stdio respawn from HTTP transport reset) ──

fn record_http_recovery_attempted(server: &str) {
    tracing::info!(target: "metrics.mcp.http_recovery.attempted", server = %server);
}
fn record_http_recovery_succeeded(server: &str) {
    tracing::info!(target: "metrics.mcp.http_recovery.succeeded", server = %server);
}
fn record_http_recovery_exhausted(server: &str) {
    tracing::info!(target: "metrics.mcp.http_recovery.exhausted", server = %server);
}
fn record_http_recovery_skipped(server: &str, reason: SkipReason) {
    tracing::info!(
        target: "metrics.mcp.http_recovery.skipped",
        server = %server,
        reason = reason.as_label(),
    );
}

