//! Disabled OIDC protocol stub (OAuth/OIDC and jsonwebtoken removed).

#![allow(dead_code, unused_variables)]

use crate::config::{ForceLoginTeam, GrokComConfig};

#[derive(Debug, thiserror::Error)]
pub(super) enum OidcError {
    #[error("OIDC login is disabled in this API-key-only lightweight build")]
    Disabled,
}

pub fn with_alpha_test_key(builder: reqwest::RequestBuilder, _url: &str) -> reqwest::RequestBuilder {
    builder
}

pub fn is_configured(_config: &GrokComConfig) -> bool {
    false
}

pub fn peek_access_token_principal(_access_token: &str) -> Option<(String, String, Option<String>)> {
    None
}

pub fn peek_access_token_principal_id(_access_token: &str) -> Option<String> {
    None
}

pub fn resolve_login_principal_policy(_cfg: &GrokComConfig) -> Option<ForceLoginTeam> {
    None
}

pub fn login_principal_policy(_cfg: &GrokComConfig) -> Option<ForceLoginTeam> {
    None
}

pub fn enforce_login_principal(
    _policy: Option<&ForceLoginTeam>,
    _principal_id: Option<&str>,
) -> anyhow::Result<()> {
    Ok(())
}

pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

pub fn generate_pkce() -> Pkce {
    Pkce {
        verifier: String::new(),
        challenge: String::new(),
    }
}
