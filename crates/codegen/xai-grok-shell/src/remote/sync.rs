//! Disabled remote session sync stub (pure local agent build).

use agent_client_protocol as acp;

use crate::remote::BackendClient;
use crate::session::export::ExportedMetadata;

#[derive(Clone, Default)]
pub struct RemoteSync;

impl RemoteSync {
    pub fn new(_session_id: String, _metadata: ExportedMetadata, _client: BackendClient) -> Self {
        Self
    }

    pub fn queue(&self, _notification: acp::SessionNotification) {}

    pub fn flush(&self) {}

    pub fn set_title(&self, _title: String) {}

    pub fn set_manual_title(&self, _title: String) {}

    pub fn clear_title(&self) {}

    pub fn set_agent_id(&self, _agent_id: String) {}

    pub fn set_model_id(&self, _model_id: String) {}
}
