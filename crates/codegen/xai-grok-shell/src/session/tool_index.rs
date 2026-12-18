//! Disabled BM25 tool search index stub (`SearchTool` & `bm25` removed).

#![allow(dead_code, unused_variables)]

use std::sync::{Arc, Mutex};

use xai_grok_tools::types::tool_index::{SearchSnapshot, ServerSummary, ToolSearchIndex};

#[derive(Debug, Clone)]
pub(crate) struct ToolMetadata {
    pub qualified_name: String,
    pub server_name: String,
    pub tool_name: String,
    pub description: String,
    pub parameters: Vec<String>,
    pub input_schema: serde_json::Value,
}

#[derive(Debug, Clone)]
pub(crate) struct ServerMetadata {
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ToolMetadataSnapshot {
    pub tools: Vec<ToolMetadata>,
    pub servers: Vec<ServerMetadata>,
    pub mcp_initialized: bool,
}

pub(crate) fn extract_parameter_names(_schema: &serde_json::Value) -> Vec<String> {
    Vec::new()
}

pub(crate) fn split_qualified_name(name: &str) -> (&str, &str) {
    name.split_once("__").unwrap_or(("", name))
}

pub(crate) struct Bm25ToolSearchIndex {
    snapshot: Arc<Mutex<ToolMetadataSnapshot>>,
}

impl Bm25ToolSearchIndex {
    pub(crate) fn new(snapshot: Arc<Mutex<ToolMetadataSnapshot>>) -> Self {
        Self { snapshot }
    }
}

impl ToolSearchIndex for Bm25ToolSearchIndex {
    fn search_snapshot(&self, _query: &str, _limit: usize) -> SearchSnapshot {
        let _ = &self.snapshot;
        SearchSnapshot {
            results: Vec::new(),
            total_hidden_tools: 0,
            is_ready: true,
        }
    }

    fn list_server_summaries(&self) -> Vec<ServerSummary> {
        Vec::new()
    }
}
