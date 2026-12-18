//! Disabled MCP transport liveness stub.

use std::time::Duration;
use crate::servers::McpServerName;

pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Debug)]
pub struct TransportLivenessHandle {
    pub server_name: McpServerName,
}

impl TransportLivenessHandle {
    pub fn server_name(&self) -> &str {
        &self.server_name
    }
}
