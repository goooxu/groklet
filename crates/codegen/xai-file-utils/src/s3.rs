//! Disabled S3 cloud-storage stub (AWS SDK stripped).

use std::collections::HashSet;
use std::path::Path;

#[derive(Clone)]
pub struct S3StaticCredentials {
    pub access_key_id: String,
    pub secret_access_key: String,
}

impl std::fmt::Debug for S3StaticCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3StaticCredentials")
            .field("access_key_id", &"[redacted]")
            .field("secret_access_key", &"[redacted]")
            .finish()
    }
}

pub async fn presign_put_url(
    _region: &str,
    _endpoint_url: Option<&str>,
    _creds: &S3StaticCredentials,
    _bucket: &str,
    _key: &str,
    _content_type: &str,
    _expires_in: std::time::Duration,
) -> anyhow::Result<String> {
    anyhow::bail!("S3 cloud upload is disabled in this lightweight build")
}

pub async fn presign_get_url(
    _region: &str,
    _endpoint_url: Option<&str>,
    _creds: &S3StaticCredentials,
    _bucket: &str,
    _key: &str,
    _expires_in: std::time::Duration,
) -> anyhow::Result<String> {
    anyhow::bail!("S3 cloud upload is disabled in this lightweight build")
}

#[allow(clippy::too_many_arguments)]
pub async fn upload_bytes(
    _bucket: &str,
    _object_path: &str,
    _content: &[u8],
    _content_type: &str,
    _region: &str,
    _credentials_content: Option<&str>,
    _credentials_file: Option<&str>,
    _endpoint_url: Option<&str>,
) -> anyhow::Result<String> {
    anyhow::bail!("S3 cloud upload is disabled in this lightweight build")
}

#[allow(clippy::too_many_arguments)]
pub async fn upload_file(
    _bucket: &str,
    _object_path: &str,
    _file_path: &Path,
    _content_type: &str,
    _region: &str,
    _credentials_content: Option<&str>,
    _credentials_file: Option<&str>,
    _endpoint_url: Option<&str>,
) -> anyhow::Result<String> {
    anyhow::bail!("S3 cloud upload is disabled in this lightweight build")
}

#[allow(clippy::too_many_arguments)]
pub async fn upload_stream<R: tokio::io::AsyncRead + Send + Sync + 'static>(
    _bucket: &str,
    _object_path: &str,
    _reader: R,
    _content_type: &str,
    _region: &str,
    _credentials_content: Option<&str>,
    _credentials_file: Option<&str>,
    _endpoint_url: Option<&str>,
) -> anyhow::Result<String> {
    anyhow::bail!("S3 cloud upload is disabled in this lightweight build")
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct S3ExistsResponse {
    pub bucket: String,
    pub path: String,
    pub size: i64,
}

#[allow(dead_code)]
pub struct S3StorageClient {
    bucket: String,
}

#[allow(dead_code)]
impl S3StorageClient {
    pub fn bucket_name(&self) -> &str {
        &self.bucket
    }

    pub async fn new(
        _bucket: String,
        _region: &str,
        _credentials_content: Option<&str>,
        _credentials_file: Option<&str>,
        _endpoint_url: Option<&str>,
    ) -> anyhow::Result<Self> {
        anyhow::bail!("S3 cloud upload is disabled in this lightweight build")
    }

    pub async fn batch_check_exists<S: AsRef<str>>(
        &self,
        _paths: &[S],
    ) -> crate::storage_client::ExistsResult<HashSet<String>> {
        crate::storage_client::ExistsResult::ProbeFailed
    }

    pub async fn batch_upload(
        &self,
        _files: Vec<(String, Vec<u8>, String)>,
    ) -> Option<Vec<prod_mc_cli_chat_proxy_types::BatchUploadResult>> {
        None
    }

    pub async fn check_exists(&self, _path: &str) -> Option<S3ExistsResponse> {
        None
    }
}
