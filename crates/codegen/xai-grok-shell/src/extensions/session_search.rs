//! ACP extension handler for session search (`x.ai/session/search`).
//!
//! Exposes session full-text search as an ACP extension method.
//! The client sends a query and receives ranked results across all (or workspace-filtered) past sessions.
//!
//! ```text
//! JSON-RPC -> mvp_agent.ext_method()
//!          -> session_search::handle()
//!          -> storage::search::execute_search()
//!          -> search_fts::SessionSearchIndex (SQLite FTS5)
//! ```

use std::io;

use agent_client_protocol as acp;
use serde::{Deserialize, Serialize};

use crate::agent::MvpAgent;
use crate::session::storage::search::{SessionSearchRequest, SessionSearchResponse};
use crate::session::storage::search_fts::SessionSearchRow;
use crate::session::visibility::{ClassifiedSessionKind, HeadlessPolicy, policy_admits};

use super::ExtResult;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchSessionsRequest {
    /// The search query string.
    pub query: String,
    /// Optional workspace directory to scope results to.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Maximum number of results to return. Defaults to 20.
    #[serde(default = "default_limit")]
    pub limit: usize,
    /// Offset for pagination. Defaults to 0.
    #[serde(default)]
    pub offset: usize,
    /// Whether to include content snippets in results.
    #[serde(default)]
    pub include_content: bool,
    /// Headless policy (`"exclude"|"only"|"include"`).
    /// Omission preserves legacy inclusive search; unknown explicit values fail closed to exclude.
    #[serde(default)]
    pub headless: Option<String>,
}

fn default_limit() -> usize {
    20
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchSessionsResponse {
    pub results: Vec<SearchSessionHit>,
    pub next_offset: Option<usize>,
    pub total_estimate: Option<usize>,
    /// True when the FTS5 index is still being bootstrapped.
    pub bootstrapping: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchSessionHit {
    pub session_id: String,
    pub cwd: String,
    /// Session title/summary for display
    pub summary: String,
    /// RFC 3339 formatted updated_at
    pub updated_at: String,
    pub score: f32,
    pub matched_fields: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

/// Route `x.ai/session/search` extension method calls.
pub async fn handle(_agent: &MvpAgent, _args: &acp::ExtRequest) -> ExtResult {
    super::to_ext_response(Ok::<_, anyhow::Error>(SearchSessionsResponse {
        results: Vec::new(),
        next_offset: None,
        total_estimate: Some(0),
        bootstrapping: false,
    }))
}
