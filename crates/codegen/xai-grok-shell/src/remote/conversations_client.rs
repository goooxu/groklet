//! Disabled grok.com remote conversations client stub (ChatMode removed).

#![allow(dead_code, unused_variables)]

use serde::{Deserialize, Serialize};
use std::sync::Arc;
use xai_grok_login::AuthManager;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub starred: bool,
    #[serde(default)]
    pub create_time: Option<String>,
    #[serde(default)]
    pub modify_time: Option<String>,
    #[serde(default)]
    pub workspaces: Vec<Workspace>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    #[serde(default)]
    pub workspace_id: String,
}

#[derive(Debug, Clone, Default)]
pub struct ConvQuery {
    pub page_size: i64,
    pub page_token: Option<String>,
    pub search_query: Option<String>,
    pub workspace_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListConversationsPage {
    #[serde(default)]
    pub conversations: Vec<Conversation>,
    #[serde(default)]
    pub next_page_token: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateConversationBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starred: Option<bool>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConvError {
    #[error("No OAuth credentials (ChatMode disabled)")]
    NoOauth,
    #[error("HTTP error {status}")]
    Http { status: u16 },
    #[error("Remote conversations are disabled in this lightweight local build")]
    Disabled,
}

#[derive(Clone)]
pub struct ConversationsClient;

impl ConversationsClient {
    pub fn new(_auth: Arc<AuthManager>) -> Self {
        Self
    }

    pub async fn list_conversations(
        &self,
        _query: &ConvQuery,
    ) -> Result<ListConversationsPage, ConvError> {
        Ok(ListConversationsPage::default())
    }

    pub async fn update_conversation(
        &self,
        _conversation_id: &str,
        _body: &UpdateConversationBody,
    ) -> Result<(), ConvError> {
        Err(ConvError::Disabled)
    }

    pub(crate) async fn soft_delete_conversation(
        &self,
        _conversation_id: &str,
    ) -> Result<(), ConvError> {
        Err(ConvError::Disabled)
    }
}
