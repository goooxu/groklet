//! Disabled remote session pull stub (pure local agent build).

use crate::remote::BackendClient;
use crate::session::info::Info;

#[derive(Debug)]
pub enum PullResult {
    Hydrated(Info),
    NotFound,
}

pub async fn pull_session_to_local(
    _session_id: &str,
    _client: &BackendClient,
) -> anyhow::Result<PullResult> {
    Ok(PullResult::NotFound)
}
