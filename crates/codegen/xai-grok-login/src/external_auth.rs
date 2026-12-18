//! Disabled external auth command stub (API-key-only build).

#![allow(dead_code, unused_variables)]

use crate::model::GrokAuth;

#[derive(Debug, thiserror::Error)]
pub enum ExternalRefreshError {
    #[error("External auth provider is disabled in this API-key-only build")]
    Disabled,
    #[error("Command failed: {0}")]
    CommandFailed(String),
    #[error("Invalid output: {0}")]
    InvalidOutput(String),
}

pub fn parse_output(_output: &std::process::Output) -> anyhow::Result<GrokAuth> {
    anyhow::bail!("External auth provider is disabled in this API-key-only build")
}

pub async fn run_external_refresh(_command: &str) -> Result<GrokAuth, ExternalRefreshError> {
    Err(ExternalRefreshError::Disabled)
}

pub async fn refresh_with_command(
    _command: &str,
    _previous: &GrokAuth,
) -> Result<GrokAuth, ExternalRefreshError> {
    Err(ExternalRefreshError::Disabled)
}
