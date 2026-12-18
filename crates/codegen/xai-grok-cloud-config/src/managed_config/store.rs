//! Disabled managed-config store stub (enterprise cloud config stripped).

pub const MANAGED_ARTIFACT_FILES: [&str; 4] = [
    "managed_config.toml",
    "requirements.toml",
    "managed_config.claim",
    "managed_config.staged.toml",
];

pub fn clear_orphan() {}

pub fn resolve_deployment_id(_deployment_key: Option<&str>) -> Option<String> {
    None
}

pub fn resolve_deployment_key() -> Option<String> {
    None
}

pub fn is_fetch_enabled() -> bool {
    false
}

pub fn has_principal() -> bool {
    false
}

pub(super) fn managed_principal_present() -> bool {
    false
}

pub fn current_serving_identity() -> xai_grok_config::ServingIdentity {
    xai_grok_config::ServingIdentity::None
}

pub fn classify_auth_mode() -> xai_grok_telemetry::startup::AuthMode {
    xai_grok_telemetry::startup::AuthMode::Personal
}
