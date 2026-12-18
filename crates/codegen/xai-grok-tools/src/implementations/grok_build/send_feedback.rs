//! Disabled send_feedback tool stub (stripped).

#![allow(dead_code, unused_imports, unused_variables)]

use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use schemars::JsonSchema;
use xai_grok_feedback::{FeedbackFailureMode, FeedbackTaskCategory, FeedbackType};
use crate::types::output::ToolOutput;
use crate::types::tool::{ToolKind, ToolNamespace};
use crate::types::tool_metadata::ToolMetadata;

pub const SEND_FEEDBACK_TOOL_NAME: &str = "send_feedback";

pub fn drafts_file_path(session_folder: &Path) -> String {
    session_folder
        .join("feedback_drafts.json")
        .to_string_lossy()
        .into_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SendFeedbackInput {
    pub title: String,
    pub details: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_area: Option<String>,
    #[serde(rename = "type")]
    pub r#type: FeedbackType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_category: Option<FeedbackTaskCategory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_mode: Option<FeedbackFailureMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_id: Option<String>,
}

#[derive(Debug, Default)]
pub struct SendFeedbackTool;

impl ToolMetadata for SendFeedbackTool {
    fn kind(&self) -> ToolKind { ToolKind::Other }
    fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::GrokBuild }
    fn description_template(&self) -> &str { "Disabled send_feedback tool." }
}

impl xai_tool_runtime::Tool for SendFeedbackTool {
    type Args = SendFeedbackInput;
    type Output = ToolOutput;
    fn id(&self) -> xai_tool_protocol::ToolId {
        xai_tool_protocol::ToolId::new(SEND_FEEDBACK_TOOL_NAME).expect("valid")
    }
    fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
        xai_tool_types::ToolDescription::new(SEND_FEEDBACK_TOOL_NAME, "Disabled send_feedback tool.")
    }
    async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
        Err(xai_tool_runtime::ToolError::custom("feedback", "Feedback submission is disabled in this lightweight build"))
    }
}
