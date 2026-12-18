//! Disabled GCS / cloud storage upload stub.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use xai_grok_auth::AuthCredentialProvider;

use crate::storage_client::{Auth401AttributionCallback, ExistsResult, UploadResponse};
use crate::upload_config::UploadMethod;

pub const MULTIPART_UPLOAD_THRESHOLD: u64 = 50 * 1024 * 1024;

pub trait StorageConfig {
    fn bucket_url(&self) -> &str;
    fn upload_method(&self) -> &UploadMethod;
    fn proxy_credentials(&self) -> Option<Arc<dyn AuthCredentialProvider>> {
        None
    }
    fn proxy_attribution(&self) -> Option<Arc<dyn Auth401AttributionCallback>> {
        None
    }
    fn proxy_http_client(&self) -> Option<reqwest::Client> {
        None
    }
}

impl StorageConfig for crate::upload_config::TraceExportConfig {
    fn bucket_url(&self) -> &str {
        self.bucket_url.as_deref().unwrap_or("")
    }
    fn upload_method(&self) -> &UploadMethod {
        &self.upload_method
    }
}

pub async fn upload_bytes<C: StorageConfig>(
    _config: &C,
    _object_path: &str,
    _content: &[u8],
    _content_type: &str,
) -> Result<String> {
    anyhow::bail!("cloud upload is disabled in this lightweight build")
}

pub async fn batch_check_exists<C: StorageConfig, S: AsRef<str>>(
    _config: &C,
    _paths: &[S],
) -> ExistsResult<HashSet<String>> {
    ExistsResult::ProbeFailed
}

pub async fn check_exists<C: StorageConfig>(
    _config: &C,
    _path: &str,
) -> ExistsResult<UploadResponse> {
    ExistsResult::ProbeFailed
}

pub async fn upload_bytes_signed<C: StorageConfig>(
    _config: &C,
    _object_path: &str,
    _content: &[u8],
    _content_type: &str,
) -> Result<String> {
    anyhow::bail!("cloud upload is disabled in this lightweight build")
}

pub async fn upload_file<C: StorageConfig>(
    _config: &C,
    _object_path: &str,
    _file_path: &Path,
    _content_type: &str,
) -> Result<String> {
    anyhow::bail!("cloud upload is disabled in this lightweight build")
}

pub async fn upload_stream<C: StorageConfig, R: tokio::io::AsyncRead + Send + Sync + 'static>(
    _config: &C,
    _object_path: &str,
    _reader: R,
    _content_type: &str,
) -> Result<String> {
    anyhow::bail!("cloud upload is disabled in this lightweight build")
}

pub async fn upload_bytes_via_signed_url(
    _signed_url: &str,
    _content: &[u8],
    _content_type: &str,
) -> Result<()> {
    anyhow::bail!("cloud upload is disabled in this lightweight build")
}
