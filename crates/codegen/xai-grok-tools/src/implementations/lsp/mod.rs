//! Disabled LSP stub (async-lsp client stripped).

pub mod config;
mod types;

pub use types::{
    DiagnosticEntry, DiagnosticSeverityLevel, DiskChangeKind, FileDiagnosticEntry, LspBackend,
    LspConfig, LspOperation, LspToolInput, LspToolResult,
};

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use crate::notification::ToolNotificationHandle;
use config::LspServerConfig;

pub const DIAGNOSTICS_DRAIN_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(500);

#[derive(Debug, Clone, Default)]
pub struct DiagnosticsSummary {
    pub text: String,
    pub file_count: usize,
    pub diagnostic_count: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum LspError {
    #[error("failed to spawn LSP server: {0}")]
    SpawnFailed(String),
    #[error("LSP server '{0}' timed out after {1:?}")]
    Timeout(String, std::time::Duration),
    #[error("LSP initialization failed: {0}")]
    InitFailed(String),
    #[error("LSP request failed: {0}")]
    RequestFailed(String),
    #[error("invalid file path")]
    InvalidPath,
}

pub struct LspManager;

impl LspManager {
    pub fn new(
        _servers: BTreeMap<String, LspServerConfig>,
        _cwd: PathBuf,
        _auto_start: bool,
        _notifications: ToolNotificationHandle,
    ) -> Self {
        Self
    }

    pub fn with_process_scope(
        self,
        _scope: Option<xai_tty_utils::ProcessScope>,
    ) -> Self {
        self
    }
}

pub struct LspBackendAdapter;

impl LspBackendAdapter {
    pub fn new(_manager: Arc<tokio::sync::Mutex<LspManager>>) -> Self {
        Self
    }
}

#[async_trait::async_trait]
impl LspBackend for LspBackendAdapter {
    fn ensure_started_background(&self) {}

    async fn ensure_ready(&self) -> Result<(), String> {
        Err("LSP is disabled in this lightweight build".to_string())
    }

    fn is_ready(&self) -> bool {
        false
    }

    async fn dispatch(&self, _input: &LspToolInput) -> LspToolResult {
        LspToolResult {
            text: "LSP tools are disabled in this lightweight build.".to_string(),
            is_error: true,
        }
    }

    async fn drain_diagnostics(&self, _timeout: std::time::Duration) -> Option<DiagnosticsSummary> {
        None
    }

    async fn notify_file_changed(&self, _path: &std::path::Path, _content: &str) {}

    async fn notify_file_event(
        &self,
        _path: &std::path::Path,
        _content: Option<&str>,
        _kind: DiskChangeKind,
    ) {
    }

    async fn read_diagnostics(&self, _paths: &[PathBuf]) -> Vec<FileDiagnosticEntry> {
        Vec::new()
    }
}
