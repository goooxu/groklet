//! Disabled marketplace ACP extension stub (plugin marketplace stripped).

use agent_client_protocol as acp;

use crate::agent::MvpAgent;
use crate::extensions::ExtResult;

pub async fn handle(_agent: &MvpAgent, _args: &acp::ExtRequest) -> ExtResult {
    Err(acp::Error::invalid_params().data("Plugin marketplace is disabled in this lightweight build"))
}

pub(crate) fn purge_default_skills_installs(_grok_home: &std::path::Path) {}

pub(crate) fn ensure_official_marketplace_source(_grok_home: &std::path::Path) {}
