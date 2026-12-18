//! Lightweight local instance identity (hardware machine-id fingerprinting stripped).

use std::sync::OnceLock;

static INSTANCE_ID: OnceLock<String> = OnceLock::new();

pub fn agent_id() -> String {
    "local".to_string()
}

pub async fn agent_id_async() -> String {
    agent_id()
}

pub fn prefetch_agent_id() {}

pub fn agent_instance_id() -> String {
    INSTANCE_ID
        .get_or_init(|| uuid::Uuid::now_v7().to_string())
        .clone()
}

pub fn has_workspace_env_markers() -> bool {
    false
}

pub fn is_special_user() -> bool {
    false
}
