//! Disabled fast-worktree stub (CoW cloning, BTRFS/OverlayFS, and SQLite metadata DB stripped).

#![allow(dead_code, unused_imports, unused_variables)]
#![deny(clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

mod grove_api;
mod metrics;
#[path = "nfs_off.rs"]
mod nfs;

pub use metrics::{
    DisposeMethod, grove_wt_create_count, grove_wt_create_last_duration_ns, record_grove_wt_create,
    record_grove_wt_dispose,
};
#[cfg(feature = "metadata")]
pub use nfs::candidate_data_dirs;
pub use nfs::{
    CAP_CANCEL_WORKTREE_CREATE, CAP_FORK_FROM_BACKING, CleanArtifactsReply, DetachReply,
    GroveHardFail, NfsAdopted, NfsCreateDecision, NfsStatusView, NfsWorktreeClient,
    NfsWorktreeOpts, SalvageReply, daemon_capability_class, dest_is_grove_projection,
    dest_is_known_unmounted, dest_is_mountpoint, dest_is_nfs_mount, dest_is_projected_mount,
    grove_hard_fail, source_is_linked_local_view, source_keeps_grove_create,
};

pub const ENOSPC_OS_MESSAGE: &str = "No space left on device";
pub const OUT_OF_DISK_CONTEXT: &str = "out of disk space";

pub const SKIP_SOURCE_IS_GROVE_MOUNT: &str = "source_is_grove_mount";
pub const STRATEGY_GROVE_FUSE: &str = "grove-fuse";
pub const STRATEGY_GROVE_NFS: &str = "grove-nfs";
pub const STRATEGY_GROVE_PROJFS: &str = "grove-projfs";
pub const STRATEGY_NFS: &str = "nfs";

pub(crate) mod worktree {
    pub use crate::{
        ArmSkip, GroveSkip, SKIP_SOURCE_IS_GROVE_MOUNT, STRATEGY_GROVE_FUSE, STRATEGY_GROVE_NFS,
        STRATEGY_GROVE_PROJFS, STRATEGY_NFS, WorktreeArm, is_grove_strategy, render_arm_skips,
    };
}

pub fn is_grove_strategy(strategy: &str) -> bool {
    matches!(
        strategy,
        STRATEGY_GROVE_FUSE | STRATEGY_GROVE_NFS | STRATEGY_GROVE_PROJFS
    )
}

