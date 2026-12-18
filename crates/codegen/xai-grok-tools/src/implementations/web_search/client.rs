//! Disabled web_search HTTP client stub (WebSearch removed).

#![allow(dead_code, unused_variables)]

use super::types::WebSearchConfig;
use crate::attribution::SharedAttributionCallback;
use crate::types::SharedApiKeyProvider;

#[derive(Clone)]
pub struct WebSearchClient;

impl WebSearchClient {
    pub fn new(
        _config: &WebSearchConfig,
        _api_key_provider: Option<SharedApiKeyProvider>,
    ) -> Result<Self, xai_tool_runtime::ToolError> {
        Err(xai_tool_runtime::ToolError::execution(
            xai_tool_protocol::ToolId::new("web_search").expect("valid"),
            "WebSearch is disabled in this lightweight local build.".to_string(),
        ))
    }

    pub fn with_attribution_callback(
        self,
        _callback: Option<SharedAttributionCallback>,
    ) -> Self {
        self
    }

    pub async fn search(
        &self,
        _query: &str,
        _allowed_domains: Option<Vec<String>>,
    ) -> Result<(String, Vec<String>), xai_tool_runtime::ToolError> {
        Err(xai_tool_runtime::ToolError::execution(
            xai_tool_protocol::ToolId::new("web_search").expect("valid"),
            "WebSearch is disabled in this lightweight local build.".to_string(),
        ))
    }
}
