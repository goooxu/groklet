//! Disabled cross-session memory stub (SQLite, sqlite-vec, embeddings, watcher, and dream stripped).

#![allow(dead_code, unused_imports, unused_variables)]
#![deny(clippy::indexing_slicing)]

pub const MAX_FORGET_FILE_BYTES: u64 = 512 * 1024;
pub const MAX_MANUAL_OBSERVATION_BYTES: usize = 8 * 1024;

pub fn init_sqlite_vec() {}

pub mod observation {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum MemorySearchSource {
        Tool,
        Injection,
        CompactionRecovery,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum MemoryRetrievalMode {
        FtsOnly,
        Hybrid,
        EmbeddingFallback,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum MemorySearchOutcome {
        Results,
        Empty,
        Error,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum MemorySearchErrorClass {
        IndexOpen,
        Fts,
        Vector,
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct MemorySearchObservation {
        pub source: MemorySearchSource,
        pub mode: MemoryRetrievalMode,
        pub outcome: MemorySearchOutcome,
        pub query_length: usize,
        pub keyword_count: usize,
        pub result_count: usize,
        pub top_score: f64,
        pub min_score_threshold: f64,
        pub duration_ms: u64,
        pub is_vector_available: bool,
        pub error_class: Option<MemorySearchErrorClass>,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct MemoryWatcherSyncObservation {
        pub dirty_file_count: usize,
        pub is_claimed: bool,
        pub reindexed_count: usize,
        pub embedded_count: usize,
        pub duration_ms: u64,
    }

    pub trait MemoryObservationSink: Send + Sync {
        fn observe_search(&self, observation: MemorySearchObservation);
        fn observe_watcher_sync(&self, observation: MemoryWatcherSyncObservation);
    }

    impl MemoryObservationSink for () {
        fn observe_search(&self, _: MemorySearchObservation) {}
        fn observe_watcher_sync(&self, _: MemoryWatcherSyncObservation) {}
    }

    pub fn noop_memory_observation_sink() -> std::sync::Arc<dyn MemoryObservationSink> {
        std::sync::Arc::new(())
    }
}

pub use observation::*;

pub mod v2_clock {
    use std::sync::Arc;

    pub trait V2Clock: Send + Sync {
        fn now_unix(&self) -> i64;
    }

    pub type SharedV2Clock = Arc<dyn V2Clock>;

    #[derive(Debug, Default)]
    pub struct SystemV2Clock;

    impl V2Clock for SystemV2Clock {
        fn now_unix(&self) -> i64 {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        }
    }

    pub fn system_v2_clock() -> SharedV2Clock {
        Arc::new(SystemV2Clock)
    }
}

pub use v2_clock::{SharedV2Clock, SystemV2Clock, V2Clock, system_v2_clock};

pub mod storage {
    use std::path::{Path, PathBuf};
    use xai_grok_config_types::MemoryMode;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum MemoryScope {
        Global,
        Workspace,
    }

    #[derive(Debug, thiserror::Error)]
    pub enum SaveRememberNoteError {
        #[error("memory is disabled in this lightweight build")]
        Disabled,
        #[error(transparent)]
        Io(#[from] std::io::Error),
    }

    #[derive(Debug, Clone)]
    pub struct MemoryStorage {
        root: PathBuf,
        workspace_dir: PathBuf,
        mode: MemoryMode,
    }

    impl MemoryStorage {
        pub fn new(cwd: &Path, memory_root: Option<&Path>) -> Self {
            Self::new_for_mode(cwd, memory_root, MemoryMode::Legacy)
        }

        pub fn new_flat(cwd: &Path, root: &Path) -> Self {
            Self::new_for_mode(cwd, Some(root), MemoryMode::Legacy)
        }

        pub fn new_for_mode(cwd: &Path, memory_root: Option<&Path>, mode: MemoryMode) -> Self {
            let root = memory_root
                .map(Path::to_path_buf)
                .unwrap_or_else(|| cwd.join(".memory-disabled"));
            Self {
                workspace_dir: root.join("workspace"),
                root,
                mode,
            }
        }

        pub fn mode(&self) -> MemoryMode {
            self.mode
        }

        pub fn is_ephemeral(&self) -> bool {
            false
        }

        pub fn ensure_initialized(&self) -> std::io::Result<()> {
            Ok(())
        }

        pub fn root_dir(&self) -> &Path {
            &self.root
        }

        pub fn global_dir(&self) -> &Path {
            &self.root
        }

        pub fn workspace_dir(&self) -> &Path {
            &self.workspace_dir
        }

        pub fn index_path(&self) -> PathBuf {
            self.workspace_dir.join("index.sqlite")
        }

        pub fn sessions_dir(&self) -> PathBuf {
            self.workspace_dir.join("sessions")
        }

        pub fn global_memory_file(&self) -> PathBuf {
            self.root.join("MEMORY.md")
        }

        pub fn workspace_memory_file(&self) -> PathBuf {
            self.workspace_dir.join("MEMORY.md")
        }

        pub fn list_memory_files(&self) -> std::io::Result<Vec<PathBuf>> {
            Ok(Vec::new())
        }

        pub fn total_chunk_count(&self) -> usize {
            0
        }

        pub fn gc(&self, _max_age_days: u64) -> std::io::Result<usize> {
            Ok(0)
        }

        pub fn classify_source(&self, _path: &Path) -> &'static str {
            "workspace"
        }

        pub fn read_file_content(&self, _path: &Path) -> std::io::Result<String> {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "memory is disabled",
            ))
        }

        pub fn write_daily_log(
            &self,
            _date: &str,
            _slug: &str,
            _session_id: &str,
            _content: &str,
            _append: bool,
        ) -> std::io::Result<PathBuf> {
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "memory is disabled in this lightweight build",
            ))
        }

        pub fn save_remember_note(
            &self,
            _note: &str,
        ) -> Result<(), SaveRememberNoteError> {
            Err(SaveRememberNoteError::Disabled)
        }

        pub fn clear_workspace(&self) -> std::io::Result<bool> {
            Ok(false)
        }

        pub fn clear_global(&self) -> std::io::Result<bool> {
            Ok(false)
        }
    }

