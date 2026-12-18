//! Minimal zero-dependency serde model & service stubs replacing `rmcp`.

use std::collections::HashMap;
use std::sync::Arc;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio_util::sync::CancellationToken;

pub mod service {
    use super::model::*;
    use std::fmt;
    use tokio_util::sync::CancellationToken;

    #[derive(Debug, thiserror::Error)]
    pub enum ServiceError {
        #[error("MCP is disabled in this lightweight build")]
        TransportClosed,
        #[error("MCP service error: {0}")]
        Other(String),
    }

    #[derive(Debug, Default)]
    pub struct RunningService {
        cancel: CancellationToken,
    }

    impl RunningService {
        pub fn is_closed(&self) -> bool {
            true
        }

        pub fn peer_info(&self) -> Option<&InitializeResult> {
            None
        }

        pub fn cancellation_token(&self) -> CancellationToken {
            self.cancel.clone()
        }

        pub async fn list_tools(
            &self,
            _params: Option<PaginatedRequestParams>,
        ) -> Result<ListToolsResult, ServiceError> {
            Err(ServiceError::TransportClosed)
        }

        pub async fn list_all_tools(&self) -> Result<Vec<Tool>, ServiceError> {
            Err(ServiceError::TransportClosed)
        }

        pub async fn call_tool(
            &self,
            _params: CallToolRequestParams,
        ) -> Result<CallToolResult, ServiceError> {
            Err(ServiceError::TransportClosed)
        }

        pub async fn list_resources(
            &self,
            _params: Option<PaginatedRequestParams>,
        ) -> Result<ListResourcesResult, ServiceError> {
            Err(ServiceError::TransportClosed)
        }

        pub async fn list_all_resources(&self) -> Result<Vec<Resource>, ServiceError> {
            Err(ServiceError::TransportClosed)
        }

        pub async fn list_resource_templates(
            &self,
            _params: Option<PaginatedRequestParams>,
        ) -> Result<ListResourceTemplatesResult, ServiceError> {
            Err(ServiceError::TransportClosed)
        }

        pub async fn read_resource(
            &self,
            _params: ReadResourceRequestParams,
        ) -> Result<ReadResourceResult, ServiceError> {
            Err(ServiceError::TransportClosed)
        }

        pub async fn list_prompts(
            &self,
            _params: Option<PaginatedRequestParams>,
        ) -> Result<ListPromptsResult, ServiceError> {
            Err(ServiceError::TransportClosed)
        }

        pub async fn get_prompt(
            &self,
            _params: GetPromptRequestParams,
        ) -> Result<GetPromptResult, ServiceError> {
            Err(ServiceError::TransportClosed)
        }
    }
}

pub mod model {
    use serde::{Deserialize, Serialize};
    use serde_json::{Map, Value};
    use std::borrow::Cow;
    use std::sync::Arc;

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct MetaObject(pub Map<String, Value>);

    impl MetaObject {
        pub fn new() -> Self {
            Self(Map::new())
        }
    }

    impl std::ops::Deref for MetaObject {
        type Target = Map<String, Value>;
        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }

    impl std::ops::DerefMut for MetaObject {
        fn deref_mut(&mut self) -> &mut Self::Target {
            &mut self.0
        }
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct PaginatedRequestParams {
        pub cursor: Option<String>,
        pub meta: Option<MetaObject>,
    }

    impl PaginatedRequestParams {
        pub fn with_cursor(mut self, cursor: Option<String>) -> Self {
            self.cursor = cursor;
            self
        }
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct CallToolRequestParams {
        pub name: Cow<'static, str>,
        pub arguments: Option<Map<String, Value>>,
        pub meta: Option<MetaObject>,
    }

    impl CallToolRequestParams {
        pub fn new(name: impl Into<Cow<'static, str>>) -> Self {
            Self {
                name: name.into(),
                arguments: None,
                meta: None,
            }
        }

