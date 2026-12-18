//! Disabled managed-config refresh supervisor stub (enterprise cloud config stripped).

use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use xai_grok_login::{AuthManager, GrokAuth};

use super::response::ManagedConfigError;

pub const SESSION_START_AUTH_DEADLINE: std::time::Duration = std::time::Duration::from_secs(8);
pub const SESSION_START_SYNC_DEADLINE: std::time::Duration = std::time::Duration::from_secs(8);

#[derive(Debug, Default)]
pub struct ManagedConfigRefresher;

impl ManagedConfigRefresher {
    pub fn cancel(&self) {}
}

pub fn start_refresh_supervisor(_auth_manager: &Arc<AuthManager>) {}

pub fn take_refresh_supervisor() -> Option<ManagedConfigRefresher> {
    None
}

pub fn spawn_refresh_supervisor(
    _cancel: &CancellationToken,
    _auth_manager: Arc<AuthManager>,
) -> ManagedConfigRefresher {
    ManagedConfigRefresher
}

pub async fn sync() -> Result<bool, ManagedConfigError> {
    Ok(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagedConfigSync {
    Updated { is_team: bool },
    Staged,
    Unchanged,
    Skipped,
    Failed,
}

pub async fn post_login_sync(_authenticated: Option<GrokAuth>) -> ManagedConfigSync {
    ManagedConfigSync::Skipped
}

pub fn policy_repair_pending() -> bool {
    false
}

pub async fn ensure_managed_policy_present(_auth_manager: &Arc<AuthManager>) {}

#[derive(Debug)]
pub enum SetupOutcome {
    Installed,
    NothingConfigured,
    Staged,
    Skipped,
    Failed(ManagedConfigError),
}

#[derive(Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupReport {
    pub source: Option<&'static str>,
    pub configured: bool,
    pub deployment_id: Option<String>,
    pub team_id: Option<String>,
    pub managed_config: Option<String>,
    pub requirements: Option<String>,
    pub fail_closed: bool,
}

pub async fn fetch_setup_report() -> Result<SetupReport, ManagedConfigError> {
    Ok(SetupReport::default())
}

pub async fn run_setup() -> SetupOutcome {
    SetupOutcome::NothingConfigured
}
