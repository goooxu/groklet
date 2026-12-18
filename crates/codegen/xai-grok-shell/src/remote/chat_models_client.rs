//! Disabled grok.com chat models HTTP client stub (ChatMode removed).

#![allow(dead_code, unused_variables)]

use serde::Deserialize;
use std::sync::Arc;
use xai_grok_login::AuthManager;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mode {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub badge_text: Option<String>,
    #[serde(default)]
    pub availability: ModeAvailability,
    #[serde(default)]
    pub icon_hint: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl Mode {
    pub fn is_available(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeAvailability {
    pub available: Option<serde_json::Value>,
    pub unavailable: Option<serde_json::Value>,
    pub requires_upgrade: Option<serde_json::Value>,
    pub coming_soon: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListModesResponse {
    #[serde(default)]
    pub modes: Vec<Mode>,
    #[serde(default)]
    pub default_mode_id: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ChatModelsError {
    #[error("ChatMode is disabled in this lightweight local build")]
    Disabled,
}

#[derive(Clone)]
pub struct ChatModelsClient;

impl ChatModelsClient {
    pub fn new(_auth: Arc<AuthManager>) -> Self {
        Self
    }

    pub(crate) async fn list_modes(&self, _locale: &str) -> Result<ListModesResponse, ChatModelsError> {
        Err(ChatModelsError::Disabled)
    }
}
