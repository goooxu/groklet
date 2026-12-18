//! `search_tool` — discover MCP tools via BM25 keyword search.

pub mod types;

pub use types::SearchToolInput;

use crate::types::output::{SearchToolOutput, ToolOutput};
use crate::types::tool::{ToolKind, ToolNamespace};
use crate::types::tool_index::ToolIndex;

/// Wire name of the MCP discovery tool (see [`USE_TOOL_NAME`]).
///
/// [`USE_TOOL_NAME`]: crate::implementations::use_tool::USE_TOOL_NAME
pub const SEARCH_TOOL_NAME: &str = "search_tool";

/// Maximum length for MCP tool/server descriptions. Matches the common
/// `MAX_MCP_DESCRIPTION_LENGTH` constant. Descriptions exceeding this are truncated.
pub const MAX_MCP_DESCRIPTION_LENGTH: usize = 2048;

const TRUNCATION_SUFFIX: &str = "\u{2026} [truncated]";

/// Truncate a string to `MAX_MCP_DESCRIPTION_LENGTH` chars, appending a
/// suffix if truncated. Operates on char boundaries to avoid splitting
/// multi-byte characters.
pub fn truncate_description(s: &str) -> String {
    if s.len() <= MAX_MCP_DESCRIPTION_LENGTH || s.chars().count() <= MAX_MCP_DESCRIPTION_LENGTH {
        return s.to_owned();
    }
    let budget = MAX_MCP_DESCRIPTION_LENGTH - TRUNCATION_SUFFIX.len();
    let truncated: String = s.chars().take(budget).collect();
    format!("{truncated}{TRUNCATION_SUFFIX}")
}

/// Fingerprint for change detection: `(tool_count, description_hash, tool_names_hash)`.
pub type ServerFingerprint = (usize, u64, u64);

/// Deterministic, portable hash for change detection. Uses FNV-1a which is stable across Rust
/// versions, build profiles, and CPU architectures. Safe to persist (used by
/// `announcement_state.json` for MCP server fingerprints).
fn hash_value<H: std::hash::Hash>(val: &H) -> u64 {
    use std::hash::Hasher;

    struct Fnv1aHasher(u64);

    impl Fnv1aHasher {
        const OFFSET_BASIS: u64 = 0xcbf29ce484222325;
        const PRIME: u64 = 0x00000100000001B3;
    }

    impl Hasher for Fnv1aHasher {
        fn finish(&self) -> u64 {
            self.0
        }
        fn write(&mut self, bytes: &[u8]) {
            for &byte in bytes {
                self.0 ^= byte as u64;
                self.0 = self.0.wrapping_mul(Self::PRIME);
            }
        }
    }

    let mut hasher = Fnv1aHasher(Fnv1aHasher::OFFSET_BASIS);
    val.hash(&mut hasher);
    hasher.finish()
}

/// Build fingerprints for a set of server summaries.
pub fn fingerprint_servers(
    servers: &[crate::types::tool_index::ServerSummary],
) -> std::collections::HashMap<String, ServerFingerprint> {
    servers
        .iter()
        .map(|s| {
            (
                s.name.clone(),
                (
                    s.tool_count,
                    hash_value(&s.description),
                    hash_value(&s.tool_names),
                ),
            )
        })
        .collect()
}

/// Build a full system-reminder body listing all connected MCP servers.
///
/// Returns `None` if `servers` is empty.
pub fn build_server_reminder(
    servers: &[crate::types::tool_index::ServerSummary],
) -> Option<String> {
    if servers.is_empty() {
        return None;
    }

    let mut text = format!("Connected MCP servers:\n",);
    for server in servers {
        text.push_str(&format_server_line(server));
    }

    Some(text)
}

