//! Opt-in manual `/compact` for FreeHand mode powered by Prong's native
//! `xai-grok-compaction` engine and `xai-token-estimation` (Apache-2.0).
//!
//! Auto-compaction stays OFF in FreeHand mode so the model manages its own
//! `transcript.json`. When a user explicitly invokes `/compact`, this module
//! delegates split-point selection (`select_turns_to_compact`), summarization
//! prompt construction (`build_summary_prompt`), and summary formatting
//! (`format_compact_summary_content`) to `xai-grok-compaction`.

use crate::freehand::store::extract_item_text;
use serde_json::Value;
use xai_grok_compaction::code_compaction::prompt::build_summary_prompt;
use xai_grok_compaction::code_compaction::summary::format_compact_summary_content;
use xai_grok_compaction::item::{CompactionFileRef, CompactionItem, CompactionRole};
use xai_grok_compaction::select::select_turns_to_compact;

pub const DEFAULT_KEEP_RECENT_TOKENS: usize = 20_000;

/// Leading prefix produced by `xai_grok_compaction::code_compaction::summary::format_compact_summary_content`.
pub const SUMMARY_PREFIX: &str =
    "This session is being continued from a previous conversation that ran out of context.";

/// System instruction for manual compaction (reuses Grok's native history-compaction prompt).
pub fn compaction_system_prompt() -> String {
    xai_grok_compaction::history::prompt::format_compaction_developer_prompt()
        .unwrap_or_else(|_| build_summary_prompt(None))
}

#[derive(Debug, Clone)]
pub struct CompactionPlan {
    pub cut: usize,
    pub history_to_summarize: Vec<Value>,
    pub kept_recent: Vec<Value>,
}

/// Thin adapter exposing a FreeHand JSON `transcript.json` item through
/// `xai_grok_compaction::item::CompactionItem`.
struct FreehandCompactionItem<'a>(&'a Value);

impl CompactionItem for FreehandCompactionItem<'_> {
    fn role(&self) -> CompactionRole {
        let kind = self.0.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "function_call_output" {
            return CompactionRole::Tool;
        }
        if matches!(kind, "function_call" | "reasoning") {
            return CompactionRole::Assistant;
        }
        match self.0.get("role").and_then(Value::as_str) {
            Some("system") => CompactionRole::System,
            Some("developer") => CompactionRole::Developer,
            Some("assistant") => CompactionRole::Assistant,
            Some("tool") => CompactionRole::Tool,
            _ => CompactionRole::User,
        }
    }

    fn text(&self) -> Option<String> {
        let t = extract_item_text(self.0);
        if !t.is_empty() {
            return Some(t);
        }
        self.0
            .get("output")
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    fn has_tool_requests(&self) -> bool {
        self.0.get("type").and_then(Value::as_str) == Some("function_call")
    }

    fn is_compaction_summary(&self) -> bool {
        self.role() == CompactionRole::User && extract_item_text(self.0).starts_with(SUMMARY_PREFIX)
    }

    fn attachment_refs(&self) -> Vec<CompactionFileRef> {
        Vec::new()
    }
}

/// Estimate token count for one FreeHand transcript item using `xai-token-estimation`.
pub fn estimate_tokens(value: &Value) -> usize {
    let serialized = serde_json::to_string(value).unwrap_or_default();
    xai_token_estimation::estimate_tokens(&serialized) as usize
}

pub fn estimate_items_tokens(items: &[Value]) -> usize {
    items.iter().map(estimate_tokens).sum()
}

/// Select a tool-pair-safe compaction split via `xai_grok_compaction::select::select_turns_to_compact`.
pub fn prepare_compaction(items: &[Value], keep_recent_tokens: usize) -> Option<CompactionPlan> {
    if items.len() < 2 {
        return None;
    }

    let wrapped: Vec<FreehandCompactionItem<'_>> =
        items.iter().map(FreehandCompactionItem).collect();
    let token_counts: Vec<u32> = items
        .iter()
        .map(|it| estimate_tokens(it).min(u32::MAX as usize) as u32)
        .collect();

    let target = keep_recent_tokens.min(u32::MAX as usize) as u32;
    let plan = select_turns_to_compact(&token_counts, &wrapped, target, 1)?;
    if plan.split_idx == 0 || plan.split_idx >= items.len() {
        return None;
    }

    Some(CompactionPlan {
        cut: plan.split_idx,
        history_to_summarize: items.get(..plan.split_idx).unwrap_or_default().to_vec(),
        kept_recent: items.get(plan.split_idx..).unwrap_or_default().to_vec(),
    })
}

/// Build the user message sent to the summarization call using Grok's native `build_summary_prompt`.
pub fn build_compaction_user_prompt(plan: &CompactionPlan) -> String {
    let mut prompt = String::from("<conversation>\n");
    for item in &plan.history_to_summarize {
        if let Ok(line) = serde_json::to_string(item) {
            prompt.push_str(&line);
            prompt.push('\n');
        }
    }
    prompt.push_str("</conversation>\n\n");
    prompt.push_str(&build_summary_prompt(None));
    prompt
}

/// Clean & wrap the compaction model's output using Grok's native `format_compact_summary_content`
/// and prepend it ahead of the retained recent items.
pub fn assemble_compacted_items(summary: &str, kept_recent: &[Value]) -> Vec<Value> {
    let wrapped_text = format_compact_summary_content(summary.trim());
    let summary_item = serde_json::json!({
        "role": "user",
        "content": [{
            "type": "input_text",
            "text": wrapped_text,
        }]
    });
    let mut out = Vec::with_capacity(1 + kept_recent.len());
    out.push(summary_item);
    out.extend_from_slice(kept_recent);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_compaction_never_splits_tool_call_pair() {
        let items = vec![
            serde_json::json!({"role": "user", "content": [{"type": "input_text", "text": "run ls"}]}),
            serde_json::json!({"type": "function_call", "call_id": "c1", "name": "bash", "arguments": "{\"command\":\"ls\"}"}),
            serde_json::json!({"type": "function_call_output", "call_id": "c1", "output": "a.txt\n"}),
            serde_json::json!({"role": "assistant", "content": "found a.txt"}),
            serde_json::json!({"role": "user", "content": [{"type": "input_text", "text": "next task"}]}),
            serde_json::json!({"role": "assistant", "content": "done"}),
        ];
        let plan = prepare_compaction(&items, 10).expect("plan exists");
        assert!(plan.cut >= 3, "must not split inside function_call/output pair: cut={}", plan.cut);
        assert_eq!(plan.history_to_summarize.len() + plan.kept_recent.len(), items.len());
    }
}
