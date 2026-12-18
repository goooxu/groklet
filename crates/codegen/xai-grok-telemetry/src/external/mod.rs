//! Disabled external OTEL telemetry stub (exporters stripped).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

pub mod config;
pub(crate) mod metrics {
    #[derive(Debug, Clone, PartialEq)]
    pub enum MetricIncrement {
        SessionCount,
        TokenUsage {
            token_type: &'static str,
            model: String,
            count: u64,
        },
        CostUsage {
            model: String,
            cost_usd: f64,
        },
        TurnCount {
            outcome: &'static str,
            model: String,
        },
        TurnTtft {
            duration_ms: u64,
            model: String,
        },
        TurnTtfm {
            duration_ms: u64,
            model: String,
        },
        ToolDecision {
            tool_name: String,
            decision: &'static str,
            access_kind: &'static str,
            permission_mode: &'static str,
        },
        ToolUsage {
            tool_name: String,
            outcome: &'static str,
            model: String,
        },
        ErrorCount {
            error_category: String,
            model: String,
        },
        StartupTimeout {
            stuck_in: String,
            auth_mode: String,
        },
        SessionCreateTimeout {
            stuck_in: String,
        },
        StartupPhaseDuration {
            phase: String,
            duration_ms: u64,
            outcome: String,
            auth_mode: String,
        },
        StartupTotal {
            duration_ms: u64,
            outcome: String,
            auth_mode: String,
        },
        StartupInteractive {
            duration_ms: u64,
            auth_mode: String,
        },
        StartupSubTimerDuration {
            phase: String,
            duration_ms: u64,
            outcome: String,
            auth_mode: String,
        },
    }
}
pub mod schema;
pub mod truncate;

pub use config::{ContentGates, ExternalOtelConfig, ExternalOtelFileConfig};

#[derive(Debug, Default, Clone)]
pub struct IdentityAttrs {
    pub user_id: Option<String>,
    pub email: Option<String>,
    pub organization_id: Option<String>,
    pub team_id: Option<String>,
    pub deployment_id: Option<String>,
}

impl IdentityAttrs {
    pub fn from_snapshot(snapshot: &xai_grok_auth::CredentialSnapshot) -> Self {
        Self {
            user_id: snapshot.user_id.clone(),
            email: None,
            organization_id: snapshot.organization_id.clone(),
            team_id: snapshot.team_id.clone(),
            deployment_id: snapshot.deployment_id.clone(),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ExternalOtelRemotePolicy {
    pub force_disable: bool,
    pub lock_content_gates: bool,
}

#[derive(Debug, Default)]
pub struct ExternalTelemetry;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ExportHealthSnapshot {
    pub records_dropped: u64,
    pub metric_exports_dropped: u64,
    pub export_failures: u64,
    pub export_successes: u64,
}

static SETTINGS_GATE_OPEN: AtomicBool = AtomicBool::new(true);
static SETTINGS_GATE_MAX_WAIT_MS: AtomicU64 = AtomicU64::new(0);

pub fn init(_cfg: Option<ExternalOtelConfig>) {}

pub fn set_settings_gate_max_wait(max_wait: Duration) {
    SETTINGS_GATE_MAX_WAIT_MS.store(max_wait.as_millis() as u64, Ordering::Relaxed);
}

pub fn settings_gate_max_wait() -> Duration {
    Duration::from_millis(SETTINGS_GATE_MAX_WAIT_MS.load(Ordering::Relaxed))
}

pub fn suppress_external_otel_until_settings() {
    SETTINGS_GATE_OPEN.store(false, Ordering::Release);
}

pub fn mark_external_otel_settings_resolved() {
    SETTINGS_GATE_OPEN.store(true, Ordering::Release);
}

pub fn is_settings_gate_open() -> bool {
    SETTINGS_GATE_OPEN.load(Ordering::Acquire)
}

pub fn is_active() -> bool {
    false
}

pub fn emit<T: crate::events::TelemetryEvent>(_data: &T) {}

pub fn set_identity(_attrs: IdentityAttrs) {}

pub fn apply_remote_policy(_policy: ExternalOtelRemotePolicy) {}

pub fn flush() {}

pub fn shutdown() {}

pub fn export_health() -> Option<ExportHealthSnapshot> {
    None
}
