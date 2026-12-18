//! Disabled grok.com ChatMode stub (pure local coding agent build).

#![allow(dead_code, unused_variables)]

use agent_client_protocol as acp;
use std::sync::Arc;
use xai_grok_login::AuthManager;

use crate::remote::chat_models_client::ListModesResponse;

pub const GROK_CHAT_MODE_ENV: &str = "GROK_CHAT_MODE";

pub fn process_chat_mode_enabled() -> bool {
    false
}

#[derive(Clone)]
pub(crate) struct ChatModesManager;

impl ChatModesManager {
    pub(crate) fn new(_auth: Arc<AuthManager>) -> Self {
        Self
    }

    pub(crate) async fn model_state(&self) -> acp::SessionModelState {
        acp::SessionModelState::new(acp::ModelId::new(""), Vec::new())
    }

    pub(crate) fn warm_in_background(&self) {}
}

pub(crate) fn modes_to_model_state(_resp: &ListModesResponse) -> acp::SessionModelState {
    acp::SessionModelState::new(acp::ModelId::new(""), Vec::new())
}
