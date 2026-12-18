//! Disabled Prometheus metrics stub for xai-computer-hub-sdk.
#![allow(unused_imports, dead_code)]

mod inner {
    #[cfg(test)]
    static TEST_HEARTBEAT_PONG_DROPPED: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(0);

    pub(crate) fn pool_connections_inc() {}
    pub(crate) fn pool_connections_dec() {}
    pub(crate) fn pool_evictions_inc() {}
    pub(crate) fn reconnect_succeeded() {}
    pub(crate) fn reconnect_failed(_reason: &str) {}
    pub(crate) fn reconnect_duration_observe(_secs: f64) {}
    pub(crate) fn reconnect_cause(_cause: &str) {}
    pub(crate) fn disconnect_detail_class(_cause: &str, _detail_class: &str) {}
    pub(crate) fn reconnect_gap_observe(_secs: f64) {}
    pub(crate) fn call_dispatch_observe(_secs: f64) {}
    pub(crate) fn demux_inbox_depth_set(_depth: i64) {}
    pub(crate) fn call_id_collision() {}
    pub fn harness_connect(_status: &str, _sampler: &str) {}
    pub(crate) fn session_event(_event_type: &str) {}
    pub(crate) fn session_op_observe(_op: &str, _status: &str, _secs: f64) {}
    pub(crate) fn session_soft_rebind() {}
    pub(crate) fn no_handler() {}
    pub(crate) fn hook_send(_hook_type: &str) {}
    pub(crate) fn progress_frame_forwarded() {}
    pub(crate) fn cancel_hook_received() {}
    pub(crate) fn writer_sink_send_error() {}
    pub(crate) fn reconnect_writer_resume() {}
    pub(crate) fn liveness_deadline_expired() {}
    pub(crate) fn auth_refresh_refused(_reason: &'static str) {}
    pub(crate) fn heartbeat_pong_dropped() {
        #[cfg(test)]
        TEST_HEARTBEAT_PONG_DROPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn heartbeat_pong_dropped_count() -> u64 {
        TEST_HEARTBEAT_PONG_DROPPED.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn cancel_applied(_calls: u64) {}
    pub(crate) fn cancel_pending_tombstoned() {}
    pub(crate) fn cancel_no_target() {}
    pub(crate) fn tool_call_rejected_overloaded() {}
    pub(crate) fn inbox_full_request_rejected() {}
    pub(crate) fn inbox_full_reject_send_failed() {}
    pub(crate) fn inbox_full_notification_dropped() {}
    pub(crate) fn serve_replay_timeout() {}
    pub(crate) fn notif_lagged_recovered() {}
    pub(crate) fn early_notif_buffered(_frames: u64) {}
    pub(crate) fn tool_call_inflight_inc(_scope: &str) {}
    pub(crate) fn tool_call_inflight_dec(_scope: &str) {}
    pub(crate) fn admission_wait_observe(_secs: f64) {}
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum OidcRefreshOutcome {
        SkippedNotExpired,
        SkippedRecentAttempt,
        Ok,
        FailedUsedStale,
    }
    pub(crate) fn oidc_refresh_observe(_outcome: OidcRefreshOutcome, _secs: Option<f64>) {}
}

pub(crate) use inner::OidcRefreshOutcome;
pub(crate) use inner::admission_wait_observe;
pub(crate) use inner::auth_refresh_refused;
pub(crate) use inner::call_dispatch_observe;
pub(crate) use inner::call_id_collision;
pub(crate) use inner::cancel_applied;
pub(crate) use inner::cancel_hook_received;
pub(crate) use inner::cancel_no_target;
pub(crate) use inner::cancel_pending_tombstoned;
pub(crate) use inner::demux_inbox_depth_set;
pub(crate) use inner::disconnect_detail_class;
pub(crate) use inner::early_notif_buffered;
pub(crate) use inner::heartbeat_pong_dropped;
#[cfg(test)]
pub(crate) use inner::heartbeat_pong_dropped_count;
pub(crate) use inner::hook_send;
pub(crate) use inner::inbox_full_notification_dropped;
pub(crate) use inner::inbox_full_reject_send_failed;
pub(crate) use inner::inbox_full_request_rejected;
pub(crate) use inner::liveness_deadline_expired;
pub(crate) use inner::no_handler;
pub(crate) use inner::notif_lagged_recovered;
pub(crate) use inner::oidc_refresh_observe;
pub(crate) use inner::pool_connections_dec;
pub(crate) use inner::pool_connections_inc;
pub(crate) use inner::pool_evictions_inc;
pub(crate) use inner::progress_frame_forwarded;
pub(crate) use inner::reconnect_cause;
pub(crate) use inner::reconnect_duration_observe;
pub(crate) use inner::reconnect_failed;
pub(crate) use inner::reconnect_gap_observe;
pub(crate) use inner::reconnect_succeeded;
pub(crate) use inner::reconnect_writer_resume;
pub(crate) use inner::serve_replay_timeout;
pub(crate) use inner::session_event;
pub(crate) use inner::session_op_observe;
pub(crate) use inner::session_soft_rebind;
pub(crate) use inner::tool_call_inflight_dec;
pub(crate) use inner::tool_call_inflight_inc;
pub(crate) use inner::tool_call_rejected_overloaded;
pub(crate) use inner::writer_sink_send_error;
pub use inner::harness_connect;
