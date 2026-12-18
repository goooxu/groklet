//! Disabled local Rhai workflow subsystem stub (`xai-workflow` / `rhai` removed).

#![allow(dead_code)]

use serde::{Deserialize, Serialize};

pub(crate) mod host_service;
pub(crate) mod listing;
pub(crate) mod manager;
pub(crate) mod notify;
pub(crate) mod registry;
pub(crate) mod request_service;
pub(crate) mod schema_contract;
pub(crate) mod store;
pub(crate) mod tracker;

pub(crate) const DEFAULT_AGENT_BUDGET: u64 = 128;
pub(crate) const MAX_AGENT_BUDGET: u64 = 1_024;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseMeta {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WorkflowMeta {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
    #[serde(default)]
    pub phases: Vec<PhaseMeta>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, strum::AsRefStr)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub(crate) enum PauseKind {
    User,
    BackOff,
    NoProgress,
    Verification,
    Infra,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum WorkflowOutcome {
    Completed {
        result: serde_json::Value,
    },
    Paused {
        kind: PauseKind,
        message: String,
    },
    BudgetExceeded {
        message: String,
    },
    Failed {
        error: String,
    },
    Cancelled,
}
