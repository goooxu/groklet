//! Disabled codebase-graph stub (tree-sitter code navigation stripped).

#![deny(clippy::indexing_slicing)]

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const MAX_INDEXABLE_FILE_SIZE: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileEventKind {
    Created,
    Modified,
    Removed,
    Renamed,
}

#[derive(Debug, Clone)]
pub struct FileEvent {
    pub paths: Vec<PathBuf>,
    pub kind: FileEventKind,
}

impl FileEvent {
    pub fn new(paths: Vec<PathBuf>, kind: FileEventKind) -> Self {
        Self { paths, kind }
    }

    pub fn created(path: PathBuf) -> Self {
        Self::new(vec![path], FileEventKind::Created)
    }

    pub fn modified(path: PathBuf) -> Self {
        Self::new(vec![path], FileEventKind::Modified)
    }

    pub fn removed(path: PathBuf) -> Self {
        Self::new(vec![path], FileEventKind::Removed)
    }

    pub fn renamed(from: PathBuf, to: PathBuf) -> Self {
        Self::new(vec![from, to], FileEventKind::Renamed)
    }
}

#[derive(Debug, Clone)]
pub struct SendError;

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "codebase graph indexing is disabled")
    }
}

impl std::error::Error for SendError {}

#[derive(Debug, Clone, Default)]
pub struct IndexStats {
    pub files: usize,
    pub definitions: usize,
    pub references: usize,
}

impl IndexStats {
    pub fn new(files: usize, definitions: usize, references: usize) -> Self {
        Self {
            files,
            definitions,
            references,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct QueryResult {
    pub symbol: String,
    pub locations: Vec<SymbolLocation>,
}

#[derive(Debug, Clone)]
pub struct SymbolLocation {
    pub path: String,
    pub line: usize,
    pub matched_symbol: Option<String>,
}

impl SymbolLocation {
    pub fn new(path: impl Into<String>, line: usize) -> Self {
        Self {
            path: path.into(),
            line,
            matched_symbol: None,
        }
    }

    pub fn with_symbol(path: impl Into<String>, line: usize, symbol: String) -> Self {
        Self {
            path: path.into(),
            line,
            matched_symbol: Some(symbol),
        }
    }

    pub fn as_path(&self) -> &Path {
        Path::new(&self.path)
    }
}

#[derive(Debug, Clone)]
pub enum QueryError {
    Disabled,
}

impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "codebase graph indexing is disabled")
    }
}

impl std::error::Error for QueryError {}

#[derive(Debug, Clone)]
pub struct IndexManagerConfig {
    pub root_path: PathBuf,
    pub cache_path: Option<PathBuf>,
    pub load_from_cache: bool,
    pub save_to_cache: bool,
}

impl IndexManagerConfig {
    pub fn new(root_path: PathBuf) -> Self {
        Self {
            root_path,
            cache_path: None,
            load_from_cache: false,
            save_to_cache: false,
        }
    }

    pub fn with_cache_path(mut self, path: PathBuf) -> Self {
        self.cache_path = Some(path);
        self
    }

    pub fn without_cache_load(mut self) -> Self {
        self.load_from_cache = false;
        self
    }

    pub fn without_cache_save(mut self) -> Self {
        self.save_to_cache = false;
        self
    }
}

#[derive(Debug, Default)]
pub struct IndexManagerHandle;

impl IndexManagerHandle {
    pub fn send_event(&self, _event: FileEvent) -> Result<(), SendError> {
        Ok(())
    }

    pub fn send_events(&self, _events: Vec<FileEvent>) -> Result<(), SendError> {
        Ok(())
    }

    pub fn rebuild(&self) -> Result<(), SendError> {
        Ok(())
    }

    pub fn get_file_count(&self) -> Option<usize> {
        Some(0)
    }

    pub fn get_stats(&self) -> Option<IndexStats> {
        Some(IndexStats::default())
    }

    pub fn has_definition_blocking(&self, _symbol: &str) -> Option<bool> {
        Some(false)
    }

    pub fn shutdown(&self) -> Result<(), SendError> {
        Ok(())
    }

    pub async fn goto_definition(
        &self,
        _file_path: PathBuf,
        _row: usize,
        _col: usize,
    ) -> Result<Result<QueryResult, QueryError>, SendError> {
        Ok(Err(QueryError::Disabled))
    }

    pub async fn goto_references(
        &self,
        _file_path: PathBuf,
        _row: usize,
        _col: usize,
        _include_definition: bool,
    ) -> Result<Result<QueryResult, QueryError>, SendError> {
        Ok(Err(QueryError::Disabled))
    }

    pub async fn find_definitions(
        &self,
        _symbol: String,
        _context_file: Option<PathBuf>,
    ) -> Result<Vec<SymbolLocation>, SendError> {
        Ok(Vec::new())
    }

    pub async fn find_references(
        &self,
        _symbol: String,
        _context_file: Option<PathBuf>,
    ) -> Result<Vec<SymbolLocation>, SendError> {
        Ok(Vec::new())
    }

    pub fn goto_definition_blocking(
        &self,
        _file_path: PathBuf,
        _row: usize,
        _col: usize,
    ) -> Result<Result<QueryResult, QueryError>, SendError> {
        Ok(Err(QueryError::Disabled))
    }

    pub fn goto_references_blocking(
        &self,
        _file_path: PathBuf,
        _row: usize,
        _col: usize,
        _include_definition: bool,
    ) -> Result<Result<QueryResult, QueryError>, SendError> {
        Ok(Err(QueryError::Disabled))
    }

    pub fn find_definitions_blocking(
        &self,
        _symbol: String,
        _context_file: Option<PathBuf>,
    ) -> Result<Vec<SymbolLocation>, SendError> {
        Ok(Vec::new())
    }

    pub fn find_references_blocking(
        &self,
        _symbol: String,
        _context_file: Option<PathBuf>,
    ) -> Result<Vec<SymbolLocation>, SendError> {
        Ok(Vec::new())
    }
}

pub struct IndexManager;

impl IndexManager {
    pub fn spawn(_config: IndexManagerConfig) -> Arc<IndexManagerHandle> {
        Arc::new(IndexManagerHandle)
    }
}

pub fn is_binary_content(content: &[u8]) -> bool {
    content.iter().take(8192).any(|&b| b == 0)
}
