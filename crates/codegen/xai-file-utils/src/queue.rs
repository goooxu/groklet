//! Disabled upload queue stub (cloud trace upload stripped).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, oneshot};
use xai_grok_auth::AuthCredentialProvider;

use crate::storage_client::Auth401AttributionCallback;
use crate::upload_config::{BlobCompression, TraceExportConfig};

pub trait TraceExportSource: Send + Sync {
    fn resolve(&self) -> TraceExportConfig;
    fn resolve_async(
        &self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = TraceExportConfig> + Send + '_>> {
        Box::pin(std::future::ready(self.resolve()))
    }
    fn proxy_attribution(&self) -> Option<Arc<dyn Auth401AttributionCallback>> {
        None
    }
    fn proxy_credentials(&self) -> Option<Arc<dyn AuthCredentialProvider>> {
        None
    }
    fn proxy_http_client(&self) -> Option<reqwest::Client> {
        None
    }
    fn wait_for_auth_recovery(
        &self,
        _failed_bearer: Option<&str>,
        _timeout: Duration,
    ) -> Option<std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send + '_>>> {
        None
    }
    fn has_usable_credential(&self) -> bool {
        false
    }
}

pub const DEFAULT_MAX_AGE: Duration = Duration::from_secs(2 * 60 * 60);
pub const DEFAULT_AUTH_PARK_PROBE_INTERVAL: Duration = Duration::from_secs(300);
pub const QUEUE_ITEM_SIDECAR_SCHEMA_VERSION: u32 = 1;
pub const SIDECAR_SUFFIX: &str = ".meta.json";

#[derive(Debug, Clone)]
pub struct UploadRetryPolicy {
    pub max_attempts: u32,
    pub initial_delay: Duration,
    pub max_delay: Duration,
    pub multiplier: f64,
    pub max_age: Duration,
    pub auth_park_probe_interval: Duration,
}

impl Default for UploadRetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            initial_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(30),
            multiplier: 2.0,
            max_age: DEFAULT_MAX_AGE,
            auth_park_probe_interval: DEFAULT_AUTH_PARK_PROBE_INTERVAL,
        }
    }
}