pub fn render_arm_skips(_skips: &[ArmSkip]) -> String {
    String::new()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GroveSkip {
    #[cfg(target_os = "linux")]
    FuseUnavailable,
    #[cfg(target_os = "linux")]
    PrivateMountNamespace,
    #[cfg(windows)]
    ProjfsUnavailable,
    SourceIsGroveMount,
    PreserveOnLinkedView,
    MountTableInconclusive,
    PreserveOnInconclusiveLinkedView,
    JjSourceRepo,
    PreserveNonHeadRef,
    HeadUnreadableAfterAdopt,
    DaemonDeclined,
}

impl std::fmt::Display for GroveSkip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorktreeArm {
    GroveFuse,
    GroveNfs,
    GroveProjfs,
    Overlay,
    Btrfs,
}

impl WorktreeArm {
    #[must_use]
    pub fn is_grove(self) -> bool {
        matches!(self, Self::GroveFuse | Self::GroveNfs | Self::GroveProjfs)
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GroveFuse => STRATEGY_GROVE_FUSE,
            Self::GroveNfs => STRATEGY_GROVE_NFS,
            Self::GroveProjfs => STRATEGY_GROVE_PROJFS,
            Self::Overlay => "overlay",
            Self::Btrfs => "btrfs",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmSkip {
    pub arm: WorktreeArm,
    pub detail: String,
    pub grove_skip: Option<GroveSkip>,
}

impl ArmSkip {
    pub fn new(arm: WorktreeArm, detail: impl Into<String>) -> Self {
        Self {
            arm,
            detail: detail.into(),
            grove_skip: None,
        }
    }
}

impl std::fmt::Display for ArmSkip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.arm.as_str(), self.detail)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DelegateSnapshotResult {
    pub snapshot_path: PathBuf,
    pub worktree_path: PathBuf,
    pub bind_mounted: bool,
}

pub trait BtrfsDelegate: Send + Sync {
    fn create_snapshot(&self, source: &Path, dest: &Path) -> Result<DelegateSnapshotResult>;
    fn delete_snapshot(&self, worktree_path: &Path) -> Result<RemoveReport>;
    fn mount_overlay(&self, _lower: &Path, _upper: &Path, _work: &Path, _target: &Path) -> Result<()> {
        anyhow::bail!("worktree overlay is disabled in this lightweight build")
    }
    fn unmount_overlay(&self, _target: &Path) -> Result<()> {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkingTreeMode {
    #[default]
    PreserveWorkingTree,
    CleanTracked,
    CleanAll,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IgnoredFilesMode {
    #[default]
    None,
    Copy,
    CopyOnly {
        skip_patterns: Vec<String>,
    },
    Skip,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CreationMode {
    #[default]
    Linked,
    Standalone,
    GitCheckout,
}

impl CreationMode {
    pub fn as_db_str(&self) -> &'static str {
        match self {
            Self::Linked => "linked",
            Self::Standalone => "standalone",
            Self::GitCheckout => "git",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BtrfsMode {
    #[default]
    Disabled,
    Auto,
    Force,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DirtyFilesReport {
    pub modified_files: u64,
    pub untracked_files: u64,
    pub deleted_files: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CopyReport {
    pub files_copied: u64,
    pub dirs_created: u64,
    pub symlinks_copied: u64,
    pub files_skipped: u64,
    pub issues: Vec<String>,
    pub dirty_files: Option<DirtyFilesReport>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorktreeReport {
    pub worktree_path: PathBuf,
    pub commit: String,
    pub unignored_copy: CopyReport,
    pub ignored_copy: Option<CopyReport>,
    pub resolved_strategy: &'static str,
    pub strategy_metadata: Option<serde_json::Value>,
    pub skipped: Vec<ArmSkip>,
    pub daemon_capability_class: Option<&'static str>,
}

#[derive(Clone, Debug)]
pub struct RemoveReport {
    pub method: DisposeMethod,
    pub used_btrfs_delete: bool,
    pub unmounted_bind: bool,
    pub unmounted_overlay: bool,
}

impl Default for RemoveReport {
    fn default() -> Self {
        Self {
            method: DisposeMethod::Remove,
            used_btrfs_delete: false,
            unmounted_bind: false,
            unmounted_overlay: false,
        }
    }
}

impl RemoveReport {
    pub fn dispose_method(&self) -> DisposeMethod {
        self.method
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CleanupReport {
    pub removed: u64,
    pub failed: u64,
    pub errors: Vec<String>,
}

pub struct WorktreeBuilder {
    source: PathBuf,
    dest: PathBuf,
}

impl WorktreeBuilder {
    pub fn new(source: impl Into<PathBuf>, dest: impl Into<PathBuf>) -> Self {
        Self {
            source: source.into(),
            dest: dest.into(),
        }
    }
    pub fn cancellation_token(self, _token: CancellationToken) -> Self { self }
    pub fn git_ref(self, _git_ref: impl Into<String>) -> Self { self }
    pub fn parallelism(self, _parallelism: usize) -> Self { self }
    pub fn ignored_parallelism(self, _parallelism: usize) -> Self { self }
    pub fn channel_buffer(self, _channel_buffer: usize) -> Self { self }
    pub fn working_tree_mode(self, _mode: WorkingTreeMode) -> Self { self }
    pub fn ignored_files_mode(self, _mode: IgnoredFilesMode) -> Self { self }
    pub fn creation_mode(self, _mode: CreationMode) -> Self { self }
    pub fn worktree_kind(self, _kind: WorktreeKind) -> Self { self }
    pub fn session_id(self, _session_id: impl Into<String>) -> Self { self }
    pub fn worktree_id(self, _id: impl Into<String>) -> Self { self }
    pub fn metadata(self, _metadata: serde_json::Value) -> Self { self }
    pub fn registry_home(self, _registry_home: impl Into<PathBuf>) -> Self { self }
    pub fn standalone(self, _standalone: bool) -> Self { self }
    pub fn btrfs_mode(self, _mode: BtrfsMode) -> Self { self }
    pub fn btrfs_delegate(self, _delegate: Arc<dyn BtrfsDelegate>) -> Self { self }
    pub fn grove_worktree(self, _opts: NfsWorktreeOpts) -> Self { self }
    pub fn nfs_worktree(self, _opts: NfsWorktreeOpts) -> Self { self }

    pub fn create(self) -> Result<WorktreeReport> {
        anyhow::bail!("git worktree creation is disabled in this lightweight build")
    }

    pub fn copy_ignored_only(self) -> Result<CopyReport> {
        Ok(CopyReport::default())
    }
}

pub fn remove_worktree(_path: &Path) -> Result<RemoveReport> {
    Ok(RemoveReport::default())
}

pub fn remove_worktree_with_delegate(
    _path: &Path,
    _delegate: Option<Arc<dyn BtrfsDelegate>>,
) -> Result<RemoveReport> {
    Ok(RemoveReport::default())
}

pub fn remove_worktree_in(_grok_home: &Path, _path: &Path) -> Result<RemoveReport> {
    Ok(RemoveReport::default())
}

pub fn cleanup_worktrees_in(_dir: &Path) -> Result<CleanupReport> {
    Ok(CleanupReport::default())
}

pub fn cleanup_worktrees_in_with_delegate(
    _dir: &Path,
    _delegate: Option<&dyn BtrfsDelegate>,
) -> Result<CleanupReport> {
    Ok(CleanupReport::default())
}

#[cfg(target_os = "linux")]
pub fn cleanup_orphaned_btrfs_snapshots(_grok_home: &Path) -> Result<CleanupReport> {
    Ok(CleanupReport::default())
}

#[cfg(target_os = "linux")]
pub fn cleanup_orphaned_overlay_snapshots(_grok_home: &Path) -> Result<CleanupReport> {
    Ok(CleanupReport::default())
}

#[cfg(target_os = "linux")]
pub fn cleanup_snapshot_git_state(_path: &Path) -> Result<()> {
    Ok(())
}

pub mod btrfs {
    use std::path::Path;

    pub fn is_btrfs(_path: &Path) -> bool {
        false
    }
}

pub mod db {
    use std::path::{Path, PathBuf};
    use anyhow::Result;
    use serde::{Deserialize, Serialize};

    pub const META_KEY_LABEL: &str = "label";

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum WorktreeKind {
        Session,
        Ab,
        Pool,
        Fork,
        #[default]
        Manual,
        Subagent,
    }

    impl WorktreeKind {
        pub fn from_str_lossy(s: &str) -> Self {
            Self::from_str_exact(s).unwrap_or(Self::Manual)
        }

        pub fn from_str_exact(s: &str) -> Option<Self> {
            match s {
                "session" => Some(Self::Session),
                "ab" => Some(Self::Ab),
                "pool" => Some(Self::Pool),
                "fork" => Some(Self::Fork),
                "manual" => Some(Self::Manual),
                "subagent" => Some(Self::Subagent),
                _ => None,
            }
        }

        pub fn from_str_opt(s: &str) -> Option<Self> {
            Self::from_str_exact(s)
        }

        pub fn as_str(&self) -> &'static str {
            match self {
                Self::Session => "session",
                Self::Ab => "ab",
                Self::Pool => "pool",
                Self::Fork => "fork",
                Self::Manual => "manual",
                Self::Subagent => "subagent",
            }
        }
    }

    impl From<WorktreeKind> for &'static str {
        fn from(k: WorktreeKind) -> &'static str {
            k.as_str()
        }
    }

    impl AsRef<str> for WorktreeKind {
        fn as_ref(&self) -> &str {
            self.as_str()
        }
    }

    impl std::fmt::Display for WorktreeKind {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.as_str())
        }
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum WorktreeStatus {
        Alive,
        #[default]
        Dead,
    }

    impl WorktreeStatus {
        pub fn from_str_lossy(s: &str) -> Self {
            match s {
                "alive" => Self::Alive,
                _ => Self::Dead,
            }
        }

        pub fn as_str(&self) -> &'static str {
            match self {
                Self::Alive => "alive",
                Self::Dead => "dead",
            }
        }
    }

    impl AsRef<str> for WorktreeStatus {
        fn as_ref(&self) -> &str {
            self.as_str()
        }
    }

    impl std::fmt::Display for WorktreeStatus {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.as_str())
        }
    }

    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    pub struct WorktreeRecord {
        pub id: String,
        pub path: PathBuf,
        pub source_repo: PathBuf,
        pub repo_name: String,
        pub kind: WorktreeKind,
        pub creation_mode: String,
        pub git_ref: Option<String>,
        pub head_commit: Option<String>,
        pub session_id: Option<String>,
        pub creator_pid: Option<u32>,
        pub created_at: i64,
        pub last_accessed_at: Option<i64>,
        pub status: WorktreeStatus,
        pub metadata: Option<serde_json::Value>,
    }

    impl WorktreeRecord {
        pub fn label(&self) -> Option<&str> {
            self.metadata
                .as_ref()
                .and_then(|m| m.get(META_KEY_LABEL))
                .and_then(|v| v.as_str())
        }
    }

    #[derive(Clone, Debug, Default)]
    pub struct ListFilter {
        pub repo_name: Option<String>,
        pub source_repo: Option<PathBuf>,
        pub kind: Option<WorktreeKind>,
        pub status: Option<WorktreeStatus>,
        pub include_dead: bool,
    }

    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    pub struct DbStats {
        pub total_records: u64,
        pub alive_count: u64,
        pub dead_count: u64,
        pub db_file_bytes: u64,
    }

    #[derive(Debug, Default)]
    pub struct WorktreeDb;

    pub enum RegistryOpen {
        Opened { path: PathBuf, db: WorktreeDb },
        Absent { path: PathBuf },
        Busy { path: PathBuf, error: anyhow::Error },
        Failed { path: PathBuf, error: anyhow::Error },
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SqliteFailureKind {
        Busy,
        Corrupt,
        Other,
    }

    pub fn classify_sqlite_error(_error: &anyhow::Error) -> SqliteFailureKind {
        SqliteFailureKind::Other
    }

    pub fn now_epoch_secs() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }

    pub fn resolve_grok_home() -> Result<PathBuf> {
        if let Ok(v) = std::env::var("GROK_HOME")
            && !v.trim().is_empty()
        {
            return Ok(PathBuf::from(v));
        }
        Ok(xai_dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".grok"))
    }

    impl WorktreeDb {
        pub fn open(_grok_home: &Path) -> Result<Self> { Ok(Self) }
        pub fn open_at(_path: &Path) -> Result<Self> { Ok(Self) }
        pub fn open_default() -> Result<Self> { Ok(Self) }
        pub fn resolve_db_path(grok_home: &Path) -> PathBuf { grok_home.join("worktrees.db") }
        pub fn open_read_only(grok_home: &Path) -> RegistryOpen {
            RegistryOpen::Absent {
                path: Self::resolve_db_path(grok_home),
            }
        }
        pub fn open_in_memory() -> Result<Self> { Ok(Self) }
        pub fn register(&self, _record: &WorktreeRecord) -> Result<()> { Ok(()) }
        pub fn unregister(&self, _id: &str) -> Result<bool> { Ok(false) }
        pub fn unregister_by_path(&self, _path: &Path) -> Result<bool> { Ok(false) }
        pub fn mark_dead(&self, _id: &str) -> Result<bool> { Ok(false) }
        pub fn touch(&self, _id: &str) -> Result<bool> { Ok(false) }
        pub fn get_by_id(&self, _id: &str) -> Result<Option<WorktreeRecord>> { Ok(None) }
        pub fn get(&self, _id_or_path: &str) -> Result<Option<WorktreeRecord>> { Ok(None) }
        pub fn get_by_label(&self, _label: &str) -> Result<Option<WorktreeRecord>> { Ok(None) }
        pub fn list(&self, _filter: &ListFilter) -> Result<Vec<WorktreeRecord>> { Ok(Vec::new()) }
        pub fn stats(&self) -> Result<DbStats> { Ok(DbStats::default()) }
        pub fn sweep_dead(&self) -> Result<u64> { Ok(0) }
        pub fn get_meta(&self, _key: &str) -> Result<Option<String>> { Ok(None) }
        pub fn set_meta(&self, _key: &str, _value: &str) -> Result<()> { Ok(()) }
    }
}

pub use db::{
    DbStats, ListFilter, META_KEY_LABEL, RegistryOpen, SqliteFailureKind, WorktreeDb, WorktreeKind,
    WorktreeRecord, WorktreeStatus, classify_sqlite_error, now_epoch_secs, resolve_grok_home,
};

pub mod discovery {
    use std::path::{Path, PathBuf};
    use anyhow::Result;
    use serde::{Deserialize, Serialize};
    use crate::db::{WorktreeDb, WorktreeRecord};

    pub const WORKTREES_DIR: &str = "worktrees";
    pub const WORKTREE_POOL_DIR: &str = "worktree-pool";
    pub const WORKTREE_DEPTH: usize = 2;

    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    pub struct RebuildReport {
        pub discovered: u64,
        pub registered: u64,
        pub already_tracked: u64,
    }

    pub fn managed_worktree_roots(grok_home: &Path) -> [PathBuf; 2] {
        [
            grok_home.join(WORKTREES_DIR),
            grok_home.join(WORKTREE_POOL_DIR),
        ]
    }

    pub fn path_under_managed_worktree_roots(_path: &Path, _grok_home: &Path) -> bool {
        false
    }

    pub fn path_under_worktree_roots(_path: &Path, _roots: &[PathBuf]) -> bool {
        false
    }

    #[derive(Clone, Debug, Default)]
    pub struct DiscoveryReport {
        pub found: Vec<WorktreeRecord>,
    }

    pub fn discover_worktrees(_grok_home: &Path) -> DiscoveryReport {
        DiscoveryReport::default()
    }

    pub fn rebuild_worktree_db(_db: &WorktreeDb, _grok_home: &Path) -> Result<RebuildReport> {
        Ok(RebuildReport::default())
    }

    pub fn rebuild_worktree_db_with_grove_data(
        _db: &WorktreeDb,
        _grok_home: &Path,
        _grove_data_dirs: &[PathBuf],
    ) -> Result<RebuildReport> {
        Ok(RebuildReport::default())
    }
}

pub use discovery::{
    RebuildReport, WORKTREE_DEPTH, WORKTREE_POOL_DIR, WORKTREES_DIR, discover_worktrees,
    managed_worktree_roots, path_under_managed_worktree_roots, path_under_worktree_roots,
    rebuild_worktree_db, rebuild_worktree_db_with_grove_data,
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GcOptions {
    pub max_age_secs: Option<i64>,
    pub force: bool,
    pub dry_run: bool,
    #[serde(default, rename = "protect_paths")]
    pub keep_worktrees_containing: Vec<PathBuf>,
    #[serde(default)]
    pub max_age_by_kind: BTreeMap<WorktreeKind, Option<i64>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct KeptWorktree {
    pub path: String,
    pub reason: String,
}

#[must_use]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GcReport {
    pub dead_removed: u64,
    pub expired_removed: u64,
    pub skipped_alive: u64,
    #[serde(default)]
    pub never_expiring: u64,
    #[serde(default)]
    pub kept_unsafe: u64,
    #[serde(default)]
    pub kept_reasons: BTreeMap<String, u64>,
    #[serde(default)]
    pub kept: Vec<KeptWorktree>,
    #[serde(default)]
    pub no_repo_paths: u64,
    #[serde(default)]
    pub names_collected: u64,
    #[serde(default)]
    pub not_judged: u64,
    #[serde(default)]
    pub unnamed: u64,
    #[serde(default)]
    pub remove_failed: u64,
    #[serde(default)]
    pub errors: Vec<String>,
}

pub fn gc_worktrees(_db: &WorktreeDb, _opts: &GcOptions) -> Result<GcReport> {
    Ok(GcReport::default())
}

pub fn gc_worktrees_with_delegate(
    _db: &WorktreeDb,
    _opts: &GcOptions,
    _delegate: Option<&dyn BtrfsDelegate>,
) -> Result<GcReport> {
    Ok(GcReport::default())
}

pub const ENV_AUTO_GC: &str = "GROK_WORKTREE_AUTO_GC";
pub const ENV_AUTO_GC_MAX_AGE: &str = "GROK_WORKTREE_AUTO_GC_MAX_AGE";
pub const ENV_AUTO_GC_DRY_RUN: &str = "GROK_WORKTREE_AUTO_GC_DRY_RUN";
pub const ENV_AUTO_GC_REBUILD: &str = "GROK_WORKTREE_AUTO_GC_REBUILD";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktreeAutoGcLayer {
    pub enabled: Option<bool>,
    pub max_age_secs: Option<u64>,
    pub min_interval_secs: Option<u64>,
    pub dry_run: Option<bool>,
    pub include_orphan_snapshots: Option<bool>,
    pub max_age_by_kind: BTreeMap<WorktreeKind, Option<u64>>,
    pub include_rebuild: Option<bool>,
    pub rebuild_min_interval_secs: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedWorktreeAutoGc {
    pub enabled: bool,
    pub max_age_secs: i64,
    pub min_interval_secs: i64,
    pub dry_run: bool,
    pub include_orphan_snapshots: bool,
    pub max_age_by_kind: BTreeMap<WorktreeKind, Option<i64>>,
    pub include_rebuild: bool,
    pub rebuild_min_interval_secs: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutoGcOutcome {
    #[default]
    Disabled,
    Throttled,
    Ran,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AutoGcReport {
    pub outcome: AutoGcOutcome,
    pub gc: Option<GcReport>,
    pub overlay: Option<CleanupReport>,
    pub btrfs: Option<CleanupReport>,
    pub age_expiry_enabled: bool,
    pub stamped: bool,
    pub rebuild: Option<RebuildReport>,
    pub rebuild_stamped: bool,
    pub stale_registrations_cleaned: u64,
}

pub fn resolve_worktree_auto_gc_from_layers(
    _local: Option<&WorktreeAutoGcLayer>,
    _remote: Option<&WorktreeAutoGcLayer>,
) -> ResolvedWorktreeAutoGc {
    ResolvedWorktreeAutoGc::default()
}

pub fn maybe_auto_gc(
    _db: &WorktreeDb,
    _policy: &ResolvedWorktreeAutoGc,
) -> Result<AutoGcReport> {
    Ok(AutoGcReport::default())
}

pub fn run_auto_gc_pass(
    _db: &WorktreeDb,
    _policy: &ResolvedWorktreeAutoGc,
) -> Result<AutoGcReport> {
    Ok(AutoGcReport::default())
}

pub fn clear_auto_gc_env_for_test() {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeepReason {
    Dirty,
    HiddenFromStatus,
    IgnoredContent(String),
    EmbeddedRepo(String),
    Unpushed,
    OnlyCopy,
    NotInSnapshot(String),
    WorktreeLocalState(String),
    NoRepo,
    CheckFailed,
    GateTimedOut,
}

impl std::fmt::Display for KeepReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

#[derive(Debug)]
pub enum Reclaim {
    Now { named: usize },
    Keep(KeepReason),
    Unnamed(std::io::Error),
}

pub fn reclaimable_after_snapshot(
    _worktree: &Path,
    _surviving: Option<&Path>,
    _snapshot_ref: &str,
) -> Reclaim {
    Reclaim::Keep(KeepReason::NoRepo)
}

pub fn remove_stale_worktree_registration(_repo: &Path, _worktree: &Path) -> Result<bool> {
    Ok(false)
}

pub fn remove_stale_worktree_registrations_under(_repo: &Path, _root: &Path) -> usize {
    0
}

pub fn snapshot_worktree_to_ref(_worktree: &Path, _ref_name: &str, _message: &str) -> Result<String> {
    anyhow::bail!("git worktree snapshot is disabled in this lightweight build")
}

pub fn transfer_snapshot_to_repo(
    _worktree: &Path,
    _source_repo: &Path,
    _ref_name: &str,
) -> Result<()> {
    anyhow::bail!("git worktree snapshot transfer is disabled in this lightweight build")
}

pub fn rehydrate_worktree_from_ref(
    _dest: &Path,
    _source_repo: &Path,
    _snapshot_commit: &str,
    _session_id: Option<&str>,
) -> Result<WorktreeReport> {
    anyhow::bail!("git worktree rehydrate is disabled in this lightweight build")
}

pub fn local_salvage(_dest: &Path, _out: &Path) -> Result<SalvageReply> {
    anyhow::bail!("worktree salvage is disabled in this lightweight build")
}

pub fn local_clean_artifacts(_dest: &Path) -> Result<CleanArtifactsReply> {
    anyhow::bail!("worktree artifact cleanup is disabled in this lightweight build")
}

pub mod sync {
    use std::path::Path;
    use anyhow::Result;

    #[derive(Clone, Debug, Default)]
    pub struct SourceDirtyState;

    impl SourceDirtyState {
        pub fn is_empty(&self) -> bool {
            true
        }
    }

    pub fn collect_source_dirty_state(_source: &Path) -> Result<SourceDirtyState> {
        Ok(SourceDirtyState)
    }

    #[derive(Clone, Debug, Default)]
    pub struct SyncReport {
        pub head_moved: bool,
        pub dirty_files_copied: u64,
        pub files_deleted: u64,
        pub staged_entries: u64,
        pub clean_skipped: bool,
        pub dirty_skipped: bool,
    }

    pub struct WorktreeSync<'a> {
        pub source: &'a Path,
        pub worktree: &'a Path,
    }

    impl<'a> WorktreeSync<'a> {
        pub fn new(source: &'a Path, worktree: &'a Path) -> Self {
            Self { source, worktree }
        }

        pub fn sync(&self) -> Result<SyncReport> {
            anyhow::bail!("worktree sync is disabled in this lightweight build")
        }

        pub fn sync_from_precomputed(&self, _dirty: &SourceDirtyState) -> Result<SyncReport> {
            anyhow::bail!("worktree sync is disabled in this lightweight build")
        }
    }
}

pub use sync::{SourceDirtyState, SyncReport, WorktreeSync, collect_source_dirty_state};

pub fn count_tracked_files(_repo_path: &Path) -> Result<usize> {
    Ok(0)
}
