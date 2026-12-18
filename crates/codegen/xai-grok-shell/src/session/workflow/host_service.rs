//! Disabled workflow host service stub.

#![allow(dead_code, unused_variables)]

use std::sync::Arc;

pub(crate) const WORKFLOW_MAX_AGENT_RUNS: u32 = 1;
pub(crate) const DEFAULT_WORKFLOW_MAX_CONCURRENT_AGENTS: usize = 32;

pub(crate) fn workflow_max_concurrent_agents(configured: usize) -> usize {
    configured.clamp(1, DEFAULT_WORKFLOW_MAX_CONCURRENT_AGENTS)
}

pub(crate) type TelemetryHook = Arc<dyn Fn(&str, &serde_json::Value, bool) + Send + Sync>;