fn default_sidecar_schema_version() -> u32 {
    QUEUE_ITEM_SIDECAR_SCHEMA_VERSION
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueItemSidecar {
    #[serde(default = "default_sidecar_schema_version")]
    pub schema_version: u32,
    pub session_id: String,
    pub turn_number: u64,
    pub gcs_path: String,
    pub content_type: String,
    pub artifact_name: String,
    pub enqueued_at: String,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct UploadCompletion {
    pub gcs_url: String,
    pub compression: BlobCompression,
    pub original_size: u64,
    pub stored_size: u64,
}

pub struct EnqueueResult {
    pub completion_rx: oneshot::Receiver<anyhow::Result<UploadCompletion>>,
    pub original_size: u64,
}

#[derive(Debug, Default)]
pub struct UploadQueueStats {
    pub pending: AtomicU64,
    pub pending_bytes: AtomicU64,
    pub inflight: AtomicU64,
    pub enqueued: AtomicU64,
    pub deduplicated: AtomicU64,
    pub uploaded: AtomicU64,
    pub failed: AtomicU64,
    pub circuit_breaker_trips: AtomicU64,
    pub circuit_breaker_active: AtomicBool,
    pub enqueue_fallbacks: AtomicU64,
    pub leaked_temp_files: AtomicU64,
    pub reference_stale: AtomicU64,
    pub dropped_disk_budget: AtomicU64,
    pub dropped_channel_full: AtomicU64,
    pub temp_cleanup_failed: AtomicU64,
    pub auth_parked: AtomicU64,
}

impl UploadQueueStats {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_transition_notify(&self, _notify: Arc<Notify>) {}
}

pub fn try_remove_temp(path: &Path, _stats: Option<&UploadQueueStats>) {
    let _ = std::fs::remove_file(path);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueClosed;

impl std::fmt::Display for QueueClosed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("upload queue is disabled")
    }
}

impl std::error::Error for QueueClosed {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnqueueOutcome {
    Enqueued,
    FellBackToInline,
    Failed { reason: String },
    Deduplicated,
    Skipped { reason: String },
}

#[derive(Debug, Clone)]
pub struct UploadQueue {
    stats: Arc<UploadQueueStats>,
}

impl UploadQueue {
    pub fn spawn(
        _grok_home: &Path,
        _trace_source: Arc<dyn TraceExportSource>,
        _retry_policy: UploadRetryPolicy,
    ) -> Self {
        Self {
            stats: Arc::new(UploadQueueStats::new()),
        }
    }

    pub fn spawn_with_concurrency(
        grok_home: &Path,
        trace_source: Arc<dyn TraceExportSource>,
        retry_policy: UploadRetryPolicy,
        _max_concurrent: usize,
    ) -> Self {
        Self::spawn(grok_home, trace_source, retry_policy)
    }

    pub fn with_client_version(self, _version: impl Into<String>) -> Self {
        self
    }

    pub fn with_max_queue_bytes(self, _max_bytes: u64) -> Self {
        self
    }

    pub async fn enqueue(
        &self,
        _content: &[u8],
        _gcs_path: &str,
        _content_type: &str,
        _artifact_name: &str,
        _session_id: &str,
        _turn_number: u64,
    ) -> anyhow::Result<()> {
        Ok(())
    }

    pub async fn enqueue_bytes_blocking(
        &self,
        _content: &[u8],
        _gcs_path: &str,
        _content_type: &str,
        _artifact_name: &str,
        _session_id: &str,
        _turn_number: u64,
    ) -> EnqueueOutcome {
        EnqueueOutcome::Skipped {
            reason: "cloud upload is disabled".to_string(),
        }
    }

    pub fn enqueue_recovered(
        &self,
        _temp_path: &Path,
        _sidecar_path: &Path,
        _sidecar: &QueueItemSidecar,
    ) -> EnqueueOutcome {
        EnqueueOutcome::Skipped {
            reason: "cloud upload is disabled".to_string(),
        }
    }

    pub async fn enqueue_blocking(
        &self,
        _content: &[u8],
        _gcs_path: &str,
        _content_type: &str,
        _artifact_name: &str,
        _session_id: &str,
        _turn_number: u64,
        _diverted_inline: Option<&AtomicBool>,
    ) -> anyhow::Result<String> {
        anyhow::bail!("cloud upload is disabled in this lightweight build")
    }

    pub async fn enqueue_file(
        &self,
        _source_path: &Path,
        _gcs_path: &str,
        _content_type: &str,
        _artifact_name: &str,
        _session_id: &str,
        _turn_number: u64,
    ) -> anyhow::Result<()> {
        Ok(())
    }

    pub async fn enqueue_file_blocking(
        &self,
        _gcs_path: String,
        _file_path: PathBuf,
        _content_type: String,
        _artifact_name: String,
        _compress: bool,
    ) -> anyhow::Result<EnqueueResult> {
        let (tx, rx) = oneshot::channel();
        let _ = tx.send(Err(anyhow::anyhow!("cloud upload is disabled")));
        Ok(EnqueueResult {
            completion_rx: rx,
            original_size: 0,
        })
    }

    pub async fn enqueue_file_reference(
        &self,
        _gcs_path: String,
        _file_path: PathBuf,
        _content_type: String,
        _artifact_name: String,
    ) -> EnqueueOutcome {
        EnqueueOutcome::Skipped {
            reason: "cloud upload is disabled".to_string(),
        }
    }

    pub async fn wait_idle(&self, _timeout: Duration) -> usize {
        0
    }

    pub async fn drain(&self, _deadline: Duration) -> usize {
        0
    }

    pub fn stats(&self) -> &UploadQueueStats {
        &self.stats
    }

    pub fn stats_arc(&self) -> Arc<UploadQueueStats> {
        Arc::clone(&self.stats)
    }

    pub fn cleanup_orphans(&self, _max_age: Duration) {}
}

pub fn sidecar_path_for(temp_path: &Path) -> PathBuf {
    let mut os = temp_path.as_os_str().to_os_string();
    os.push(SIDECAR_SUFFIX);
    PathBuf::from(os)
}

pub fn temp_path_for_sidecar(sidecar: &Path) -> Option<PathBuf> {
    let s = sidecar.to_str()?;
    s.strip_suffix(SIDECAR_SUFFIX).map(PathBuf::from)
}

pub fn last_orphans_cleaned() -> u64 {
    0
}

pub fn cleanup_orphaned_uploads(_grok_home: &Path, _max_age: Duration) -> u64 {
    0
}
