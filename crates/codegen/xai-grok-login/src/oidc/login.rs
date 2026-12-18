//! Disabled OIDC browser login stub (API-key-only lightweight build).

use std::sync::Arc;
use crate::config::{GrokComConfig, OidcAuthConfig};
use crate::manager::AuthManager;
use crate::model::GrokAuth;

pub fn callback_page(_title: &str, _message: &str, _is_success: bool) -> String {
    String::new()
}

pub async fn run_login_flow(
    _config: &GrokComConfig,
    _auth_manager: &Arc<AuthManager>,
    _channels: Option<super::super::flow::AuthChannels>,
) -> anyhow::Result<(GrokAuth, bool)> {
    anyhow::bail!("Browser OIDC login is disabled in this API-key-only build. Set XAI_API_KEY instead.")
}

pub async fn run_login_flow_with_config(
    _oidc: &OidcAuthConfig,
    _auth_manager: &Arc<AuthManager>,
    _channels: Option<super::super::flow::AuthChannels>,
) -> anyhow::Result<(GrokAuth, bool)> {
    anyhow::bail!("Browser OIDC login is disabled in this API-key-only build. Set XAI_API_KEY instead.")
}
