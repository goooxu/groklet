//! Disabled remote web code-navigation extension stub (codebase graph stripped).

use agent_client_protocol as acp;

use crate::extensions::ExtResult;
use crate::extensions::agent_runtime::AgentRuntime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeNavEligibility {
    ClientNotWeb,
    CapabilityNotAdvertised,
    DisabledByConfig,
    NotGitRepo,
    SessionRequired,
}

pub async fn handle(
    _agent: &dyn AgentRuntime,
    _ops: &xai_grok_workspace::WorkspaceOps,
    _args: &acp::ExtRequest,
) -> ExtResult {
    Err(acp::Error::invalid_params().data("Code navigation is disabled in this pure-local build"))
}
