//! OpenCode toolset: keeps `write` (`OpenCodeWriteTool`, used by `grok_build`), stubs duplicate tools.

#![allow(dead_code, unused_imports, unused_variables)]

pub mod write;

use serde::{Deserialize, Serialize};
use schemars::JsonSchema;
use crate::types::output::ToolOutput;
use crate::types::tool::{ToolKind, ToolNamespace};
use crate::types::tool_metadata::ToolMetadata;

macro_rules! disabled_opencode_tool {
    ($mod_name:ident, $struct_name:ident, $id:literal, $kind:expr) => {
        pub mod $mod_name {
            use super::*;

            #[derive(Debug, Default)]
            pub struct $struct_name;

            impl ToolMetadata for $struct_name {
                fn kind(&self) -> ToolKind { $kind }
                fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::OpenCode }
                fn description_template(&self) -> &str { concat!("Disabled opencode ", $id, " tool.") }
            }

            impl xai_tool_runtime::Tool for $struct_name {
                type Args = serde_json::Value;
                type Output = ToolOutput;
                fn id(&self) -> xai_tool_protocol::ToolId {
                    xai_tool_protocol::ToolId::new($id).expect("valid")
                }
                fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
                    xai_tool_types::ToolDescription::new($id, concat!("Disabled opencode ", $id, " tool."))
                }
                async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
                    Err(xai_tool_runtime::ToolError::custom("opencode", "OpenCode duplicate tools are disabled in this lightweight build"))
                }
            }
        }
    };
}

disabled_opencode_tool!(bash, BashTool, "bash", ToolKind::Execute);
disabled_opencode_tool!(glob, GlobTool, "glob", ToolKind::Search);
disabled_opencode_tool!(grep, GrepTool, "grep", ToolKind::Search);
disabled_opencode_tool!(read, ReadTool, "read", ToolKind::Read);
disabled_opencode_tool!(skill, SkillTool, "skill", ToolKind::Other);
disabled_opencode_tool!(todowrite, TodoWriteTool, "todowrite", ToolKind::Other);

pub mod edit {
    use super::*;

    #[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "camelCase")]
    pub struct EditInput {
        #[serde(alias = "file_path")]
        pub file_path: String,
        #[serde(alias = "old_string")]
        pub old_string: String,
        #[serde(alias = "new_string")]
        pub new_string: String,
        #[serde(default, alias = "replace_all")]
        pub replace_all: bool,
    }

    #[derive(Debug, Default)]
    pub struct EditTool;

    impl ToolMetadata for EditTool {
        fn kind(&self) -> ToolKind { ToolKind::Edit }
        fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::OpenCode }
        fn description_template(&self) -> &str { "Disabled opencode edit tool." }
    }

    impl xai_tool_runtime::Tool for EditTool {
        type Args = serde_json::Value;
        type Output = ToolOutput;
        fn id(&self) -> xai_tool_protocol::ToolId {
            xai_tool_protocol::ToolId::new("edit").expect("valid")
        }
        fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
            xai_tool_types::ToolDescription::new("edit", "Disabled opencode edit tool.")
        }
        async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
            Err(xai_tool_runtime::ToolError::custom("opencode", "OpenCode duplicate tools are disabled in this lightweight build"))
        }
    }
}

pub use bash::BashTool as OpenCodeBashTool;
pub use edit::EditTool as OpenCodeEditTool;
pub use glob::GlobTool as OpenCodeGlobTool;
pub use grep::GrepTool as OpenCodeGrepTool;
pub use read::ReadTool as OpenCodeReadTool;
pub use skill::SkillTool as OpenCodeSkillTool;
pub use todowrite::TodoWriteTool as OpenCodeTodoWriteTool;
pub use write::WriteTool as OpenCodeWriteTool;
