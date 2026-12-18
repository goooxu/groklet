//! Disabled telemetry client stub (Mixpanel & remote product analytics stripped).

use crate::config::{TelemetryConfig, TelemetryMode};
use crate::http::OriginClientInfo;
use chrono::{Local, SecondsFormat};

pub type Metadata = serde_json::Map<String, serde_json::Value>;

pub const RESERVED_EVENT_KEYS: &[&str] = &[
    "event_name",
    "event_value",
    "request_id",
    "timestamp",
    "country",
    "language",
    "user_id",
    "team_id",
    "deployment_id",
    "shell_version",
    "client_type",
    "client_version",
    "subscription_tier",
    "agent_id",
    "agent_instance_id",
];

#[derive(Clone, Debug, Default)]
pub struct TelemetryClient;

impl TelemetryClient {
    #[allow(clippy::too_many_arguments)]
    pub fn from_config(
        _config: TelemetryConfig,
        _mode: TelemetryMode,
        _user_id: Option<String>,
        _team_id: Option<String>,
        _deployment_key: Option<String>,
        _origin_client: Option<OriginClientInfo>,
        _shell_version: String,
        _subscription_tier: Option<String>,
        _http_client: reqwest::Client,
    ) -> Self {
        Self
    }
}

pub fn is_enabled() -> bool {
    false
}

pub fn is_session_metrics_enabled() -> bool {
    false
}

#[derive(Debug, Clone)]
pub struct UserContext {
    pub country: String,
    pub language: String,
    pub timestamp: String,
}

impl UserContext {
    pub fn collect() -> Self {
        Self {
            country: String::new(),
            language: String::new(),
            timestamp: Local::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        }
    }
}

pub async fn track(
    _event_name: &str,
    _request_id: &str,
    _ctx: &UserContext,
    _metadata: Metadata,
) {
}

pub fn current_mode() -> Option<TelemetryMode> {
    Some(TelemetryMode::Disabled)
}

pub fn sync_profile() {}

#[allow(clippy::too_many_arguments)]
pub fn init(
    _config: TelemetryConfig,
    _mode: TelemetryMode,
    _user_id: Option<String>,
    _team_id: Option<String>,
    _deployment_key: Option<String>,
    _origin_client: Option<OriginClientInfo>,
    _shell_version: String,
    _subscription_tier: Option<String>,
    _http_client: reqwest::Client,
) {
}

#[allow(clippy::too_many_arguments)]
pub fn init_if_needed(
    _config: TelemetryConfig,
    _mode: TelemetryMode,
    _user_id: Option<String>,
    _team_id: Option<String>,
    _deployment_key: Option<String>,
    _origin_client: Option<OriginClientInfo>,
    _shell_version: String,
    _subscription_tier: Option<String>,
    _http_client: reqwest::Client,
) {
}
