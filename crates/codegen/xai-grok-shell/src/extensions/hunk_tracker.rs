//! Hunk tracker ACP extension stub (hunk tracking / git integration removed).

use agent_client_protocol as acp;

use super::ExtResult;
use crate::agent::MvpAgent;

pub async fn handle(
    _agent: &MvpAgent,
    _ops: &xai_grok_workspace::WorkspaceOps,
    _args: &acp::ExtRequest,
) -> ExtResult {
    Err(acp::Error::method_not_found())
}
