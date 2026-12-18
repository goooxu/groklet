//! Lightweight pure-Rust tool config types, validation, and canonical slash-command wording.
//! (gRPC / tonic / prost / protobuf removed in this pure-local build.)

#![deny(clippy::indexing_slicing)]

use std::collections::HashMap;
use serde::{Deserialize, Serialize};

pub mod config_validation;
pub mod slash_commands;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolConfigEntry {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params_json: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_override: Option<String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub params_name_overrides: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behavior_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_override: Option<String>,
}

/// Default client-facing tool name derived from a namespaced tool id (`Namespace:tool` -> `tool`).
pub fn default_client_name(id: &str) -> &str {
    id.split(':').nth(1).unwrap_or(id)
}
