//! Disabled image generation tool stub (stripped).

#![allow(dead_code, unused_imports, unused_variables)]

use serde::{Deserialize, Serialize};
use schemars::JsonSchema;
use crate::types::output::ToolOutput;
use crate::types::tool::{ToolKind, ToolNamespace};
use crate::types::tool_metadata::ToolMetadata;

pub const IMAGE_GEN_TOOL_NAME: &str = "image_gen";
pub const IMAGINE_COMMAND_NAME: &str = "imagine";

pub fn imagine_instruction(_prompt: &str) -> String {
    "Image generation is disabled in this lightweight build.".to_string()
}

pub fn imagine_usage_message() -> &'static str {
    "Image generation is disabled in this lightweight build."
}

#[derive(Debug, Clone, Default)]
pub enum ImageGenConfig {
    #[default]
    Disabled,
    Enabled {
        api_key: Option<String>,
        base_url: String,
        extra_headers: indexmap::IndexMap<String, String>,
        image_gen_enabled: bool,
        image_edit_enabled: bool,
        model_override: Option<String>,
        edit_model_override: Option<String>,
        tier_restricted: bool,
    },
}

impl ImageGenConfig {
    pub fn is_enabled(&self) -> bool {
        false
    }
    pub fn has_credentials(&self) -> bool {
        false
    }
    pub fn is_image_gen_enabled(&self) -> bool {
        false
    }
    pub fn image_gen_enabled(&self) -> bool {
        false
    }
    pub fn is_image_edit_enabled(&self) -> bool {
        false
    }
    pub fn image_edit_enabled(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, Default)]
pub struct ImageGenClient;

impl ImageGenClient {
    pub fn new(
        _config: &ImageGenConfig,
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

impl crate::types::resources::ResourceType for ImageGenClient {
    const ID: &'static str = "image_gen_client";
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ImageGenInput {
    pub prompt: String,
    #[serde(default)]
    pub aspect_ratio: Option<String>,
    #[serde(default)]
    pub resolution: Option<String>,
    #[serde(default)]
    pub output_path: Option<String>,
}

#[derive(Debug, Default)]
pub struct ImageGenTool;

impl ToolMetadata for ImageGenTool {
    fn kind(&self) -> ToolKind { ToolKind::Other }
    fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::GrokBuild }
    fn description_template(&self) -> &str { "Disabled image_gen tool." }
}

impl xai_tool_runtime::Tool for ImageGenTool {
    type Args = ImageGenInput;
    type Output = ToolOutput;
    fn id(&self) -> xai_tool_protocol::ToolId {
        xai_tool_protocol::ToolId::new(IMAGE_GEN_TOOL_NAME).expect("valid")
    }
    fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
        xai_tool_types::ToolDescription::new(IMAGE_GEN_TOOL_NAME, "Disabled image_gen tool.")
    }
    async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
        Err(xai_tool_runtime::ToolError::custom("image_gen", "Image generation is disabled in this lightweight build"))
    }
}
