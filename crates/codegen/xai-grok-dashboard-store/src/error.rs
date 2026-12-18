//! Error types for the disabled dashboard-store stub.

pub type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("workspace store is schema v{found}; this build supports v{supported} (read-only)")]
    NewerSchema { found: u32, supported: u32 },

    #[error("workspace is full ({capacity} members) and every member is pinned")]
    AllPinned { capacity: usize },

    #[error("no workspace member {session_id} ({kind})")]
    MemberNotFound { session_id: String, kind: String },

    #[error("invalid workspace layout patch: {reason}")]
    InvalidLayoutPatch { reason: &'static str },

    #[error("invalid session id: {reason}")]
    InvalidSessionId { reason: &'static str },

    #[error("cwd is required for build members")]
    CwdRequired,

    #[error("cwd must be an absolute path")]
    CwdNotAbsolute,

    #[error("cwd exceeds {max} bytes")]
    CwdTooLong { max: usize },

    #[error("invalid unknown {column} value: {reason}")]
    InvalidEnumValue {
        column: &'static str,
        reason: &'static str,
    },

    #[error("unknown {column} value exceeds {max} bytes")]
    EnumValueTooLong { column: &'static str, max: usize },

    #[error("workspace store busy after {waited_ms}ms")]
    Busy { waited_ms: u64 },

    #[error("workspace store file is unusable: {source}")]
    Unusable {
        #[source]
        source: std::io::Error,
    },

    #[error(transparent)]
    Io(#[from] std::io::Error),
}
