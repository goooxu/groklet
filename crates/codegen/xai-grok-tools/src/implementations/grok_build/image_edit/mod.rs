//! Disabled image editing tool stub (stripped).

#![allow(dead_code, unused_imports, unused_variables)]

use serde::{Deserialize, Serialize};
use schemars::JsonSchema;
use crate::types::output::ToolOutput;
use crate::types::tool::{ToolKind, ToolNamespace};
use crate::types::tool_metadata::ToolMetadata;

pub const IMAGE_EDIT_TOOL_NAME: &str = "image_edit";

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ImageEditInput {
    pub prompt: String,
    #[serde(default)]
    pub images: Vec<String>,
    #[serde(default)]
    pub aspect_ratio: Option<String>,
    #[serde(default)]
    pub resolution: Option<String>,
    #[serde(default)]
    pub output_path: Option<String>,
}

#[derive(Debug, Default)]
pub struct ImageEditTool;

impl ToolMetadata for ImageEditTool {
    fn kind(&self) -> ToolKind { ToolKind::Other }
    fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::GrokBuild }
    fn description_template(&self) -> &str { "Disabled image_edit tool." }
}

impl xai_tool_runtime::Tool for ImageEditTool {
    type Args = ImageEditInput;
    type Output = ToolOutput;
    fn id(&self) -> xai_tool_protocol::ToolId {
        xai_tool_protocol::ToolId::new(IMAGE_EDIT_TOOL_NAME).expect("valid")
    }
    fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
        xai_tool_types::ToolDescription::new(IMAGE_EDIT_TOOL_NAME, "Disabled image_edit tool.")
    }
    async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
        Err(xai_tool_runtime::ToolError::custom("image_edit", "Image editing is disabled in this lightweight build"))
    }
}