    pub fn slugify(s: &str, max_len: usize) -> String {
        s.chars()
            .take(max_len)
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect()
    }
}

pub use storage::{MemoryScope, MemoryStorage, SaveRememberNoteError};

pub mod embedding {
    use anyhow::Result;
    use async_trait::async_trait;
    use xai_grok_config_types::MemoryEmbeddingConfig;

    #[async_trait]
    pub trait EmbeddingProvider: Send + Sync {
        async fn embed_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>>;
        fn model_name(&self) -> &str;
        fn dimensions(&self) -> Option<usize> {
            None
        }
    }

    #[derive(Debug, Default)]
    pub struct ApiEmbeddingProvider;

    impl ApiEmbeddingProvider {
        pub fn from_session(
            _config: &MemoryEmbeddingConfig,
            _base_url: String,
            _api_key: String,
        ) -> Option<Self> {
            None
        }
    }

    #[async_trait]
    impl EmbeddingProvider for ApiEmbeddingProvider {
        async fn embed_batch(&self, _texts: &[&str]) -> Result<Vec<Vec<f32>>> {
            Ok(Vec::new())
        }

        fn model_name(&self) -> &str {
            "disabled"
        }
    }
}

pub mod index {
    use std::path::Path;
    use xai_grok_config_types::MemoryIndexConfig;
    use crate::storage::MemoryStorage;

    #[derive(Debug, Clone, Copy, Default)]
    pub struct ReindexStats {
        pub added: usize,
        pub updated: usize,
        pub removed: usize,
    }

    #[derive(Debug, Default)]
    pub struct MemoryIndex;

    impl MemoryIndex {
        pub fn open_or_create(
            _path: &Path,
            _storage: MemoryStorage,
            _config: MemoryIndexConfig,
            _embed_dims: usize,
        ) -> anyhow::Result<Self> {
            Ok(Self)
        }

        pub fn total_chunks(&self) -> usize {
            0
        }

        pub fn reindex_all(
            &self,
            _storage: &MemoryStorage,
            _config: &MemoryIndexConfig,
        ) -> anyhow::Result<usize> {
            Ok(0)
        }

        pub fn reindex_file(&mut self, _path: &Path, _source: &str) -> anyhow::Result<ReindexStats> {
            Ok(ReindexStats::default())
        }

        pub fn delete_path(&mut self, _path: &Path) -> anyhow::Result<usize> {
            Ok(0)
        }
    }
}

pub use index::MemoryIndex;

pub mod watcher {
    use std::path::Path;

    #[derive(Debug, Default)]
    pub struct MemoryFileWatcher;

    impl MemoryFileWatcher {
        pub fn start(_dir: &Path) -> Option<Self> {
            None
        }
    }
}

pub mod backend {
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;
    use async_trait::async_trait;
    use xai_grok_auth::AuthCredentialProvider;
    use xai_grok_config_types::{MemoryEmbeddingConfig, MemorySearchConfig};
    use xai_grok_tools::types::SharedApiKeyProvider;
    use xai_grok_tools::types::memory_backend::{MemoryBackend, MemorySearchResult};

    use crate::embedding::EmbeddingProvider;
    use crate::observation::{MemoryObservationSink, MemorySearchSource, noop_memory_observation_sink};
    use crate::storage::MemoryStorage;
    use crate::watcher::MemoryFileWatcher;

    #[derive(Clone, Default)]
    pub struct EndpointScopedCredentials;

    impl std::fmt::Debug for EndpointScopedCredentials {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("EndpointScopedCredentials").finish()
        }
    }

    impl EndpointScopedCredentials {
        pub fn none() -> Self {
            Self
        }

        pub fn is_empty(&self) -> bool {
            true
        }