/// Build a delta system-reminder noting only what changed. `old` is the previously-announced
/// fingerprint map; `new_summaries` is the current server list. Returns `None` if nothing changed.
pub fn build_delta_reminder(
    old: &std::collections::HashMap<String, ServerFingerprint>,
    new_summaries: &[crate::types::tool_index::ServerSummary],
) -> Option<String> {
    let new_map = fingerprint_servers(new_summaries);

    // New servers (present in new, absent in old).
    let added: Vec<&crate::types::tool_index::ServerSummary> = new_summaries
        .iter()
        .filter(|s| !old.contains_key(&s.name))
        .collect();

    // Updated servers (present in both, different fingerprint).
    let updated: Vec<&crate::types::tool_index::ServerSummary> = new_summaries
        .iter()
        .filter(|s| {
            old.get(&s.name)
                .is_some_and(|old_fp| Some(old_fp) != new_map.get(&s.name))
        })
        .collect();

    // Removed servers (present in old but absent in new).
    let removed: Vec<&String> = old
        .keys()
        .filter(|name| !new_map.contains_key(*name))
        .collect();

    if added.is_empty() && updated.is_empty() && removed.is_empty() {
        return None;
    }

    let mut text = String::new();

    if !added.is_empty() {
        let s = if added.len() == 1 { "" } else { "s" };
        text.push_str(&format!("MCP server{s} connected:\n"));
        for server in &added {
            text.push_str(&format_server_line(server));
        }
    }

    if !updated.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        let s = if updated.len() == 1 { "" } else { "s" };
        text.push_str(&format!("MCP server{s} updated:\n"));
        for server in &updated {
            text.push_str(&format_server_line(server));
        }
    }

    if !removed.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        let mut rnames: Vec<&str> = removed.iter().map(|s| s.as_str()).collect();
        rnames.sort_unstable();
        let s = if removed.len() == 1 { "" } else { "s" };
        text.push_str(&format!(
            "MCP server{s} disconnected: {}",
            rnames.join(", ")
        ));
    }

    Some(text)
}

fn format_server_line(server: &crate::types::tool_index::ServerSummary) -> String {
    let desc = server
        .description
        .as_deref()
        .map(sanitize_description)
        .map(|s| truncate_description(&s));
    format_server_line_inner(&server.name, server.tool_count, &desc)
}

/// Format a server line for the compaction system-reminder. Takes pre-processed fields instead of a `ServerSummary`,
/// since compaction stores data in a different shape (already sanitized/truncated). Tool names are not included
/// (discover via `search_tool`); they remain on `ServerSummary` only for change-detection fingerprints.
pub fn format_compaction_server_line(name: &str, count: usize, desc: &Option<String>) -> String {
    format_server_line_inner(name, count, desc)
}

fn format_server_line_inner(name: &str, count: usize, desc: &Option<String>) -> String {
    let tool_word = if count == 1 { "tool" } else { "tools" };
    match desc.as_deref().filter(|s| !s.is_empty()) {
        Some(d) => format!("- {} ({} {}): {}\n", name, count, tool_word, d),
        None => format!("- {} ({} {})\n", name, count, tool_word),
    }
}

pub fn sanitize_description(s: &str) -> String {
    s.split(['\n', '\r'])
        .flat_map(|line| line.split_whitespace())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Default)]
pub struct SearchTool;

impl crate::types::tool_metadata::ToolMetadata for SearchTool {
    fn kind(&self) -> ToolKind {
        ToolKind::SearchTool
    }

    fn tool_namespace(&self) -> ToolNamespace {
        ToolNamespace::GrokBuild
    }

    fn description_template(&self) -> &str {
        "Search for MCP tools by keyword and retrieve their input schemas.\n\n\
         If status is \"partial\", some servers may still be connecting."
    }
}

impl xai_tool_runtime::Tool for SearchTool {
    type Args = SearchToolInput;
    type Output = ToolOutput;

    fn id(&self) -> xai_tool_protocol::ToolId {
        xai_tool_protocol::ToolId::new(SEARCH_TOOL_NAME).expect("valid tool id")
    }

