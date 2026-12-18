//! Feedback extension endpoints disabled (retaining `x.ai/btw` delegation).

#![allow(dead_code, unused_variables)]

use agent_client_protocol as acp;

use crate::agent::MvpAgent;

type ExtResult = Result<acp::ExtResponse, acp::Error>;

pub const FEEDBACK_DISABLED_MESSAGE: &str =
    "Feedback submission is disabled in this lightweight local build.";

pub async fn handle(agent: &MvpAgent, args: &acp::ExtRequest) -> ExtResult {
    if args.method.as_ref() == "x.ai/btw" {
        return super::btw::handle_btw(agent, args).await;
    }
    Err(acp::Error::invalid_params().data(FEEDBACK_DISABLED_MESSAGE))
}
