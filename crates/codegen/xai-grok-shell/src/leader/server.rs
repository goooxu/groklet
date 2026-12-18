//! Disabled multi-client leader IPC server stub (standalone single-process mode).

#![allow(dead_code, unused_imports, unused_variables)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex};

use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use xai_grok_shell_base::cpu_profile::CpuProfileManager;

use super::cursor_worker::CursorWorkerControl;
use super::roster_merge::ExternalRoster;
use crate::agent::activity::AgentActivity;
use crate::agent::config::CursorWorkerConfig;

pub(super) fn method_of(v: &serde_json::Value) -> Option<&str> {
    v.get("method").and_then(|m| m.as_str())
}

#[derive(Debug, Clone)]
pub struct LeaderServerMetadata {
    pub pid: u32,
    pub socket_path: PathBuf,
    pub lock_path: PathBuf,
    pub ws_url_suffix: String,
    pub leader_binary_version: String,
}

#[derive(Debug, Default)]
pub struct WorkspaceControl;

impl WorkspaceControl {
    pub fn new(_workspace: Option<Arc<xai_grok_workspace::WorkspaceHandle>>) -> Self {
        Self
    }

    pub fn set_auth_manager(&self, _auth: Arc<xai_grok_login::AuthManager>) {}

    pub async fn stop_if_running(&self) {}
}

#[derive(Debug, Clone)]
pub struct LeaderServerControlState {
    pub metadata: LeaderServerMetadata,
    pub cpu_profile: Arc<Mutex<CpuProfileManager>>,
    pub workspace: Arc<WorkspaceControl>,
    pub(crate) cursor_worker: Arc<CursorWorkerControl>,
}

impl LeaderServerControlState {
    pub fn new(metadata: LeaderServerMetadata) -> Self {
        Self {
            metadata,
            cpu_profile: Arc::new(Mutex::new(CpuProfileManager::new())),
            workspace: Arc::new(WorkspaceControl::new(None)),
            cursor_worker: Arc::new(CursorWorkerControl::new(
                CursorWorkerConfig::default(),
                None,
                crate::util::grok_home::grok_home(),
                ExternalRoster::new(),
            )),
        }
    }

    pub fn with_default_hub_url(self, _hub_url: Option<String>) -> Self {
        self
    }

    pub fn with_workspace(
        mut self,
        workspace: Arc<xai_grok_workspace::WorkspaceHandle>,
    ) -> Self {
        self.workspace = Arc::new(WorkspaceControl::new(Some(workspace)));
        self
    }

    pub(crate) fn with_cursor_worker(
        mut self,
        config: CursorWorkerConfig,
        hub_url: Option<String>,
        grok_home: PathBuf,
        external_roster: ExternalRoster,
    ) -> Self {
        self.cursor_worker = Arc::new(CursorWorkerControl::new(
            config,
            hub_url,
            grok_home,
            external_roster,
        ));
        self
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("Failed to acquire leader lock: {0}")]
    LockFailed(#[from] super::lock::LockError),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

#[allow(clippy::too_many_arguments)]
pub async fn run_leader_server(
    _socket_path: PathBuf,
    _acp_tx: mpsc::UnboundedSender<String>,
    _response_rx: mpsc::UnboundedReceiver<String>,
    _cancel: CancellationToken,
    _no_exit_on_disconnect: bool,
    _client_count: Arc<AtomicUsize>,
    _agent_busy: Arc<AtomicBool>,
    _agent_activity: AgentActivity,
    _ready_rx: watch::Receiver<bool>,
    _relay_demand_tx: watch::Sender<bool>,
    _shutdown_tx: watch::Sender<super::protocol::ShutdownReason>,
    _leader_version_override: Option<&'static str>,
    _control_state: LeaderServerControlState,
) -> Result<(), ServerError> {
    Err(ServerError::Io(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "Multi-client leader server is disabled in this lightweight standalone build",
    )))
}

pub struct ServerHandle {
    pub cancel: CancellationToken,
    pub acp_rx: mpsc::UnboundedReceiver<String>,
    pub response_tx: mpsc::UnboundedSender<String>,
    pub client_count: Arc<AtomicUsize>,
    pub agent_busy: Arc<AtomicBool>,
    pub ready_tx: watch::Sender<bool>,
    pub shutdown_tx: watch::Sender<super::protocol::ShutdownReason>,
    pub relay_demand_rx: watch::Receiver<bool>,
    pub control_state: LeaderServerControlState,
}

pub async fn spawn_leader_server(_socket_path: PathBuf) -> Result<ServerHandle, ServerError> {
    Err(ServerError::Io(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "Multi-client leader server is disabled in this lightweight standalone build",
    )))
}
