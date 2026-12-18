//! Disabled managed-config entrypoints (enterprise cloud config stripped).

mod policy;
mod response;
mod store;
mod supervisor;

pub use policy::ManagedPolicyRefusal;
pub use response::ManagedConfigError;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub use store::MANAGED_ARTIFACT_FILES;
pub use store::{
    classify_auth_mode, clear_orphan, current_serving_identity, has_principal, is_fetch_enabled,
    resolve_deployment_id, resolve_deployment_key,
};
pub use supervisor::policy_repair_pending;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub use supervisor::{ManagedConfigRefresher, spawn_refresh_supervisor, take_refresh_supervisor};
pub use supervisor::{
    ManagedConfigSync, SESSION_START_AUTH_DEADLINE, SESSION_START_SYNC_DEADLINE, SetupOutcome,
    SetupReport, ensure_managed_policy_present, fetch_setup_report, post_login_sync, run_setup,
    start_refresh_supervisor, sync,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchProfile {
    Personal,
    Managed,
}

pub fn startup_profile() -> LaunchProfile {
    LaunchProfile::Personal
}

#[cfg(any(test, feature = "test-support"))]
pub fn clear_startup_profile_for_tests() {}

pub fn managed_policy_gate() -> Result<(), ManagedPolicyRefusal> {
    Ok(())
}