        pub fn with_arguments(mut self, args: Map<String, Value>) -> Self {
            self.arguments = Some(args);
            self
        }
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct Implementation {
        pub name: String,
        pub version: String,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct InitializeResult {
        pub server_info: Option<Implementation>,
        pub capabilities: Value,
        pub protocol_version: String,
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[non_exhaustive]
    pub enum CallToolResponse {
        Complete(CallToolResult),
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct TextContent {
        pub text: String,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct ImageContent {
        pub data: String,
        pub mime_type: String,
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[non_exhaustive]
    pub enum ResourceContents {
        TextResourceContents {
            uri: String,
            mime_type: Option<String>,
            text: String,
            meta: Option<MetaObject>,
        },
        BlobResourceContents {
            uri: String,
            mime_type: Option<String>,
            blob: String,
            meta: Option<MetaObject>,
        },
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct EmbeddedResource {
        pub resource: ResourceContents,
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub enum ContentBlock {
        Text(TextContent),
        Image(ImageContent),
        Resource(EmbeddedResource),
    }

    impl ContentBlock {
        pub fn text(text: impl Into<String>) -> Self {
            Self::Text(TextContent { text: text.into() })
        }
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct CallToolResult {
        pub content: Vec<ContentBlock>,
        pub structured_content: Option<Value>,
        pub is_error: Option<bool>,
        pub meta: Option<MetaObject>,
    }

    impl CallToolResult {
        pub fn success(content: Vec<ContentBlock>) -> Self {
            Self {
                content,
                structured_content: None,
                is_error: Some(false),
                meta: None,
            }
        }

        pub fn error(content: Vec<ContentBlock>) -> Self {
            Self {
                content,
                structured_content: None,
                is_error: Some(true),
                meta: None,
            }
        }
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct Icon {
        pub src: String,
        pub mime_type: Option<String>,
        pub sizes: Option<Vec<String>>,
        pub theme: Option<IconTheme>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub enum IconTheme {
        Light,
        Dark,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct Tool {
        pub name: Cow<'static, str>,
        pub title: Option<String>,
        pub description: Option<Cow<'static, str>>,
        pub input_schema: Arc<Map<String, Value>>,
        pub icons: Option<Vec<Icon>>,
        pub meta: Option<MetaObject>,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct ListToolsResult {
        pub tools: Vec<Tool>,
        pub next_cursor: Option<String>,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct Resource {
        pub uri: String,
        pub name: String,
        pub title: Option<String>,
        pub description: Option<String>,
        pub mime_type: Option<String>,
        pub size: Option<u32>,
        pub icons: Option<Vec<Icon>>,
        pub meta: Option<MetaObject>,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct ResourceTemplate {
        pub uri_template: String,
        pub name: String,
        pub title: Option<String>,
        pub description: Option<String>,
        pub mime_type: Option<String>,
        pub icons: Option<Vec<Icon>>,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct ListResourcesResult {
        pub resources: Vec<Resource>,
        pub next_cursor: Option<String>,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct ListResourceTemplatesResult {
        pub resource_templates: Vec<ResourceTemplate>,
        pub next_cursor: Option<String>,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct ReadResourceRequestParams {
        pub uri: String,
        pub meta: Option<MetaObject>,
    }

    impl ReadResourceRequestParams {
        pub fn new(uri: impl Into<String>) -> Self {
            Self {
                uri: uri.into(),
                meta: None,
            }
        }
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct ReadResourceResult {
        pub contents: Vec<ResourceContents>,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct PromptArgument {
        pub name: String,
        pub title: Option<String>,
        pub description: Option<String>,
        pub required: Option<bool>,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct Prompt {
        pub name: String,
        pub title: Option<String>,
        pub description: Option<String>,
        pub arguments: Option<Vec<PromptArgument>>,
        pub icons: Option<Vec<Icon>>,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct ListPromptsResult {
        pub prompts: Vec<Prompt>,
        pub next_cursor: Option<String>,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct GetPromptRequestParams {
        pub name: String,
        pub arguments: Option<Map<String, Value>>,
        pub meta: Option<MetaObject>,
    }

    impl GetPromptRequestParams {
        pub fn new(name: impl Into<String>) -> Self {
            Self {
                name: name.into(),
                arguments: None,
                meta: None,
            }
        }

        pub fn with_arguments(mut self, args: Map<String, Value>) -> Self {
            self.arguments = Some(args);
            self
        }
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct PromptMessage {
        pub role: PromptMessageRole,
        pub content: PromptMessageContent,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub enum PromptMessageRole {
        User,
        Assistant,
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub enum PromptMessageContent {
        Text { text: String },
        Image { image: ImageContent },
        Resource { resource: EmbeddedResource },
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct GetPromptResult {
        pub description: Option<String>,
        pub messages: Vec<PromptMessage>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub enum ElicitAction {
        Accept,
        Decline,
        Cancel,
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct ElicitResult {
        pub action: ElicitAction,
        pub content: Option<Value>,
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub enum ElicitRequestParams {
        Form(FormElicitParams),
        Url(UrlElicitParams),
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct FormElicitParams {
        pub message: String,
        pub requested_schema: Value,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct UrlElicitParams {
        pub message: String,
        pub url: String,
        pub elicitation_id: String,
    }

    pub type CreateElicitationRequestParams = ElicitRequestParams;
    pub type CreateElicitationResult = ElicitResult;
}
