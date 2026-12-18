//! Disabled proxy storage client stub (cloud trace upload stripped).

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use xai_grok_auth::AuthCredentialProvider;

pub trait Auth401AttributionCallback: Send + Sync + std::fmt::Debug {
    fn record_401(&self, operation: &str, sent_bearer_prefix: Option<&str>);
}

#[derive(Debug, Clone, Default)]
pub struct RetryConfig;

impl RetryConfig {
    pub fn new() -> Self { Self }
    pub fn conservative() -> Self { Self }
    pub fn with_initial_delay(self, _delay: Duration) -> Self { self }
    pub fn with_max_delay(self, _delay: Duration) -> Self { self }
    pub fn with_max_retries(self, _retries: u32) -> Self { self }
    pub fn with_multiplier(self, _multiplier: f64) -> Self { self }
    pub fn with_jitter_factor(self, _factor: f64) -> Self { self }
}

#[derive(Debug)]
pub struct HttpUploadError {
    pub status_code: u16,
    pub message: String,
}

impl std::fmt::Display for HttpUploadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HTTP {}: {}", self.status_code, self.message)
    }
}

impl std::error::Error for HttpUploadError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExistsResult<T> {
    Found(T),
    NotFound,
    Unauthorized,
    ProbeFailed,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UploadResponse {
    pub bucket: String,
    pub path: String,
    pub size: i64,
    #[serde(default)]
    pub gcs_url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UploadLimits {
    pub max_file_size: u64,
}

#[derive(Debug, Clone, Default)]
pub struct StaticGrokAuth {
    token: Option<String>,
}

impl StaticGrokAuth {
    pub fn new(user_token: Option<String>) -> Self {
        Self { token: user_token }
    }

    pub fn wire_bearer(&self) -> Option<String> {
        self.token.clone()
    }
}

#[derive(Debug, Clone, Default)]
pub struct MultipartUploadOptions;

impl MultipartUploadOptions {
    pub fn new() -> Self { Self }
    pub fn with_part_size(self, _size_bytes: usize) -> Self { self }
    pub fn with_max_concurrent(self, _max: usize) -> Self { self }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MultipartInitResponse {
    pub upload_id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SignedPartUrl {
    pub part_number: u32,
    pub url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MultipartUploadPartResponse {
    pub etag: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UploadedPartInfo {
    pub part_number: u32,
    pub etag: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MultipartCompleteResponse {
    pub gcs_url: String,
}

#[derive(Debug, Clone, Default)]
pub struct StorageClient;

impl StorageClient {
    pub fn new(_proxy_base_url: &str, _user_token: &str) -> Self {
        Self
    }

    pub fn with_provider(
        _proxy_base_url: &str,
        _http_client: reqwest::Client,
        _credentials: Arc<dyn AuthCredentialProvider>,
    ) -> Self {
        Self
    }

    pub fn storage_breaker_is_open(&self) -> bool {
        false
    }

    pub fn with_attribution(self, _callback: Arc<dyn Auth401AttributionCallback>) -> Self {
        self
    }

    pub fn with_client_identity(self, _name: impl Into<String>, _version: impl Into<String>) -> Self {
        self
    }

    pub fn with_client_mode(self, _mode: impl Into<String>) -> Self {
        self
    }

    pub fn with_retry_config(self, _config: RetryConfig) -> Self {
        self
    }

    pub async fn get_upload_limits(&self) -> Result<UploadLimits> {
        anyhow::bail!("cloud upload is disabled in this lightweight build")
    }

    pub async fn check_exists(&self, _path: &str) -> ExistsResult<UploadResponse> {
        ExistsResult::ProbeFailed
    }

    pub async fn batch_check_exists<S: AsRef<str>>(
        &self,
        _paths: &[S],
    ) -> ExistsResult<HashSet<String>> {
        ExistsResult::ProbeFailed
    }

    pub async fn batch_upload(
        &self,
        _files: Vec<(String, Vec<u8>, String)>,
    ) -> Option<Vec<prod_mc_cli_chat_proxy_types::BatchUploadResult>> {
        None
    }

    pub async fn batch_upload_json(
        &self,
        _files: Vec<(String, Vec<u8>, String)>,
    ) -> Option<Vec<prod_mc_cli_chat_proxy_types::BatchUploadResult>> {
        None
    }

    pub async fn download_blob(&self, _storage_path: &str, _dest: &Path) -> Result<()> {
        anyhow::bail!("cloud blob download is disabled in this lightweight build")
    }

    pub async fn upload(&self, _path: &str, _content: &[u8], _content_type: &str) -> Result<UploadResponse> {
        anyhow::bail!("cloud upload is disabled in this lightweight build")
    }

    pub async fn upload_file(&self, _path: &str, _file_path: &Path, _content_type: &str) -> Result<UploadResponse> {
        anyhow::bail!("cloud upload is disabled in this lightweight build")
    }

    pub async fn upload_stream<R>(
        &self,
        _path: &str,
        _reader: R,
        _content_type: &str,
    ) -> Result<UploadResponse> {
        anyhow::bail!("cloud upload is disabled in this lightweight build")
    }

    pub async fn upload_multipart(
        &self,
        _path: &str,
        _file_path: &Path,
        _content_type: &str,
        _options: Option<MultipartUploadOptions>,
    ) -> Result<MultipartCompleteResponse> {
        anyhow::bail!("cloud upload is disabled in this lightweight build")
    }

    pub async fn get_signed_upload_url(&self, _path: &str, _content_type: &str) -> Result<String> {
        anyhow::bail!("cloud upload is disabled in this lightweight build")
    }

    pub async fn upload_via_signed_url(
        &self,
        _signed_url: &str,
        _content: &[u8],
        _content_type: &str,
    ) -> Result<()> {
        anyhow::bail!("cloud upload is disabled in this lightweight build")
    }

    pub async fn upload_bytes_signed(
        &self,
        _path: &str,
        _content: &[u8],
        _content_type: &str,
    ) -> Result<String> {
        anyhow::bail!("cloud upload is disabled in this lightweight build")
    }
}
