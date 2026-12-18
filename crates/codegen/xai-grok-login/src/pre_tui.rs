//! Disabled pre-TUI external login stub (API-key-only build).

#![allow(dead_code, unused_variables)]

use crate::config::GrokComConfig;
use crate::model::GrokAuth;

pub fn should_attempt_pre_tui_external_login(_has_provider: bool, _stdin_is_tty: bool) -> bool {
    false
}

#[derive(Debug, Clone)]
pub enum PreTuiLoginOutcome {
    Skipped,
    SignedIn(Box<GrokAuth>),
}

pub async fn maybe_run_pre_tui_external_login(
    _grok_com_config: &GrokComConfig,
    _proxy_base_url: String,
    _force_login: bool,
    _stdin_is_tty: bool,
) -> anyhow::Result<PreTuiLoginOutcome> {
    Ok(PreTuiLoginOutcome::Skipped)
}
