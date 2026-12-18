//! Build the strategy report from a dispatch outcome plus the request gate,
//! and relay the daemon's redirect telemetry ring to the host's `log_event`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use xai_fast_worktree::{
    ArmSkip, GroveHardFail, GroveSkip, NfsWorktreeClient, NfsWorktreeOpts, WorktreeReport,
};
use xai_grok_telemetry::events::{
    CloneCancellationDisposition, CloneDaemonCapabilityClass, CloneFallbackReason, CloneOutcome,
    CloneStrategy, CloneTransport, RedirectEvent, WorktreeEnded, WorktreeLifecycle,
};
use xai_grok_telemetry::session_ctx::log_event;
use xai_grok_workspace_types::rpc::worktree::{
    StrategyReport, WorktreeType, is_grove_resolved, transport_for_resolved,
};

/// Budget for one whole drain. The fetch gets all of it and the ack gets what
/// is left, but `NfsWorktreeClient::call` applies the value it is handed to
/// connect, write, and read separately, so a daemon that accepts and stalls
/// costs at most about three times the remaining budget per call before the
/// ack is skipped.
const REDIRECT_EVENTS_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

pub(super) struct WorktreeEndedEmit<'a> {
    pub lifecycle: WorktreeLifecycle,
    pub outcome: CloneOutcome,
    pub duration_ms: u64,
    pub grove_enabled: bool,
    pub grove_gate_source: Option<&'a str>,
    pub requested_type: WorktreeType,
    pub rewrite_reason: Option<&'a str>,
    pub worktree: Option<&'a WorktreeReport>,
    pub cancellation_disposition: Option<CloneCancellationDisposition>,
    pub builder_failure: Option<CloneFallbackReason>,
}

pub(super) fn emit_worktree_ended(emit: WorktreeEndedEmit<'_>) -> WorktreeEnded {
    let report = emit.worktree.map(|worktree| {
        report_from_worktree(
            emit.grove_enabled,
            emit.grove_gate_source,
            emit.requested_type,
            emit.rewrite_reason,
            worktree,
        )
    });
    let requested = report
        .as_ref()
        .and_then(|r| r.requested_strategy.as_deref())
        .unwrap_or_else(|| {
            requested_strategy(
                emit.grove_enabled,
                emit.grove_gate_source,
                emit.requested_type,
            )
        });
    let event = WorktreeEnded {
        lifecycle: emit.lifecycle,
        duration_ms: emit.duration_ms,
        outcome: emit.outcome,
        transport: report
            .as_ref()
            .and_then(|r| r.transport.as_deref())
            .and_then(CloneTransport::from_transport_str),
        requested_strategy: CloneStrategy::from_strategy_str(requested),
        resolved_strategy: report
            .as_ref()
            .and_then(|r| r.resolved_strategy.as_deref())
            .and_then(CloneStrategy::from_strategy_str),
        fallback_reason: classify_fallback(
            emit.grove_enabled,
            emit.grove_gate_source,
            emit.worktree.map(|w| w.resolved_strategy),
            emit.rewrite_reason,
            emit.worktree.map(|w| w.skipped.as_slice()).unwrap_or(&[]),
            emit.builder_failure,
        ),
        cancellation_disposition: emit.cancellation_disposition,
        daemon_capability_class: report
            .as_ref()
            .and_then(|r| r.daemon_capability_class.as_deref())
            .and_then(CloneDaemonCapabilityClass::from_class_str),
    };
    log_event(event.clone());
    drain_redirect_events(&event);
    #[cfg(test)]
    LAST_WORKTREE_ENDED.with(|slot| {
        *slot.borrow_mut() = Some(event.clone());
    });
    event
}

/// Set while one drain is in flight, so concurrent worktree ends in one
/// process do not both fetch and log the same unacked entries.
static REDIRECT_DRAIN_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// Holds `REDIRECT_DRAIN_IN_FLIGHT`. Releasing on `Drop` keeps the flag from
/// wedging shut when tokio drops the spawned closure unrun at runtime shutdown
/// or when the drain panics.
#[must_use]
struct RedirectDrainGuard;

impl RedirectDrainGuard {
    fn try_acquire() -> Option<Self> {
        REDIRECT_DRAIN_IN_FLIGHT
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
            .then_some(RedirectDrainGuard)
    }
}

impl Drop for RedirectDrainGuard {
    fn drop(&mut self) {
        REDIRECT_DRAIN_IN_FLIGHT.store(false, Ordering::Release);
    }
}

