//! Disabled Codex duplicate toolset stub (stripped).

#![allow(dead_code, unused_imports, unused_variables)]

use std::path::PathBuf;
use serde::{Deserialize, Serialize};
use schemars::JsonSchema;
use crate::types::output::ToolOutput;
use crate::types::tool::{ToolKind, ToolNamespace};
use crate::types::tool_metadata::ToolMetadata;

pub mod apply_patch {
    use super::*;

    #[derive(Debug, Clone)]
    pub enum Hunk {
        AddFile { path: PathBuf, contents: String },
        DeleteFile { path: PathBuf },
        UpdateFile { path: PathBuf, move_path: Option<PathBuf> },
    }

    #[derive(Debug, Clone, Default)]
    pub struct ParsePatchResult {
        pub hunks: Vec<Hunk>,
    }

    pub fn parse_patch(_patch: &str) -> Result<ParsePatchResult, String> {
        Err("codex apply_patch is disabled in this lightweight build".to_string())
    }

    pub mod tool {
        use super::*;

        #[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
        pub struct ApplyPatchInput {
            pub patch: String,
        }

        #[derive(Debug, Default)]
        pub struct ApplyPatchTool;

        impl ToolMetadata for ApplyPatchTool {
            fn kind(&self) -> ToolKind { ToolKind::Edit }
            fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::Codex }
            fn description_template(&self) -> &str { "Disabled codex apply_patch tool." }
        }

        impl xai_tool_runtime::Tool for ApplyPatchTool {
            type Args = ApplyPatchInput;
            type Output = ToolOutput;
            fn id(&self) -> xai_tool_protocol::ToolId {
                xai_tool_protocol::ToolId::new("apply_patch").expect("valid")
            }
            fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
                xai_tool_types::ToolDescription::new("apply_patch", "Disabled codex apply_patch tool.")
            }
            async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
                Err(xai_tool_runtime::ToolError::custom("codex", "Codex tools are disabled in this lightweight build"))
            }
        }
    }

    pub use tool::{ApplyPatchInput, ApplyPatchTool};
}

pub mod read_file {
    use super::*;
    pub mod tool {
        use super::*;

        #[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
        pub struct CodexReadFileInput {
            pub file_path: String,
            #[serde(default)]
            pub offset: usize,
            #[serde(default)]
            pub limit: usize,
        }

        #[derive(Debug, Default)]
        pub struct CodexReadFileTool;

        impl ToolMetadata for CodexReadFileTool {
            fn kind(&self) -> ToolKind { ToolKind::Read }
            fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::Codex }
            fn description_template(&self) -> &str { "Disabled codex read_file tool." }
        }

        impl xai_tool_runtime::Tool for CodexReadFileTool {
            type Args = CodexReadFileInput;
            type Output = ToolOutput;
            fn id(&self) -> xai_tool_protocol::ToolId {
                xai_tool_protocol::ToolId::new("read_file").expect("valid")
            }
            fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
                xai_tool_types::ToolDescription::new("read_file", "Disabled codex read_file tool.")
            }
            async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
                Err(xai_tool_runtime::ToolError::custom("codex", "Codex tools are disabled in this lightweight build"))
            }
        }
    }
    pub use tool::{CodexReadFileInput, CodexReadFileTool};
}

pub mod list_dir {
    use super::*;
    pub mod tool {
        use super::*;

        #[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
        pub struct CodexListDirInput {
            pub dir_path: String,
            #[serde(default)]
            pub offset: usize,
            #[serde(default)]
            pub limit: usize,
            #[serde(default)]
            pub depth: usize,
        }

        #[derive(Debug, Default)]
        pub struct CodexListDirTool;

        impl ToolMetadata for CodexListDirTool {
            fn kind(&self) -> ToolKind { ToolKind::Search }
            fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::Codex }
            fn description_template(&self) -> &str { "Disabled codex list_dir tool." }
        }

        impl xai_tool_runtime::Tool for CodexListDirTool {
            type Args = CodexListDirInput;
            type Output = ToolOutput;
            fn id(&self) -> xai_tool_protocol::ToolId {
                xai_tool_protocol::ToolId::new("list_dir").expect("valid")
            }
            fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
                xai_tool_types::ToolDescription::new("list_dir", "Disabled codex list_dir tool.")
            }
            async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
                Err(xai_tool_runtime::ToolError::custom("codex", "Codex tools are disabled in this lightweight build"))
            }
        }
    }
    pub use tool::{CodexListDirInput, CodexListDirTool};
}

pub mod grep_files {
    use super::*;
    pub mod tool {
        use super::*;

        #[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
        pub struct CodexGrepFilesInput {
            pub pattern: String,
            #[serde(default)]
            pub include: Option<String>,
            #[serde(default)]
            pub path: Option<String>,
            #[serde(default)]
            pub limit: usize,
        }

        #[derive(Debug, Default)]
        pub struct CodexGrepFilesTool;

        impl ToolMetadata for CodexGrepFilesTool {
            fn kind(&self) -> ToolKind { ToolKind::Search }
            fn tool_namespace(&self) -> ToolNamespace { ToolNamespace::Codex }
            fn description_template(&self) -> &str { "Disabled codex grep_files tool." }
        }

        impl xai_tool_runtime::Tool for CodexGrepFilesTool {
            type Args = CodexGrepFilesInput;
            type Output = ToolOutput;
            fn id(&self) -> xai_tool_protocol::ToolId {
                xai_tool_protocol::ToolId::new("grep_files").expect("valid")
            }
            fn description(&self, _ctx: &xai_tool_runtime::ListToolsContext) -> xai_tool_types::ToolDescription {
                xai_tool_types::ToolDescription::new("grep_files", "Disabled codex grep_files tool.")
            }
            async fn run(&self, _ctx: xai_tool_runtime::ToolCallContext, _input: Self::Args) -> Result<Self::Output, xai_tool_runtime::ToolError> {
                Err(xai_tool_runtime::ToolError::custom("codex", "Codex tools are disabled in this lightweight build"))
            }
        }
    }
    pub use tool::{CodexGrepFilesInput, CodexGrepFilesTool};
}

pub use apply_patch::ApplyPatchTool;
pub use grep_files::CodexGrepFilesTool;
pub use list_dir::CodexListDirTool;
pub use read_file::CodexReadFileTool;
