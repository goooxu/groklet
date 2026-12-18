//! Disabled session feedback archive stub (`tar` removed).

#![allow(dead_code, unused_variables)]

pub struct ArchiveCaps {
    pub archive_bytes: u64,
    pub file_bytes: u64,
}

pub const FEEDBACK_ARCHIVE_CAPS: ArchiveCaps = ArchiveCaps {
    archive_bytes: 50 * 1024 * 1024,
    file_bytes: 10 * 1024 * 1024,
};

#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("pack session file: {0}")]
    Pack(#[from] std::io::Error),
    #[error("finalize archive: {0}")]
    Finalize(#[source] std::io::Error),
    #[error("session archive would be empty")]
    Empty,
}

pub fn build_session_archive(
    _session_dir: &std::path::Path,
    _session_id: &str,
) -> Result<Vec<u8>, ArchiveError> {
    Err(ArchiveError::Empty)
}
