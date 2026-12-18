//! Disabled cloud session-share extension stub (pure local agent build).

use agent_client_protocol as acp;

use crate::agent::MvpAgent;
use crate::extensions::ExtResult;

pub async fn handle(_agent: &MvpAgent, _args: &acp::ExtRequest) -> ExtResult {
    Err(acp::Error::invalid_params().data("Cloud session sharing is disabled in this pure-local build"))
}
