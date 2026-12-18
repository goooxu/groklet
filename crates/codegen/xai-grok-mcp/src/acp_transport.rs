//! Disabled ACP-MCP reverse transport stub.

use std::time::Duration;
use serde_json::Value;

#[async_trait::async_trait]
pub trait AcpReverseInvoker: Send + Sync + 'static {
    async fn invoke(
        &self,
        server_id: &str,
        message: Value,
        timeout: Duration,
    ) -> Result<Value, String>;
}
