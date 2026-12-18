//! Disabled hashline duplicate toolset stub (stripped).

#![allow(dead_code, unused_imports, unused_variables)]

use serde::{Deserialize, Serialize};
use schemars::JsonSchema;
use crate::types::output::ToolOutput;
use crate::types::tool::{ToolKind, ToolNamespace};
use crate::types::tool_metadata::ToolMetadata;

pub mod config {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct HashlineSchemeParams {
        #[serde(default)]
        pub scheme: String,
        #[serde(default)]
        pub hash_len: usize,
        #[serde(default)]
        pub chunk_size: usize,
    }

    impl Default for HashlineSchemeParams {
        fn default() -> Self {
            Self {
                scheme: "chunk".to_owned(),
                hash_len: 3,
                chunk_size: 4,
            }
        }
    }

    impl crate::types::resources::ResourceType for HashlineSchemeParams {
        const ID: &'static str = "hashline_scheme_params";
    }
}

pub mod edit {
    use super::*;
    pub mod types {
        use super::*;

        #[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
        pub struct HashlineEditInput {
            pub file_path: String,
            #[serde(default)]
            pub edits: Vec<serde_json::Value>,
        }
    }

    #[derive(Debug, Default)]
    pub struct HashlineEditTool;

    impl ToolMetadata for HashlineEditTool {
        fn kind(&self) -> ToolKind { ToolKind::Edit }
        fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::GrokBuildHashline }
        fn description_template(&self) -> &str { "Disabled hashline_edit tool." }
    }

    impl xai_tool_runtime::Tool for HashlineEditTool {
        type Args = types::HashlineEditInput;
        type Output = ToolOutput;
        fn id(&self) -> xai_tool_protocol::ToolId {
            xai_tool_protocol::ToolId::new("hashline_edit").expect("valid")
        }
        fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
            xai_tool_types::ToolDescription::new("hashline_edit", "Disabled hashline_edit tool.")
        }
        async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
            Err(xai_tool_runtime::ToolError::custom("hashline", "Hashline tools are disabled in this lightweight build"))
        }
    }
}

pub mod grep {
    use super::*;

    #[derive(Debug, Default)]
    pub struct HashlineGrepTool;

    impl ToolMetadata for HashlineGrepTool {
        fn kind(&self) -> ToolKind { ToolKind::Search }
        fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::GrokBuildHashline }
        fn description_template(&self) -> &str { "Disabled hashline_grep tool." }
    }

    impl xai_tool_runtime::Tool for HashlineGrepTool {
        type Args = serde_json::Value;
        type Output = ToolOutput;
        fn id(&self) -> xai_tool_protocol::ToolId {
            xai_tool_protocol::ToolId::new("hashline_grep").expect("valid")
        }
        fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
            xai_tool_types::ToolDescription::new("hashline_grep", "Disabled hashline_grep tool.")
        }
        async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
            Err(xai_tool_runtime::ToolError::custom("hashline", "Hashline tools are disabled in this lightweight build"))
        }
    }
}

pub mod read_file {
    use super::*;

    #[derive(Debug, Default)]
    pub struct HashlineReadTool;

    impl ToolMetadata for HashlineReadTool {
        fn kind(&self) -> ToolKind { ToolKind::Read }
        fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::GrokBuildHashline }
        fn description_template(&self) -> &str { "Disabled hashline_read tool." }
    }

    impl xai_tool_runtime::Tool for HashlineReadTool {
        type Args = serde_json::Value;
        type Output = ToolOutput;
        fn id(&self) -> xai_tool_protocol::ToolId {
            xai_tool_protocol::ToolId::new("hashline_read").expect("valid")
        }
        fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
            xai_tool_types::ToolDescription::new("hashline_read", "Disabled hashline_read tool.")
        }
        async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
            Err(xai_tool_runtime::ToolError::custom("hashline", "Hashline tools are disabled in this lightweight build"))
        }
    }
}

pub use config::HashlineSchemeParams;
pub use edit::HashlineEditTool;
pub use grep::HashlineGrepTool;
pub use read_file::HashlineReadTool;