/// worker thread. Only a grove-backed worktree talked to the daemon, and a
/// host with telemetry off must not ack entries a telemetry-enabled peer
/// sharing the daemon would have logged.
pub(crate) fn drain_redirect_events(event: &WorktreeEnded) {
    if event.transport.is_none()
        || !xai_grok_telemetry::is_enabled()
        || tokio::runtime::Handle::try_current().is_err()
    {
        return;
    }
    let Some(guard) = RedirectDrainGuard::try_acquire() else {
        return;
    };
    let opts = NfsWorktreeOpts::default();
    #[cfg(test)]
    let opts = NfsWorktreeOpts {
        control_sock: REDIRECT_DRAIN_CONTROL_SOCK.with(|slot| slot.borrow().clone()),
        ..opts
    };
    // The ring is daemon-wide, so its entries carry no session id; the
    // blocking thread has no task-local session context and none is wanted.
    tokio::task::spawn_blocking(move || {
        let _in_flight = guard;
        drain_redirect_events_sync(&NfsWorktreeClient::from_opts(&opts));
    });
}

/// Blocking drain, decode, log, then ack through the last seq seen. Returns
/// `(logged, undecodable)`. Delivery is at least once, since the ring keeps an
/// entry until acked and a host that dies mid-translation, or a second host
/// sharing the daemon, logs it again. Undecodable entries are acked too,
/// because the host cannot use them and leaving them would block the ring
/// forever.
fn drain_redirect_events_sync(client: &NfsWorktreeClient) -> (usize, usize) {
    // Each call receives the time left on this deadline and applies it per
    // socket operation, so the deadline bounds the ack's start, not the total.
    let deadline = Instant::now() + REDIRECT_EVENTS_DRAIN_TIMEOUT;
    let (values, next_seq) = match client.redirect_events(0, REDIRECT_EVENTS_DRAIN_TIMEOUT) {
        Ok(reply) => reply,
        Err(_) => {
            tracing::debug!("redirect telemetry drain skipped; daemon unreachable or too old");
            return (0, 0);
        }
    };
    if values.is_empty() {
        return (0, 0);
    }
    let mut logged = 0;
    let mut undecodable = 0;
    for value in values {
        match serde_json::from_value::<RedirectEvent>(value) {
            Ok(event) => {
                log_redirect_event(event);
                logged += 1;
            }
            // The serde message would echo daemon-supplied text; the count is enough.
            Err(_) => undecodable += 1,
        }
    }
    tracing::debug!(logged, undecodable, "redirect telemetry drained");
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        tracing::debug!("redirect telemetry ack skipped; drain budget spent, entries stay queued");
    } else if client
        .redirect_events(next_seq.saturating_sub(1), remaining)
        .is_err()
    {
        tracing::debug!("redirect telemetry ack failed; entries stay queued");
    }
    (logged, undecodable)
}

fn log_redirect_event(event: RedirectEvent) {
    #[cfg(test)]
    LOGGED_REDIRECT_EVENTS.with(|slot| slot.borrow_mut().push(event.clone()));
    match event {
        RedirectEvent::Applied(applied) => log_event(applied),
        RedirectEvent::FixupFailed(failed) => log_event(failed),
        RedirectEvent::Demoted(demoted) => log_event(demoted),
        RedirectEvent::Overwrite(overwrite) => log_event(overwrite),
        RedirectEvent::LimitHit(hit) => log_event(hit),
    }
}

fn classify_fallback(
    grove_enabled: bool,
    grove_gate_source: Option<&str>,
    resolved: Option<&str>,
    rewrite_reason: Option<&str>,
    skipped: &[ArmSkip],
    builder_failure: Option<CloneFallbackReason>,
) -> Option<CloneFallbackReason> {
    if !grove_enabled {
        return match grove_gate_source {
            Some("remote_kill") => Some(CloneFallbackReason::RemoteKill),
            _ => None,
        };
    }
    if builder_failure.is_some() {
        return builder_failure;
    }
    if resolved.is_some_and(is_grove_resolved) {
        return None;
    }
    if let Some(skip) = skipped.iter().find(|s| s.arm.is_grove()) {
        return Some(match skip.grove_skip {
            Some(grove) => map_grove_skip(grove),
            None => CloneFallbackReason::Other,
        });
    }
    if rewrite_reason == Some(xai_fast_worktree::SKIP_SOURCE_IS_GROVE_MOUNT) {
        return Some(CloneFallbackReason::SourceIsGrove);
    }
    None
}

pub(super) fn emit_failed_without_report(
    lifecycle: WorktreeLifecycle,
    grove_enabled: bool,
    grove_gate_source: Option<&str>,
    requested_type: WorktreeType,
) {
    emit_worktree_ended(WorktreeEndedEmit {
        lifecycle,
        outcome: CloneOutcome::Failed,
        duration_ms: 0,
        grove_enabled,
        grove_gate_source,
        requested_type,
        rewrite_reason: None,
        worktree: None,
        cancellation_disposition: None,
        builder_failure: None,
    });
}

pub(super) fn fallback_from_builder_err(err: &anyhow::Error) -> Option<CloneFallbackReason> {
    match xai_fast_worktree::grove_hard_fail(err) {
        Some(GroveHardFail::InFlight) => Some(CloneFallbackReason::InFlight),
        Some(
            GroveHardFail::StorageFull
            | GroveHardFail::IdentityConflict
            | GroveHardFail::DestStillMounted,
        ) => Some(CloneFallbackReason::Other),
        None => None,
    }
}

