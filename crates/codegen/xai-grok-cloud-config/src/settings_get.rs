//! Disabled startup remote-settings fetcher stub (cloud config stripped).

use std::time::Duration;
use tokio_util::sync::CancellationToken;
use xai_grok_config::RemoteSettings;
use xai_grok_login::{GrokAuth, GrokComConfig};

use crate::commit::PolicyRepairPending;
use crate::settings_endpoint::SettingsEndpoint;
use crate::settings_fetch::SettingsFetch;

#[derive(Debug, Clone)]
pub struct SettingsQuery {
    pub(crate) auth: Option<GrokAuth>,
    pub(crate) endpoint: SettingsEndpoint,
}

impl SettingsQuery {
    pub fn from_auth(auth: Option<GrokAuth>) -> Self {
        Self {
            auth,
            endpoint: SettingsEndpoint::new(String::new(), None),
        }
    }

    pub fn from_endpoints(
        _endpoints: &xai_grok_config::EndpointsConfig,
        auth: GrokAuth,
        _grok_com_config: GrokComConfig,
    ) -> Self {
        Self::from_auth(Some(auth))
    }

    pub fn auth(&self) -> Option<&GrokAuth> {
        self.auth.as_ref()
    }

    pub fn resolve(auth: Option<GrokAuth>, _grok_com_config: Option<GrokComConfig>) -> Self {
        Self::from_auth(auth)
    }
}

#[derive(Debug, Clone, Default)]
pub struct SettingsOutcome {
    settings: Option<RemoteSettings>,
    attempted: bool,
}

impl SettingsOutcome {
    pub fn settings(&self) -> Option<&RemoteSettings> {
        self.settings.as_ref()
    }

    pub fn attempted(&self) -> bool {
        self.attempted
    }

    pub fn install_allowed(
        &self,
        _grok_com_config: &GrokComConfig,
        _auth: Option<&GrokAuth>,
        _policy_repair_pending: PolicyRepairPending,
    ) -> bool {
        false
    }
}

#[derive(Debug, Clone)]
pub enum SettingsWait {
    Ready(Box<SettingsOutcome>),
    TimedOut,
    Cancelled,
}

pub fn is_eligible(_query: &SettingsQuery, _policy_repair_pending: PolicyRepairPending) -> bool {
    false
}

#[cfg(any(test, feature = "test-support"))]
pub fn reset_startup_settings_for_tests() {}

#[cfg(any(test, feature = "test-support"))]
pub async fn get_settings(
    _query: SettingsQuery,
    _policy_repair_pending: PolicyRepairPending,
) -> SettingsOutcome {
    SettingsOutcome::default()
}

pub async fn fetch_settings_live(
    _query: SettingsQuery,
    _policy_repair_pending: PolicyRepairPending,
) -> SettingsFetch {
    SettingsFetch::Retry
}

pub async fn await_startup_settings(
    _query: SettingsQuery,
    _deadline: Duration,
    _cancel: &CancellationToken,
    _policy_repair_pending: PolicyRepairPending,
) -> SettingsWait {
    SettingsWait::Ready(Box::new(SettingsOutcome::default()))
}

pub fn consume_wait(
    _wait: SettingsWait,
    _auth: Option<&GrokAuth>,
    _grok_com_config: &GrokComConfig,
    _policy_repair_pending: PolicyRepairPending,
) -> Option<RemoteSettings> {
    None
}

pub async fn get_startup_settings(
    _query: SettingsQuery,
    _policy_repair_pending: PolicyRepairPending,
) -> Option<RemoteSettings> {
    None
}

pub fn warm_startup_settings(_query: SettingsQuery, _policy_repair_pending: PolicyRepairPending) {}

pub fn block_on_startup_settings(
    _query: SettingsQuery,
    _deadline: Duration,
    _cancel: &CancellationToken,
    _policy_repair_pending: PolicyRepairPending,
) -> SettingsWait {
    SettingsWait::Ready(Box::new(SettingsOutcome::default()))
}