    fn description(
        &self,
        _ctx: &::xai_tool_runtime::ListToolsContext,
    ) -> xai_tool_types::ToolDescription {
        xai_tool_types::ToolDescription::new(
            SEARCH_TOOL_NAME,
            crate::types::tool_metadata::ToolMetadata::sanitized_description_template(self),
        )
    }

    fn capabilities(&self) -> xai_tool_protocol::ToolCapabilities {
        xai_tool_protocol::ToolCapabilities {
            is_read_only: false,
            tool_scope: Some(xai_tool_protocol::ToolScope::Read),
            ..Default::default()
        }
    }

    async fn run(
        &self,
        ctx: xai_tool_runtime::ToolCallContext,
        input: SearchToolInput,
    ) -> Result<ToolOutput, xai_tool_runtime::ToolError> {
        use crate::types::tool_metadata::shared_resources;
        let resources = shared_resources(&ctx)?;

        let Some(tool_index) = resources.lock().await.get::<ToolIndex>().cloned() else {
            return Ok(ToolOutput::Text(
                serde_json::to_string_pretty(&serde_json::json!({
                    "results": [],
                    "total_hidden_tools": 0,
                    "note": "No integration tools are configured. MCP servers are not connected."
                }))
                .unwrap()
                .into(),
            ));
        };
        let tool_index = tool_index.0.clone();

        let limit = input.limit.unwrap_or(5) as usize;
        let snapshot = tool_index.search_snapshot(&input.query, limit);

        // Event: search_tool.search (telemetry — before grouping)
        let all_results_json: Vec<serde_json::Value> = snapshot
            .results
            .iter()
            .map(|r| serde_json::json!({"tool_name": r.tool_name, "score": r.score}))
            .collect();
        tracing::info!(
            result_count = snapshot.results.len() as u32,
            all_results = %serde_json::to_string(&all_results_json).unwrap_or_default(),
            "search_tool.search"
        );

        // Group results by server, preserving BM25 score order within each group. Groups are sorted by highest score
        // (best-matching server first). snapshot.results is sorted by BM25 score descending, so the first tool per server is
        // the highest-scoring — used as the group score.
        let mut groups: Vec<(String, f32, Vec<serde_json::Value>)> = Vec::new();
        for r in &snapshot.results {
            let tool_json = serde_json::json!({
                "tool_name": r.tool_name,
                "description": truncate_description(&r.description),
                "score": r.score,
                "input_schema": r.input_schema,
            });
            if let Some(group) = groups
                .iter_mut()
                .find(|(name, _, _)| name == &r.server_name)
            {
                group.2.push(tool_json);
            } else {
                groups.push((r.server_name.clone(), r.score, vec![tool_json]));
            }
        }
        groups.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        let result_groups: Vec<serde_json::Value> = groups
            .into_iter()
            .map(|(server, _, tools)| {
                serde_json::json!({
                    "server": server,
                    "tools": tools,
                })
            })
            .collect();

        let status = if snapshot.is_ready {
            "ready"
        } else {
            "partial"
        };
        let note = if !snapshot.is_ready {
            Some("Some MCP servers are still connecting. Results may be incomplete.")
        } else if snapshot.total_hidden_tools == 0 && result_groups.is_empty() {
            // Ready but empty: help distinguish "MCP not set up / inheritance
            // off" from a query that simply matched nothing. Wording is
            // source-agnostic: search_tool runs in parent and subagent sessions.
            Some(
                "No MCP tools are available in this session. Connect MCP servers here, or if this is a subagent, check the agent's mcpInheritance.",
            )
        } else {
            None
        };

        let response = serde_json::json!({
            "results": result_groups,
            "total_hidden_tools": snapshot.total_hidden_tools,
            "status": status,
            "note": note,
        });

        let result_count = snapshot.results.len();
        let content = serde_json::to_string_pretty(&response).unwrap();
        Ok(ToolOutput::SearchTool(SearchToolOutput {
            result_count,
            content,
        }))
    }
}

