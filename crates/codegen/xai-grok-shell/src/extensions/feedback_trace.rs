//! Disabled feedback trace upload extension stub (pure local agent build).

use agent_client_protocol as acp;

use crate::agent::MvpAgent;
use crate::extensions::ExtResult;

pub(super) async fn handle_upload_trace(_agent: &MvpAgent, _args: &acp::ExtRequest) -> ExtResult {
    Err(acp::Error::invalid_params().data("Feedback trace upload is disabled in this pure-local build"))
}