fn map_grove_skip(skip: GroveSkip) -> CloneFallbackReason {
    match skip {
        #[cfg(target_os = "linux")]
        GroveSkip::FuseUnavailable => CloneFallbackReason::FuseUnavailable,
        #[cfg(target_os = "linux")]
        GroveSkip::PrivateMountNamespace => CloneFallbackReason::Other,
        #[cfg(windows)]
        GroveSkip::ProjfsUnavailable => CloneFallbackReason::ProjfsUnavailable,
        GroveSkip::SourceIsGroveMount => CloneFallbackReason::SourceIsGrove,
        GroveSkip::DaemonDeclined => CloneFallbackReason::DaemonDeclined,
        GroveSkip::PreserveOnLinkedView
        | GroveSkip::MountTableInconclusive
        | GroveSkip::PreserveOnInconclusiveLinkedView
        | GroveSkip::JjSourceRepo
        | GroveSkip::PreserveNonHeadRef
        | GroveSkip::HeadUnreadableAfterAdopt => CloneFallbackReason::Other,
    }
}

#[cfg(test)]
std::thread_local! {
    static LAST_WORKTREE_ENDED: std::cell::RefCell<Option<WorktreeEnded>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(super) fn last_worktree_ended_for_test() -> Option<WorktreeEnded> {
    LAST_WORKTREE_ENDED.with(|slot| slot.borrow_mut().take())
}

#[cfg(test)]
std::thread_local! {
    static LOGGED_REDIRECT_EVENTS: std::cell::RefCell<Vec<RedirectEvent>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn take_logged_redirect_events_for_test() -> Vec<RedirectEvent> {
    LOGGED_REDIRECT_EVENTS.with(|slot| std::mem::take(&mut *slot.borrow_mut()))
}

// Where a test points the drain spawned by `emit_worktree_ended`, so a gate
// regression is observed on a fake socket instead of the host's daemon.
#[cfg(test)]
std::thread_local! {
    static REDIRECT_DRAIN_CONTROL_SOCK: std::cell::RefCell<Option<std::path::PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

pub(super) fn report_from_worktree(
    grove_enabled: bool,
    grove_gate_source: Option<&str>,
    requested_type: WorktreeType,
    rewrite_reason: Option<&str>,
    report: &WorktreeReport,
) -> StrategyReport {
    let requested = requested_strategy(grove_enabled, grove_gate_source, requested_type);
    let resolved = report.resolved_strategy;
    let grove_transport = report
        .strategy_metadata
        .as_ref()
        .and_then(|m| m.get("grove"))
        .and_then(|g| g.get("transport"))
        .and_then(|v| v.as_str());
    StrategyReport {
        requested_strategy: Some(requested.into()),
        resolved_strategy: Some(resolved.into()),
        transport: transport_for_resolved(resolved, grove_transport).map(str::to_owned),
        // The adopt reply carries no object source; only the clone path knows it.
        source_mode: None,
        fallback_reason: fallback_reason(
            grove_enabled,
            grove_gate_source,
            resolved,
            rewrite_reason,
            &report.skipped,
        ),
        daemon_capability_class: report.daemon_capability_class.map(str::to_owned),
    }
}

fn requested_strategy(
    grove_enabled: bool,
    grove_gate_source: Option<&str>,
    requested_type: WorktreeType,
) -> &'static str {
    if grove_enabled || grove_gate_source == Some("remote_kill") {
        return "grove";
    }
    match requested_type {
        WorktreeType::Linked => "linked",
        WorktreeType::Standalone => "standalone",
        WorktreeType::Git => "git",
    }
}

fn fallback_reason(
    grove_enabled: bool,
    grove_gate_source: Option<&str>,
    resolved: &str,
    rewrite_reason: Option<&str>,
    skipped: &[ArmSkip],
) -> Option<String> {
    if !grove_enabled {
        return match grove_gate_source {
            Some("remote_kill") => Some("remote Grove is off".into()),
            _ => None,
        };
    }
    if is_grove_resolved(resolved) {
        return None;
    }
    // Only a grove skip explains why grove did not run: a snapshot arm's skip
    // means an earlier arm won and grove was never reached.
    skipped
        .iter()
        .find(|s| s.arm.is_grove())
        .map(ArmSkip::to_string)
        // A pre-dispatch rewrite kept every arm from running, so it is the only
        // account of why grove did not serve this worktree.
        .or_else(|| rewrite_reason.map(str::to_owned))
}

pub(super) fn creating_progress(grove_enabled: bool) -> &'static str {
    if grove_enabled {
        "Creating worktree with Grove..."
    } else {
        "Creating worktree..."
    }
}

