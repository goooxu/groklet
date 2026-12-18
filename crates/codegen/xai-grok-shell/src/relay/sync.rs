//! Disabled relay sync stub (cloud WebSocket session relay stripped).

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_client_protocol as acp;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use super::types::AgentType;
use crate::agent::relay::RelayConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectionState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
}

impl ConnectionState {
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected)
    }

    pub fn status_indicator(&self) -> &'static str {
        match self {
            Self::Disconnected => "disconnected",
            Self::Connecting => "connecting",
            Self::Connected => "connected",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RelaySyncState {
    pub last_synced_event_id: Option<String>,
    pub last_synced_at: Option<u64>,
    pub relay_session_id: Option<String>,
    pub synced_count: u64,
}

#[derive(Debug, Clone, Default)]
pub struct SyncStatus {
    pub has_sync_state: bool,
    pub synced_count: u64,
    pub last_synced_event_id: Option<String>,
    pub last_synced_at: Option<u64>,
}

impl RelaySyncState {
    pub fn load(_session_dir: &Path) -> Self {
        Self::default()
    }

    pub fn save(&self, _session_dir: &Path) -> std::io::Result<()> {
        Ok(())
    }

    pub fn exists(_session_dir: &Path) -> bool {
        false
    }

    pub fn get_sync_status(_session_dir: &Path) -> SyncStatus {
        SyncStatus::default()
    }
}

pub fn build_share_url(_session_id: &str) -> String {
    String::new()
}

pub type StatusCallback = Arc<dyn Fn(ConnectionState) + Send + Sync + 'static>;

pub struct RelaySync {
    session_id: String,
    agent_type: AgentType,
    connection_state_rx: watch::Receiver<ConnectionState>,
}

impl RelaySync {
    pub fn new(
        session_id: String,
        _config: RelayConfig,
        agent_type: AgentType,
        _session_dir: Option<PathBuf>,
        _status_cb: Option<StatusCallback>,
    ) -> Self {
        let (_tx, rx) = watch::channel(ConnectionState::Disconnected);
        Self {
            session_id,
            agent_type,
            connection_state_rx: rx,
        }
    }

    pub fn queue(&self, _notification: acp::SessionNotification) {}

    pub fn flush(&self) {}

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn agent_type(&self) -> AgentType {
        self.agent_type
    }

    pub(crate) fn connection_state(&self) -> ConnectionState {
        ConnectionState::Disconnected
    }

    pub fn is_connected(&self) -> bool {
        false
    }

    pub fn pending_count(&self) -> usize {
        0
    }

    pub(crate) fn subscribe_state(&self) -> watch::Receiver<ConnectionState> {
        self.connection_state_rx.clone()
    }
}
