//! Disabled concise duplicate toolset stub (stripped).

#![allow(dead_code, unused_imports, unused_variables)]

use crate::types::output::ToolOutput;
use crate::types::tool::{ToolKind, ToolNamespace};
use crate::types::tool_metadata::ToolMetadata;

macro_rules! disabled_concise_tool {
    ($mod_name:ident, $struct_name:ident, $id:literal, $kind:expr) => {
        pub mod $mod_name {
            use super::*;

            #[derive(Debug, Default)]
            pub struct $struct_name;

            impl ToolMetadata for $struct_name {
                fn kind(&self) -> ToolKind { $kind }
                fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::GrokBuildConcise }
                fn description_template(&self) -> &str { concat!("Disabled ", $id, " tool.") }
            }

            impl xai_tool_runtime::Tool for $struct_name {
                type Args = serde_json::Value;
                type Output = ToolOutput;
                fn id(&self) -> xai_tool_protocol::ToolId {
                    xai_tool_protocol::ToolId::new($id).expect("valid")
                }
                fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
                    xai_tool_types::ToolDescription::new($id, concat!("Disabled ", $id, " tool."))
                }
                async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
                    Err(xai_tool_runtime::ToolError::custom("concise", "Concise tools are disabled in this lightweight build"))
                }
            }
        }
    };
}

disabled_concise_tool!(bash, BashConciseTool, "bash", ToolKind::Execute);
disabled_concise_tool!(read_file, ReadFileConciseTool, "read_file", ToolKind::Read);
disabled_concise_tool!(search_replace, SearchReplaceConciseTool, "search_replace", ToolKind::Edit);

pub use bash::BashConciseTool;
pub use read_file::ReadFileConciseTool;
pub use search_replace::SearchReplaceConciseTool;