        pub fn for_endpoint(
            _endpoint: &str,
            _is_xai_endpoint: fn(&str) -> bool,
            _auth_credentials: Option<Arc<dyn AuthCredentialProvider>>,
            _api_key_provider: Option<SharedApiKeyProvider>,
        ) -> Self {
            Self
        }
    }

    #[derive(Clone)]
    pub struct MemoryBackendParams {
        pub session_id: String,
        pub embed_config: Option<MemoryEmbeddingConfig>,
        pub embed_base_url: String,
        pub embed_api_key: Option<String>,
        pub search_config: MemorySearchConfig,
        pub watcher: Option<Arc<MemoryFileWatcher>>,
        pub stale_claim_secs: i64,
        pub search_source: MemorySearchSource,
        pub observation_sink: Arc<dyn MemoryObservationSink>,
        pub embedding_credentials: EndpointScopedCredentials,
    }

    impl Default for MemoryBackendParams {
        fn default() -> Self {
            Self {
                session_id: String::new(),
                embed_config: None,
                embed_base_url: String::new(),
                embed_api_key: None,
                search_config: MemorySearchConfig::default(),
                watcher: None,
                stale_claim_secs: 60,
                search_source: MemorySearchSource::Tool,
                observation_sink: noop_memory_observation_sink(),
                embedding_credentials: EndpointScopedCredentials,
            }
        }
    }

    impl MemoryBackendParams {
        pub async fn make_embedding_provider(&self) -> Option<crate::embedding::ApiEmbeddingProvider> {
            None
        }
    }

    pub struct MemoryBackendImpl {
        storage: MemoryStorage,
        pub search_counter: Arc<AtomicU64>,
    }

    impl MemoryBackendImpl {
        pub fn from_session_params(storage: MemoryStorage, _params: &MemoryBackendParams) -> Self {
            Self {
                storage,
                search_counter: Arc::new(AtomicU64::new(0)),
            }
        }
    }

    #[async_trait]
    impl MemoryBackend for MemoryBackendImpl {
        async fn search(
            &self,
            _query: &str,
            _max_results: usize,
            _min_score: f64,
        ) -> Result<Vec<MemorySearchResult>, Box<dyn std::error::Error + Send + Sync>> {
            Ok(Vec::new())
        }

        fn get(
            &self,
            _path: &str,
            _from: Option<usize>,
            _lines: Option<usize>,
        ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
            Err("memory is disabled in this lightweight build".into())
        }

        fn total_chunks(&self) -> Result<usize, Box<dyn std::error::Error + Send + Sync>> {
            Ok(0)
        }
    }
}

pub use backend::{EndpointScopedCredentials, MemoryBackendImpl, MemoryBackendParams};

pub mod v2 {
    use std::path::Path;

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum V2MemoryScope {
        Global,
        Workspace,
    }

    #[derive(Debug, Clone, Copy, Default)]
    pub struct V2ManifestBudget {
        pub max_bytes: usize,
        pub max_entries: usize,
    }

    impl V2ManifestBudget {
        pub fn compact() -> Self {
            Self::default()
        }
    }

    #[derive(Debug, Clone, Default)]
    pub struct V2Manifest {
        pub content: String,
        pub included_entries: usize,
    }

    pub fn set_configured_manifest_budget(_budget: V2ManifestBudget) {}

    pub fn regenerate_scope_manifest(
        _dir: &Path,
        _scope: V2MemoryScope,
        _budget: V2ManifestBudget,
    ) -> std::io::Result<V2Manifest> {
        Ok(V2Manifest::default())
    }
}

pub use v2::{
    V2Manifest, V2ManifestBudget, V2MemoryScope, regenerate_scope_manifest,
    set_configured_manifest_budget,
};

pub mod v2_access {
    use std::path::{Path, PathBuf};

    #[derive(Debug, Clone, Default)]
    pub struct V2MemoryAccessPolicy;

    impl V2MemoryAccessPolicy {
        pub fn new(_global_dir: PathBuf, _workspace_dir: PathBuf) -> Self {
            Self
        }

        pub fn is_memory_path(&self, _path: &Path) -> bool {
            false
        }
    }
}

pub use v2_access::V2MemoryAccessPolicy;

pub mod archive {
    use crate::storage::MemoryStorage;

    pub fn build_memory_archive(_storage: &MemoryStorage) -> Result<Vec<u8>, String> {
        Err("memory archive is disabled in this lightweight build".to_string())
    }
}

pub mod flush {
    use xai_grok_config_types::MemoryFlushConfig;

    pub fn should_flush(
        _total_tokens: u64,
        _context_window: u64,
        _compact_threshold_percent: u8,
        _flush_config: &MemoryFlushConfig,
        _last_flush_compaction: u64,
        _current_compaction_count: u64,
    ) -> bool {
        false
    }
}

pub mod chunker {}
pub mod dream {}
pub mod dream_lock {}
pub mod mmr {}
pub mod query_expansion {}
pub mod schema {}
pub mod search {}
pub mod text_utils {}

pub async fn embed_missing_chunks(
    _index: &MemoryIndex,
    _provider: &dyn embedding::EmbeddingProvider,
) -> usize {
    0
}
