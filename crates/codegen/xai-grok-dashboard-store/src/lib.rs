//! Disabled dashboard-store stub (SQLite persistence stripped).

#![allow(dead_code)]
#![deny(clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

mod error;
mod store;
mod types;

pub const USER_VERSION: u32 = 1;

pub use error::{Result, StoreError};
pub use store::WorkspaceStore;
pub use types::{
    Grouping, InsertOutcome, LayoutApplyOutcome, LayoutGrouping, LayoutPatch, MAX_CWD_BYTES,
    MAX_ENUM_BYTES, MAX_MODEL_BYTES, MAX_SESSION_ID_BYTES, MAX_SUMMARY_BYTES, MAX_TITLE_BYTES,
    Member, MemberKey, MemberKind, MemberMetadata, MemberOrigin, NewMember, PinAssignment,
    RANK_GAP, RankAssignment, RekeyOutcome, RemoveOutcome, SchemaState, SessionId, UnknownGrouping,
    UnknownMemberKind, UnknownMemberOrigin, WORKSPACE_CAPACITY, WorkspaceSnapshot,
};

pub fn default_db_path(grok_home: &Path) -> PathBuf {
    grok_home.join("dashboard").join("workspace.db")
}
