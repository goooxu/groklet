//! Disabled session-search stub (SQLite FTS5 index stripped).

#![deny(clippy::indexing_slicing)]

use std::io;
use std::path::{Path, PathBuf};

pub mod fts {
    #[derive(Debug, Clone)]
    pub struct SessionSearchRow {
        pub session_id: String,
        pub cwd: String,
        pub title: String,
        pub updated_at_unix: i64,
        pub score: f32,
        pub matched_fields: Vec<String>,
        pub snippet: Option<String>,
    }

    #[derive(Debug, Clone, Default)]
    pub struct QueryResult {
        pub results: Vec<SessionSearchRow>,
        pub next_offset: Option<usize>,
        pub total_estimate: Option<usize>,
    }
}

#[derive(Debug, Clone)]
pub struct IndexableSession {
    pub session_id: String,
    pub cwd: String,
    pub updated_at_unix: i64,
    pub title: String,
    pub updates_path: Option<PathBuf>,
}

#[async_trait::async_trait]
pub trait SessionSource: Send + Sync {
    async fn list_sessions(&self) -> io::Result<Vec<IndexableSession>>;
    async fn load_session(
        &self,
        session_id: &str,
        cwd: &str,
    ) -> io::Result<Option<IndexableSession>>;
}

pub type SessionSourceFactory = fn(PathBuf) -> Box<dyn SessionSource>;
pub type ContentExtractor = fn(&Path) -> io::Result<(String, u64)>;

#[derive(Debug, Clone)]
pub struct SessionSearchRequest {
    pub query: String,
    pub cwd: Option<String>,
    pub limit: usize,
    pub offset: usize,
    pub include_content: bool,
}

#[derive(Debug, Clone)]
pub struct SessionSearchResponse {
    pub results: Vec<fts::SessionSearchRow>,
    pub next_offset: Option<usize>,
    pub total_estimate: Option<usize>,
    pub bootstrapping: bool,
}

impl SessionSearchResponse {
    pub fn still_settling() -> Self {
        Self {
            results: Vec::new(),
            next_offset: None,
            total_estimate: Some(0),
            bootstrapping: false,
        }
    }

    pub fn empty() -> Self {
        Self::still_settling()
    }
}

#[derive(Debug, Clone, Default)]
pub struct SearchIndexStatus {
    pub bootstrapping: bool,
    pub indexed: u64,
    pub total: u64,
    pub skipped: u64,
    pub unchanged: u64,
}

#[derive(Debug, Clone, Default)]
pub struct SearchIndexManager;

impl SearchIndexManager {
    pub fn start(_source_factory: SessionSourceFactory, _extract: ContentExtractor) -> Self {
        Self
    }

    pub fn bootstrap_once(&self, _root: PathBuf) {}

    pub fn status(&self) -> SearchIndexStatus {
        SearchIndexStatus::default()
    }

    pub fn enqueue(&self, _root: PathBuf, _session_id: String, _cwd: String) {}
}

pub async fn execute_search(
    _manager: Option<&SearchIndexManager>,
    _root_dir: &Path,
    _req: &SessionSearchRequest,
) -> io::Result<SessionSearchResponse> {
    Ok(SessionSearchResponse::empty())
}

pub async fn evict_session(_root_dir: &Path, _session_id: &str) {}
