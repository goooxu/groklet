//! Disabled MCP elicitation stub.

use std::sync::Arc;
use tokio::sync::oneshot;

use crate::rmcp::model::{ElicitAction, ElicitRequestParams, ElicitResult};

#[derive(Debug, Clone)]
pub struct WireElicitFields {
    pub message: String,
    pub mode: xai_grok_tools::mcp_elicitation::McpElicitModeFields,
}

pub struct ElicitationJob {
    pub server_name: String,
    pub fields: WireElicitFields,
    pub response_tx: oneshot::Sender<ElicitResult>,
}

#[derive(Clone, Default)]
pub struct ElicitationInbox {
    closed: Arc<std::sync::atomic::AtomicBool>,
}

impl ElicitationInbox {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn close(&self) {
        self.closed
            .store(true, std::sync::atomic::Ordering::Release);
    }

    pub fn push(&self, job: ElicitationJob) -> Result<(), ElicitationJob> {
        Err(job)
    }

    pub async fn recv(&self) -> Option<ElicitationJob> {
        None
    }
}

#[derive(Debug, Default)]
pub struct OutboundRequest;

pub type SharedElicitationTx = Arc<parking_lot::Mutex<Option<ElicitationInbox>>>;

pub fn decline_result() -> ElicitResult {
    ElicitResult {
        action: ElicitAction::Decline,
        content: None,
    }
}

pub fn cancel_result() -> ElicitResult {
    ElicitResult {
        action: ElicitAction::Cancel,
        content: None,
    }
}

pub fn accept_result(content: Option<serde_json::Value>) -> ElicitResult {
    ElicitResult {
        action: ElicitAction::Accept,
        content,
    }
}

pub fn elicit_result_from_wire(
    response: &xai_grok_tools::mcp_elicitation::McpElicitExtResponse,
) -> ElicitResult {
    match response {
        xai_grok_tools::mcp_elicitation::McpElicitExtResponse::Accept { content } => ElicitResult {
            action: ElicitAction::Accept,
            content: content.clone(),
        },
        xai_grok_tools::mcp_elicitation::McpElicitExtResponse::Decline => decline_result(),
        xai_grok_tools::mcp_elicitation::McpElicitExtResponse::Cancel => cancel_result(),
    }
}

pub fn wire_mode_and_fields(_params: &ElicitRequestParams) -> Option<WireElicitFields> {
    None
}
