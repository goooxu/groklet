//! Disabled video generation tool stub (stripped).

#![allow(dead_code, unused_imports, unused_variables)]

use serde::{Deserialize, Serialize};
use schemars::JsonSchema;
use crate::types::output::ToolOutput;
use crate::types::tool::{ToolKind, ToolNamespace};
use crate::types::tool_metadata::ToolMetadata;

pub const IMAGE_TO_VIDEO_TOOL_NAME: &str = "image_to_video";
pub const REFERENCE_TO_VIDEO_TOOL_NAME: &str = "reference_to_video";
pub const IMAGINE_VIDEO_COMMAND_NAME: &str = "imagine-video";

pub fn imagine_video_instruction(_prompt: &str) -> String {
    "Video generation is disabled in this lightweight build.".to_string()
}

pub fn imagine_video_usage_message() -> &'static str {
    "Video generation is disabled in this lightweight build."
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct S3AccessCredentials {
    pub access_key_id: String,
    pub secret_access_key: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZdrVideoOutputS3Config {
    pub bucket: String,
    pub endpoint: String,
    pub region: String,
    #[serde(default)]
    pub key_prefix: String,
    #[serde(default)]
    pub expires_secs: u64,
    pub read_write: S3AccessCredentials,
    #[serde(default)]
    pub read_only: Option<S3AccessCredentials>,
}

impl ZdrVideoOutputS3Config {
    pub fn is_valid(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, Default)]
pub enum VideoGenConfig {
    #[default]
    Disabled,
    Enabled {
        api_key: Option<String>,
        base_url: String,
        extra_headers: indexmap::IndexMap<String, String>,
        zdr_video_output_s3: Option<Box<ZdrVideoOutputS3Config>>,
        tier_restricted: bool,
        zdr_restricted: bool,
    },
}

impl VideoGenConfig {
    pub fn is_enabled(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, Default)]
pub struct VideoGenClient;

impl VideoGenClient {
    pub fn new(
        _config: &VideoGenConfig,
        _api_key_provider: Option<crate::types::SharedApiKeyProvider>,
    ) -> Result<Self, String> {
        Ok(Self)
    }

    pub fn with_attribution_callback(
        self,
        _cb: Option<std::sync::Arc<dyn crate::Auth401AttributionCallback>>,
    ) -> Self {
        self
    }

    pub fn with_session_id(self, _session_id: impl AsRef<str>) -> Self {
        self
    }
}

impl crate::types::resources::ResourceType for VideoGenClient {
    const ID: &'static str = "video_gen_client";
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ImageToVideoInput {
    #[serde(default)]
    pub prompt: Option<String>,
    pub image: String,
    #[serde(default)]
    pub duration: Option<u32>,
    #[serde(default)]
    pub aspect_ratio: Option<String>,
    #[serde(default)]
    pub resolution: Option<String>,
    #[serde(default)]
    pub output_path: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ReferenceToVideoInput {
    pub prompt: String,
    #[serde(default)]
    pub reference_images: Vec<String>,
    #[serde(default)]
    pub duration: Option<u32>,
    #[serde(default)]
    pub aspect_ratio: Option<String>,
    #[serde(default)]
    pub resolution: Option<String>,
    #[serde(default)]
    pub output_path: Option<String>,
}

#[derive(Debug, Default)]
pub struct ImageToVideoTool;

impl ToolMetadata for ImageToVideoTool {
    fn kind(&self) -> ToolKind { ToolKind::Other }
    fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::GrokBuild }
    fn description_template(&self) -> &str { "Disabled image_to_video tool." }
}

impl xai_tool_runtime::Tool for ImageToVideoTool {
    type Args = ImageToVideoInput;
    type Output = ToolOutput;
    fn id(&self) -> xai_tool_protocol::ToolId {
        xai_tool_protocol::ToolId::new(IMAGE_TO_VIDEO_TOOL_NAME).expect("valid")
    }
    fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
        xai_tool_types::ToolDescription::new(IMAGE_TO_VIDEO_TOOL_NAME, "Disabled image_to_video tool.")
    }
    async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
        Err(xai_tool_runtime::ToolError::custom("video_gen", "Video generation is disabled in this lightweight build"))
    }
}

#[derive(Debug, Default)]
pub struct ReferenceToVideoTool;

impl ToolMetadata for ReferenceToVideoTool {
    fn kind(&self) -> ToolKind { ToolKind::Other }
    fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::GrokBuild }
    fn description_template(&self) -> &str { "Disabled reference_to_video tool." }
}

impl xai_tool_runtime::Tool for ReferenceToVideoTool {
    type Args = ReferenceToVideoInput;
    type Output = ToolOutput;
    fn id(&self) -> xai_tool_protocol::ToolId {
        xai_tool_protocol::ToolId::new(REFERENCE_TO_VIDEO_TOOL_NAME).expect("valid")
    }
    fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
        xai_tool_types::ToolDescription::new(REFERENCE_TO_VIDEO_TOOL_NAME, "Disabled reference_to_video tool.")
    }
    async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
        Err(xai_tool_runtime::ToolError::custom("video_gen", "Video generation is disabled in this lightweight build"))
    }
}
