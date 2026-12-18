//! Git worktree operations: create, list, remove, apply.
//!
//! Lives in the workspace crate so the remote workspace-server can run these operations without pulling in the full shell.
//!
//! Session-aware operations (`resume_session_in_worktree`, `rehydrate_session_in_worktree`, `resolve_session_repo_wide`) stay in the shell.
//! Persistence, auth, and the session registry are client-side; those operations call into this module for the worktree and git parts.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex as TokioMutex;
use tokio_util::sync::CancellationToken;
use xai_fast_worktree::{BtrfsDelegate, IgnoredFilesMode, WorkingTreeMode, WorktreeBuilder};
use xai_grok_telemetry::events::{CloneCancellationDisposition, CloneOutcome, WorktreeLifecycle};
use xai_grok_telemetry::region;
use xai_grok_telemetry::region::Parent;

use crate::session::git::{
    GitFileChange, find_git_root_from_path,
    find_main_repo_root_from_path, git_cli,
};

mod create_root;
mod identity;
mod strategy;

pub use create_root::{
    git_or_grove_is_jj_async, git_or_grove_root, git_or_grove_root_async, grove_visible_git_root,
};
pub use identity::{WorktreeIdentity, worktree_identity_for_cwd, worktree_identity_in};

// Canonical in xai-grok-workspace-types; re-exported for existing paths.
pub use xai_grok_workspace_types::rpc::worktree::{
    ApplyMode, ApplyWorktreeRequest, ApplyWorktreeResponse, CopiedChangesSummary,
    CreateWorktreeFromWorktreeRequestWire, CreateWorktreeFromWorktreeResponse,
    CreateWorktreeRequest, CreateWorktreeResponse, DirtyStateSummary, FileConflict, GroveTransport,
    RemoveWorktreeRequest, RemoveWorktreeResponse, StrategyReport, WorktreeCopyMode, WorktreeType,
    transport_for_resolved,
};

const WORKTREE_LOG: &str = "xai_worktree";

pub(crate) async fn blocking_copy_on_write<F, T>(
    work: F,
) -> std::result::Result<T, tokio::task::JoinError>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let region = region!("worktree.copy_on_write", Parent::Inherit);
    let span = region.span().clone();
    tokio::task::spawn_blocking(move || span.in_scope(work)).await
}

/// True when `path` is on a grove FUSE mount.
/// Fast btrfs CoW cannot snapshot FUSE; callers must fall back to a plain git checkout ([`WorktreeType::Git`]).
/// `fusectl` is not a guest mount (never match `/^fuse/` blindly).
pub(crate) fn is_grove_fuse_mount(path: &Path) -> bool {
    let abs = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let Ok(text) = std::fs::read_to_string("/proc/self/mountinfo") else {
        return false;
    };
    longest_covering_fstype(&text, &abs).is_some_and(|fstype| {
        let f = fstype.to_ascii_lowercase();
        (f == "fuse" || f.starts_with("fuse.")) && f != "fusectl"
    })
}

/// Unescape the octal escapes the kernel writes in `/proc/self/mountinfo` fields: space=`\040`, tab=`\011`, newline=`\012`, backslash=`\134`.
/// Without this a mount point containing a space never matches a real path.
fn unescape_mountinfo_field(s: &str) -> String {
    if !s.contains('\\') {
        return s.to_string();
    }
    let bytes = s.as_bytes();
    // Accumulate raw bytes, not `as char`: that mis-maps bytes >= 0x80 to U+0080..U+00FF and splits multi-byte UTF-8
    // Copying verbatim and reassembling once keeps non-ASCII mount points intact for the longest-prefix compare
    let mut out: Vec<u8> = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        let Some(&b) = bytes.get(i) else { break };
        if b == b'\\'
            && i + 4 <= bytes.len()
            && bytes.get(i + 1).is_some_and(|c| c.is_ascii_digit())
            && bytes.get(i + 2).is_some_and(|c| c.is_ascii_digit())
            && bytes.get(i + 3).is_some_and(|c| c.is_ascii_digit())
            && let Some(octal) = s.get(i + 1..i + 4)
            && let Ok(code) = u8::from_str_radix(octal, 8)
        {
            out.push(code);
            i += 4;
            continue;
        }
        out.push(b);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn longest_covering_fstype<'a>(mountinfo: &'a str, path: &Path) -> Option<&'a str> {
    let path_s = path.to_string_lossy();
    let mut best_mp = String::new();
    let mut best_fs: Option<&'a str> = None;
    for line in mountinfo.lines() {
        // Tolerate malformed/blank rows: `continue` (not `?`) so a single bad line cannot abort the whole scan and drop an earlier valid cover
        let mut sides = line.splitn(2, " - ");
        let (Some(left), Some(right)) = (sides.next(), sides.next()) else {
            continue;
        };
        let Some(mp_raw) = left.split_whitespace().nth(4) else {
            continue;
        };
        let Some(fstype) = right.split_whitespace().next() else {
            continue;
        };
        // Mount points are octal-escaped in mountinfo; unescape before comparing.
        let mp = unescape_mountinfo_field(mp_raw);
        let covers = path_s == mp || path_s.starts_with(&format!("{mp}/")) || mp == "/";
        if covers && mp.len() >= best_mp.len() {
            best_mp = mp;
            best_fs = Some(fstype);
        }
    }
    best_fs
}

#[cfg(test)]
mod grove_fuse_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn mountinfo_prefers_longest_cover_and_skips_unrelated() {
        let info = "\
15 20 0:21 / / rw - ext4 /dev/sda1 rw\n\
25 15 0:47 / /sys/fs/fuse/connections rw - fusectl fusectl rw\n\
36 15 0:52 / /workspace/app rw - fuse.grove grove rw\n";
        assert_eq!(
            longest_covering_fstype(info, Path::new("/workspace/app/src")),
            Some("fuse.grove")
        );
        assert_eq!(
            longest_covering_fstype(info, Path::new("/home")),
            Some("ext4")
        );
    }

    #[test]
    fn mountinfo_unescapes_octal_mount_points() {
        // Mount point with a space is octal-escaped as `\040` in mountinfo.
        let info = "15 20 0:21 / / rw - ext4 /dev/sda1 rw\n\
             36 15 0:52 / /workspace/my\\040app rw - fuse.grove grove rw\n";
        assert_eq!(
            longest_covering_fstype(info, Path::new("/workspace/my app/src")),
            Some("fuse.grove")
        );
    }

    #[test]
    fn mountinfo_skips_malformed_rows_without_aborting() {
        // A blank line and a row with no " - " separator must not abort the scan and drop the valid grove cover that follows
        let info = "15 20 0:21 / / rw - ext4 /dev/sda1 rw\n\
             \n\
             this line has no separator and should be skipped\n\
             36 15 0:52 / /workspace/app rw - fuse.grove grove rw\n";
        assert_eq!(
            longest_covering_fstype(info, Path::new("/workspace/app/src")),
            Some("fuse.grove")
        );
    }

    #[test]
    fn unescape_mountinfo_field_handles_escapes_and_plain() {
        assert_eq!(unescape_mountinfo_field("/a/b"), "/a/b");
        assert_eq!(unescape_mountinfo_field("/a\\040b"), "/a b");
        assert_eq!(unescape_mountinfo_field("/a\\134b"), "/a\\b");
    }

    #[test]
    fn is_grove_fuse_mount_rejects_plain_paths() {
        assert!(!is_grove_fuse_mount(Path::new("/tmp/not-a-grove-path")));
    }

    #[test]
    fn grove_fuse_without_linked_status_forces_git() {
        // Mount detection is fstype-only. The rewrite itself is what forces Git
        let t = resolve_grove_fuse_creation_type_for(
            WorktreeType::Linked,
            false,
            &WorkingTreeMode::CleanAll,
            Path::new("/tmp/src"),
            "s",
        );
        assert_eq!(t.resolved, WorktreeType::Git);
        assert_eq!(
            t.reason,
            Some(xai_fast_worktree::SKIP_SOURCE_IS_GROVE_MOUNT),
            "the rewrite is the only account of why grove did not run"
        );
        let t = resolve_grove_fuse_creation_type(
            Path::new("/tmp/not-a-grove-path"),
            WorktreeType::Linked,
            true,
            &WorkingTreeMode::CleanAll,
            "s",
        );
        assert_eq!(t.resolved, WorktreeType::Linked);
        assert_eq!(
            t.reason, None,
            "a source that forced nothing explains nothing"
        );
    }

    #[test]
    fn grove_fuse_linked_preserve_keeps_linked_not_git() {
        let src = Path::new("/tmp/src");
        assert_eq!(
            resolve_grove_fuse_creation_type_for(
                WorktreeType::Linked,
                true,
                &WorkingTreeMode::PreserveWorkingTree,
                src,
                "s",
            )
            .resolved,
            WorktreeType::Linked
        );
        assert_eq!(
            resolve_grove_fuse_creation_type_for(
                WorktreeType::Linked,
                false,
                &WorkingTreeMode::PreserveWorkingTree,
                src,
                "s",
            )
            .resolved,
            WorktreeType::Git
        );
    }

    #[test]
    fn grove_fuse_forkable_preserve_keeps_linked_not_git() {
        let src = Path::new("/tmp/src");
        assert_eq!(
            resolve_grove_fuse_creation_type_for(
                WorktreeType::Linked,
                true,
                &WorkingTreeMode::PreserveWorkingTree,
                src,
                "s",
            )
            .resolved,
            WorktreeType::Linked
        );
        let t = resolve_grove_fuse_creation_type_for(
            WorktreeType::Standalone,
            true,
            &WorkingTreeMode::PreserveWorkingTree,
            src,
            "s",
        );
        assert_eq!(t.resolved, WorktreeType::Standalone);
        assert_eq!(t.reason, None);
        let git = resolve_grove_fuse_creation_type_for(
            WorktreeType::Git,
            true,
            &WorkingTreeMode::PreserveWorkingTree,
            src,
            "s",
        );
        assert_eq!(
            git.resolved,
            WorktreeType::Git,
            "GitCheckout still never enters the Grove arm"
        );
    }
}

pub(crate) fn enabled_grove_opts() -> xai_fast_worktree::NfsWorktreeOpts {
    xai_fast_worktree::NfsWorktreeOpts {
        enabled: true,
        ..xai_fast_worktree::NfsWorktreeOpts::default()
    }
}

/// A pre-dispatch decision about which arm may run, and why the source forced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CreationTypeRewrite {
    pub resolved: WorktreeType,
    /// Set only when the source overrode the caller: the arms never ran, so
    /// this is the only account of what happened.
    pub reason: Option<&'static str>,
}

impl CreationTypeRewrite {
    fn kept(requested: WorktreeType) -> Self {
        Self {
            resolved: requested,
            reason: None,
        }
    }
}

/// Keep GitCheckout for ordinary grove FUSE sources.
/// Linked local-codebase views and forkable Grove parents stay Linked/Standalone so CreateWorktree runs.
fn resolve_grove_fuse_creation_type(
    source: &Path,
    requested: WorktreeType,
    grove_enabled: bool,
    working_tree: &WorkingTreeMode,
    session_id: &str,
) -> CreationTypeRewrite {
    if !is_grove_fuse_mount(source) {
        return CreationTypeRewrite::kept(requested);
    }
    let keep_requested = grove_enabled
        && xai_fast_worktree::source_keeps_grove_create(&enabled_grove_opts(), source);
    resolve_grove_fuse_creation_type_for(
        requested,
        keep_requested,
        working_tree,
        source,
        session_id,
    )
}

fn resolve_grove_fuse_creation_type_for(
    requested: WorktreeType,
    keep_requested: bool,
    _working_tree: &WorkingTreeMode,
    source: &Path,
    session_id: &str,
) -> CreationTypeRewrite {
    if keep_requested {
        tracing::info!(
            target: WORKTREE_LOG,
            session_id,
            source = %source.display(),
            "grove source: using CreateWorktree"
        );
        return CreationTypeRewrite::kept(requested);
    }
    tracing::info!(
        target: WORKTREE_LOG,
        session_id,
        source = %source.display(),
        "grove FUSE source: disabling fast-worktree CoW, using git checkout"
    );
    CreationTypeRewrite {
        resolved: WorktreeType::Git,
        // Same condition the Grove arm reports when it does get to run, so the
        // two paths give the user the same account.
        reason: Some(xai_fast_worktree::SKIP_SOURCE_IS_GROVE_MOUNT),
    }
}

/// Map a [`WorktreeType`] to the fast-worktree crate's `CreationMode`.
pub(crate) fn to_creation_mode(t: WorktreeType) -> xai_fast_worktree::CreationMode {
    match t {
        WorktreeType::Linked => xai_fast_worktree::CreationMode::Linked,
        WorktreeType::Standalone => xai_fast_worktree::CreationMode::Standalone,
        WorktreeType::Git => xai_fast_worktree::CreationMode::GitCheckout,
    }
}

/// Process-global factory producing the btrfs delegate, if any. Binaries that never register a factory use direct btrfs and, failing that, fall through to the copy path.
type BtrfsDelegateFactory = Box<dyn Fn() -> Option<Arc<dyn BtrfsDelegate>> + Send + Sync>;

static BTRFS_DELEGATE_FACTORY: OnceLock<BtrfsDelegateFactory> = OnceLock::new();

/// Register the process-global btrfs delegate factory. Call once at startup, before any worktree operation. Subsequent calls are ignored (first registration wins) with a warning.
pub fn set_btrfs_delegate_factory(factory: BtrfsDelegateFactory) {
    if BTRFS_DELEGATE_FACTORY.set(factory).is_err() {
        tracing::warn!("btrfs delegate factory already registered; ignoring");
    }
}

/// Build an `Arc<dyn BtrfsDelegate>` from the registered factory. Returns `Some` on rootless hosts (no `CAP_SYS_ADMIN`) when a factory is registered, `None` otherwise.
pub fn btrfs_delegate_from_env() -> Option<Arc<dyn BtrfsDelegate>> {
    BTRFS_DELEGATE_FACTORY.get().and_then(|f| f())
}

// Best-effort dedup of duplicate async spawns within one process
// NOT a cross-process lock: in proxy mode `prepare` (hub) and creation (shell) are different processes, so correctness does not depend on it
static WORKTREE_IN_PROGRESS: OnceLock<TokioMutex<HashSet<String>>> = OnceLock::new();

fn worktree_registry() -> &'static TokioMutex<HashSet<String>> {
    WORKTREE_IN_PROGRESS.get_or_init(|| TokioMutex::new(HashSet::new()))
}

pub async fn is_worktree_in_progress(session_id: &str) -> bool {
    worktree_registry().lock().await.contains(session_id)
}

/// Atomically claim `session_id` for an in-flight creation. `prepare_*` deliberately only *reads* the marker: a marker set in prepare would never clear in proxy mode, wedging retries.
/// A `prepare` race can therefore spawn two async creators for one session; doing contains and insert under one lock here lets the loser bail.
pub async fn claim_worktree_in_progress(session_id: &str) -> bool {
    worktree_registry()
        .lock()
        .await
        .insert(session_id.to_string())
}

pub async fn mark_worktree_complete(session_id: &str) {
    worktree_registry().lock().await.remove(session_id);
}

/// Leaves some cores free for foreground work.
pub const DEFAULT_BG_PARALLELISM: usize = 2;

struct BackgroundCopyTask {
    cancellation_token: CancellationToken,
}

/// Tracks active background copy tasks so they can be cancelled when a worktree is removed.
#[derive(Default, Clone)]
pub struct BackgroundCopyContext {
    tasks: Arc<Mutex<HashMap<String, BackgroundCopyTask>>>,
}

impl BackgroundCopyContext {
    pub fn new() -> Self {
        Self {
            tasks: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn register(&self, worktree_path: String, cancellation_token: CancellationToken) {
        self.tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(worktree_path, BackgroundCopyTask { cancellation_token });
    }

    fn unregister(&self, worktree_path: &str) {
        self.tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(worktree_path);
    }

    /// Returns true if a task was cancelled, false if none was running.
    pub fn cancel(&self, worktree_path: &str) -> bool {
        let task = self
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(worktree_path);

        if let Some(task) = task {
            // Cancel triggers both the tokio::select! branch and the sync copy engine's is_cancelled() check
            task.cancellation_token.cancel();
            true
        } else {
            false
        }
    }
}

/// RAII guard that registers a background copy task on creation and unregisters on drop, even when the task panics or exits early.
pub struct BackgroundCopyGuard {
    worktree_path: String,
    context: BackgroundCopyContext,
}

impl BackgroundCopyGuard {
    pub fn new(
        context: BackgroundCopyContext,
        worktree_path: String,
        cancellation_token: CancellationToken,
    ) -> Self {
        context.register(worktree_path.clone(), cancellation_token);
        Self {
            worktree_path,
            context,
        }
    }
}

impl Drop for BackgroundCopyGuard {
    fn drop(&mut self) {
        self.context.unregister(&self.worktree_path);
    }
}

pub async fn run_background_ignored_copy<N: WorktreeNotificationSender>(
    context: BackgroundCopyContext,
    session_id: String,
    source_path: String,
    worktree_path: String,
    skip_patterns: Vec<String>,
    notifier: N,
) {
    let cancellation_token = CancellationToken::new();

    notifier
        .send_worktree_status(WorktreeStatus::CopyingIgnored {
            session_id: session_id.clone(),
            worktree_path: worktree_path.clone(),
            message: "Copying ignored files in background...".to_string(),
        })
        .await;

    let token_for_copy = cancellation_token.clone();
    let source = source_path.clone();
    let dest = worktree_path.clone();
    let patterns = skip_patterns.clone();

    // Run the copy in a blocking task (copy_ignored_only does blocking I/O)
    let copy_handle = tokio::task::spawn_blocking(move || {
        // The token's is_cancelled() is polled by the sync copy engine.
        let builder = WorktreeBuilder::new(&source, &dest)
            .ignored_files_mode(IgnoredFilesMode::CopyOnly {
                skip_patterns: patterns,
            })
            .parallelism(DEFAULT_BG_PARALLELISM)
            .cancellation_token(token_for_copy.clone());

        let result = builder.copy_ignored_only();

        (result, token_for_copy.is_cancelled())
    });

    // Get abort handle before moving copy_handle into select!
    let abort_handle = copy_handle.abort_handle();

    let copy_result = {
        let _guard =
            BackgroundCopyGuard::new(context, worktree_path.clone(), cancellation_token.clone());

        tokio::select! {
            biased;

            // Biased: cancellation wins immediately; the sync copy engine also sees it via is_cancelled().
            _ = cancellation_token.cancelled() => {
                abort_handle.abort();
                None
            }

            result = copy_handle => Some(result)
        }
    };

    match copy_result {
        Some(Ok((Ok(report), was_cancelled))) => {
            if was_cancelled {
                notifier
                    .send_worktree_status(WorktreeStatus::IgnoredCopyError {
                        session_id,
                        worktree_path,
                        message: "Background copy was cancelled".to_string(),
                        cancelled: true,
                    })
                    .await;
            } else {
                notifier
                    .send_worktree_status(WorktreeStatus::IgnoredCopyComplete {
                        session_id,
                        worktree_path,
                        files_copied: report.files_copied,
                        dirs_created: report.dirs_created,
                    })
                    .await;
            }
        }
        Some(Ok((Err(e), _))) => {
            notifier
                .send_worktree_status(WorktreeStatus::IgnoredCopyError {
                    session_id,
                    worktree_path,
                    message: format!("Background copy failed: {}", e),
                    cancelled: false,
                })
                .await;
        }
        Some(Err(e)) => {
            let cancelled = e.is_cancelled();
            notifier
                .send_worktree_status(WorktreeStatus::IgnoredCopyError {
                    session_id,
                    worktree_path,
                    message: if cancelled {
                        "Background copy was cancelled".to_string()
                    } else {
                        format!("Background copy task failed: {}", e)
                    },
                    cancelled,
                })
                .await;
        }
        None => {
            notifier
                .send_worktree_status(WorktreeStatus::IgnoredCopyError {
                    session_id,
                    worktree_path,
                    message: "Background copy was cancelled".to_string(),
                    cancelled: true,
                })
                .await;
        }
    }
}

fn default_copy_mode() -> WorktreeCopyMode {
    WorktreeCopyMode::Dirty
}

pub struct PrepareWorktreeResult {
    pub response: Result<CreateWorktreeResponse>,
    pub spawn_task: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status")]
pub enum WorktreeStatus {
    // === EXISTING VARIANTS (unchanged for backward compatibility) ===
    #[serde(rename = "progress")]
    Progress {
        #[serde(rename = "sessionId")]
        session_id: String,
        message: String,
    },
    #[serde(rename = "created")]
    Created {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "worktreePath")]
        worktree_path: String,
        commit: String,
        /// Working directory root of the source repo/worktree (via `workdir()`).
        /// Clients strip this prefix from `source_path` to compute the subdirectory offset inside the new worktree.
        #[serde(rename = "sourceGitRoot", skip_serializing_if = "Option::is_none")]
        source_git_root: Option<String>,
        /// Only present when dirty copying is used.
        #[serde(rename = "copiedChanges", skip_serializing_if = "Option::is_none")]
        copied_changes: Option<CopiedChangesSummary>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        strategy: Option<StrategyReport>,
    },
    #[serde(rename = "error")]
    Error {
        #[serde(rename = "sessionId")]
        session_id: String,
        message: String,
    },

    // === NEW VARIANTS (additive; old clients ignore unknown status values) ===
    #[serde(rename = "analyzing")]
    Analyzing {
        #[serde(rename = "sessionId")]
        session_id: String,
        message: String,
    },

    #[serde(rename = "sourceInfo")]
    SourceInfo {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "sourceCommit")]
        source_commit: String,
        #[serde(rename = "sourceBranch")]
        source_branch: Option<String>,
        #[serde(rename = "dirtyState")]
        dirty_state: DirtyStateSummary,
    },

    #[serde(rename = "copyingChanges")]
    CopyingChanges {
        #[serde(rename = "sessionId")]
        session_id: String,
        /// Phase: "staged", "modified", "untracked", "deletions"
        phase: String,
        current: u32,
        total: u32,
        #[serde(rename = "currentFile")]
        current_file: Option<String>,
    },

    #[serde(rename = "copyingIgnored")]
    CopyingIgnored {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "worktreePath")]
        worktree_path: String,
        message: String,
    },

    #[serde(rename = "ignoredCopyComplete")]
    IgnoredCopyComplete {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "worktreePath")]
        worktree_path: String,
        #[serde(rename = "filesCopied")]
        files_copied: u64,
        #[serde(rename = "dirsCreated")]
        dirs_created: u64,
    },

    #[serde(rename = "ignoredCopyError")]
    IgnoredCopyError {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "worktreePath")]
        worktree_path: String,
        message: String,
        cancelled: bool,
    },

    /// Worktree creation was cancelled via the cancellation token.
    /// The partial worktree (if any) has been cleaned up.
    #[serde(rename = "cancelled")]
    Cancelled {
        #[serde(rename = "sessionId")]
        session_id: String,
    },
}

#[async_trait::async_trait]
pub trait WorktreeNotificationSender {
    async fn send_worktree_status(&self, progress: WorktreeStatus);
}

pub const MAX_LABEL_LEN: usize = 64;
pub const MAX_COLLISION_SUFFIX: u32 = 100;

pub use xai_fast_worktree::META_KEY_LABEL;
/// Unlike META_KEY_LABEL, nothing below this crate reads this key from the worktree record.
pub const META_KEY_USER_PROVIDED: &str = "user_provided";

/// Sanitize a user-provided label into a filesystem-safe directory name. Lowercases, maps spaces and underscores to hyphens, and strips every other character that is not alphanumeric or a hyphen.
pub fn sanitize_label(name: &str) -> String {
    let lower = name.to_lowercase();
    let mut out = String::with_capacity(lower.len());
    for ch in lower.chars() {
        match ch {
            ' ' | '_' => out.push('-'),
            c if c.is_ascii_alphanumeric() || c == '-' => out.push(c),
            _ => {}
        }
    }
    let collapsed = collapse_hyphens(&out);
    let trimmed = collapsed.trim_matches('-');
    if trimmed.is_empty() {
        return String::new();
    }
    truncate_label(trimmed)
}

pub fn collapse_hyphens(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_hyphen = false;
    for ch in s.chars() {
        if ch == '-' {
            if !prev_hyphen {
                out.push('-');
            }
            prev_hyphen = true;
        } else {
            out.push(ch);
            prev_hyphen = false;
        }
    }
    out
}

pub fn truncate_label(s: &str) -> String {
    if s.len() <= MAX_LABEL_LEN {
        return s.to_owned();
    }
    let end = s.floor_char_boundary(MAX_LABEL_LEN);
    let Some(truncated) = s.get(..end) else {
        return s.to_owned();
    };
    truncated.trim_end_matches('-').to_owned()
}

/// Generate an automatic label: `YYYY-MM-DD-<uuid_prefix>`.
pub fn auto_label() -> String {
    let date = chrono::Local::now().format("%Y-%m-%d");
    let uuid_hex = uuid::Uuid::new_v4().simple().to_string();
    let Some(short) = uuid_hex.get(..8) else {
        return format!("{date}");
    };
    format!("{date}-{short}")
}

pub fn derive_worktree_label(user_input: Option<&str>) -> String {
    match user_input {
        Some(name) if !name.trim().is_empty() => {
            let sanitized = sanitize_label(name);
            if sanitized.is_empty() {
                auto_label()
            } else {
                sanitized
            }
        }
        _ => auto_label(),
    }
}

/// Derive a collision-resistant repository slug from the git root path. Uses the last 2 path components (skipping home-directory boilerplate and dot-prefixed segments) joined by `-`.
/// Falls back to `"repo"` when no suitable components exist.
pub fn repo_slug(git_root: &Path) -> String {
    let components: Vec<&str> = git_root
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .filter(|s| !s.is_empty() && *s != "home" && *s != "Users" && !s.starts_with('.'))
        .collect();
    if components.is_empty() {
        return "repo".to_owned();
    }
    let take = 2.min(components.len());
    let Some(tail) = components.get(components.len() - take..) else {
        return "repo".to_owned();
    };
    let raw = tail.join("-");
    let slug = sanitize_label(&raw);
    if slug.is_empty() {
        "repo".to_owned()
    } else {
        slug
    }
}

/// Resolve a worktree directory name, appending a numeric suffix on collision.
///
/// Checks whether `base_dir/label` already exists on disk; if so, tries `label-2`, `label-3`, ... up to [`MAX_COLLISION_SUFFIX`].
pub fn resolve_label_collision(base_dir: &Path, label: &str) -> String {
    let candidate = base_dir.join(label);
    if !candidate.exists() {
        return label.to_owned();
    }
    for i in 2..=MAX_COLLISION_SUFFIX {
        let suffixed = format!("{label}-{i}");
        if !base_dir.join(&suffixed).exists() {
            return suffixed;
        }
    }
    auto_label()
}

/// Grok home for worktree paths: the same resolver as `worktrees.db`, with a `temp_dir()/.grok` last resort.
/// This is not grok-config's cwd-relative `.grok`: worktree paths need an absolute, always-writable anchor that does not move with the process cwd.
fn grok_home() -> std::path::PathBuf {
    xai_fast_worktree::resolve_grok_home().unwrap_or_else(|_| std::env::temp_dir().join(".grok"))
}

/// Returns `~/.grok/worktrees/<repo_slug>` for the given git root.
pub fn worktree_base_dir(git_root: &Path) -> std::path::PathBuf {
    worktree_base_dir_in(&grok_home(), git_root)
}

/// [`worktree_base_dir`] under an explicit grok home.
pub fn worktree_base_dir_in(grok_home: &Path, git_root: &Path) -> std::path::PathBuf {
    let slug = repo_slug(git_root);
    grok_home.join("worktrees").join(slug)
}

/// Resolves the worktree base directory (`~/.grok/worktrees/<repo_name>`) for a given source path, correctly handling grok-managed worktrees.
/// When `source_path` is already under `~/.grok/worktrees/<repo>/...`, the repo name is derived from the directory structure directly.
/// This avoids `find_main_repo_root_from_path`, which misidentifies standalone worktrees as the main repo root.
pub fn worktree_base_dir_for_source(source_path: &Path) -> Result<std::path::PathBuf> {
    worktree_base_dir_for_source_in(&grok_home(), source_path)
}

/// [`worktree_base_dir_for_source`] under an explicit grok home.
pub fn worktree_base_dir_for_source_in(
    grok_home: &Path,
    source_path: &Path,
) -> Result<std::path::PathBuf> {
    let worktrees_dir = grok_home.join("worktrees");

    if let Ok(suffix) = source_path.strip_prefix(&worktrees_dir) {
        if let Some(component) = suffix.components().next() {
            Ok(worktrees_dir.join(component))
        } else {
            Ok(worktrees_dir.join("repo"))
        }
    } else {
        let git_root = find_main_repo_root_from_path(source_path)?;
        Ok(worktree_base_dir_in(grok_home, &git_root))
    }
}

/// Dest is already pinned; do not use launch cwd as `source_git_root` on a Grove parent.
/// `resolved_source_git_root` is `serde(skip)`, so a wire pin still falls back to discover.
pub(crate) fn source_git_root_for_pinned_dest(
    source: &Path,
    grove_enabled: bool,
    pinned: Option<String>,
) -> Option<String> {
    if pinned.is_some() {
        return pinned;
    }
    git_or_grove_root(source, grove_enabled).map(|p| p.to_string_lossy().into_owned())
}

fn resolve_worktree_path(grok_home: &Path, req: &CreateWorktreeRequest, git_root: &Path) -> String {
    if let Some(ref path) = req.worktree_path {
        return path.clone();
    }

    let base = worktree_base_dir_in(grok_home, git_root);
    let label = derive_worktree_label(req.label.as_deref());
    let dir_name = resolve_label_collision(&base, &label);
    base.join(dir_name).to_string_lossy().to_string()
}

/// Build the label metadata JSON to persist in the worktree DB record.
pub fn build_label_metadata(label: &str, user_provided: bool) -> serde_json::Value {
    serde_json::json!({
        (META_KEY_LABEL): label,
        (META_KEY_USER_PROVIDED): user_provided,
    })
}

/// Extract the label from the resolved worktree path (last path component).
pub fn label_from_path(worktree_path: &str) -> String {
    Path::new(worktree_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Walk up from `cwd` (staying within `~/.grok/worktrees/`) to its registered worktree record. Shared resolver for [`lookup_worktree_label`] and [`touch_worktree_for_cwd`].
/// Returns the open DB alongside the record so callers can issue follow-up queries.
fn worktree_record_for_cwd(cwd: &str) -> Option<(WorktreeDb, WorktreeRecord)> {
    worktree_record_for_cwd_in(&grok_home(), cwd)
}

/// [`worktree_record_for_cwd`] against the `worktrees.db` and worktree root under an explicit grok home.
fn worktree_record_for_cwd_in(grok_home: &Path, cwd: &str) -> Option<(WorktreeDb, WorktreeRecord)> {
    let worktrees_dir = grok_home.join("worktrees");
    let mut path = Path::new(cwd);
    if !path.starts_with(&worktrees_dir) {
        return None;
    }
    let db = match WorktreeDb::open(grok_home) {
        Ok(db) => db,
        Err(e) => {
            // Loud like register_worktree: a broken DB silently disables both label lookup and gc liveness touches
            tracing::warn!(error = %e, "failed to open worktree DB for cwd lookup");
            return None;
        }
    };
    while path.starts_with(&worktrees_dir) && path != worktrees_dir {
        if let Ok(Some(record)) = db.get(&path.to_string_lossy()) {
            return Some((db, record));
        }
        path = path.parent()?;
    }
    None
}

/// The recorded source repo of the grok-managed worktree containing `cwd`, if any. Thin wrapper over [`worktree_record_for_cwd`] that drops the DB handle; returns `None` (without DB I/O) for paths outside `~/.grok/worktrees/`.
pub(crate) fn source_repo_for_cwd(cwd: &str) -> Option<std::path::PathBuf> {
    worktree_record_for_cwd(cwd).map(|(_db, rec)| rec.source_repo)
}

/// Look up the worktree label for a cwd by querying the worktree DB. Resolves the containing worktree via [`worktree_record_for_cwd`], then extracts the `"label"` key from its metadata.
/// Returns `None` for non-worktree paths or when the DB is unavailable.
pub fn lookup_worktree_label(cwd: &str) -> Option<String> {
    let (_db, record) = worktree_record_for_cwd(cwd)?;
    record.label().map(String::from)
}

/// Record activity on the worktree containing `cwd` (best-effort, infallible). Updates `last_accessed_at` in the worktree DB so `gc` expires worktrees by last use rather than creation time.
pub fn touch_worktree_for_cwd(cwd: &str) {
    touch_worktree_for_cwd_in(&grok_home(), cwd);
}

/// [`touch_worktree_for_cwd`] under an explicit grok home.
pub fn touch_worktree_for_cwd_in(grok_home: &Path, cwd: &str) {
    if let Some((db, record)) = worktree_record_for_cwd_in(grok_home, cwd)
        && let Err(e) = db.touch(&record.id)
    {
        // A failing touch silently degrades expiry back to created_at; leave log evidence without bothering callers
        tracing::debug!(error = %e, id = %record.id, "worktree touch failed");
    }
}

pub async fn prepare_worktree_creation(req: &CreateWorktreeRequest) -> PrepareWorktreeResult {
    let source_path = Path::new(&req.source_path);
    let grove_requested = req.grove_worktree.unwrap_or(false);
    let layout = match create_root::resolve_create_source_layout(source_path, grove_requested).await
    {
        Ok(layout) => layout,
        Err(e) => {
            strategy::emit_failed_without_report(
                WorktreeLifecycle::Create,
                grove_requested,
                req.grove_gate_source.as_deref(),
                req.worktree_type.unwrap_or(WorktreeType::Linked),
            );
            return PrepareWorktreeResult {
                response: Err(anyhow::anyhow!("Invalid source path: {e}")),
                spawn_task: false,
            };
        }
    };

    let worktree_path = resolve_worktree_path(&grok_home(), req, &layout.git_root);
    let source_git_root = layout.source_git_root.clone();

    if is_worktree_in_progress(&req.session_id).await {
        return PrepareWorktreeResult {
            response: Ok(CreateWorktreeResponse::Creating {
                session_id: req.session_id.clone(),
                worktree_path: worktree_path.clone(),
                source_git_root,
            }),
            spawn_task: false,
        };
    }

    if tokio::fs::metadata(&worktree_path).await.is_ok() {
        let commit = git_cli(Path::new(&worktree_path), &["rev-parse", "HEAD"])
            .await
            .unwrap_or_default();
        return PrepareWorktreeResult {
            response: Ok(CreateWorktreeResponse::Exists {
                session_id: req.session_id.clone(),
                worktree_path,
                commit,
                source_git_root,
            }),
            spawn_task: false,
        };
    }

    if !layout.skipped_libgit2
        && git_cli(source_path, &["rev-parse", "--git-dir"])
            .await
            .is_err()
    {
        strategy::emit_failed_without_report(
            WorktreeLifecycle::Create,
            grove_requested,
            req.grove_gate_source.as_deref(),
            req.worktree_type.unwrap_or(WorktreeType::Linked),
        );
        return PrepareWorktreeResult {
            response: Err(anyhow::anyhow!("Not a git repository or worktree")),
            spawn_task: false,
        };
    }

    // Don't set the marker here: in proxy mode the shell never spawns `create_worktree_async`, so a marker set here would never clear
    // A stuck marker wedges every retry in `Creating`
    // The async entrypoint owns it; `prepare` only reads it
    PrepareWorktreeResult {
        response: Ok(CreateWorktreeResponse::Creating {
            session_id: req.session_id.clone(),
            worktree_path,
            source_git_root,
        }),
        spawn_task: true,
    }
}

pub async fn create_worktree_async<N: WorktreeNotificationSender + Clone + 'static>(
    req: CreateWorktreeRequest,
    notifier: N,
    copy_context: BackgroundCopyContext,
) {
    let session_id = req.session_id.clone();
    // A `prepare` race can spawn two creators for one session (prepare only reads the marker)
    // The loser bails before any work and must not clear the winner's marker
    // The winner's terminal status is keyed by session_id, so a silent return yields exactly one creation and one client notification
    if !claim_worktree_in_progress(&session_id).await {
        return;
    }
    let result = create_worktree_streaming(&req, &notifier).await;
    mark_worktree_complete(&session_id).await;

    let should_copy_ignored_in_background =
        req.copy_ignored_in_background && matches!(&result, WorktreeStatus::Created { .. });

    // send_worktree_status consumes `result`, so copy worktree_path out first
    let worktree_path = if let WorktreeStatus::Created { worktree_path, .. } = &result {
        Some(worktree_path.clone())
    } else {
        None
    };

    notifier.send_worktree_status(result).await;

    // spawn_local because the notifier uses non-Send futures internally.
    if should_copy_ignored_in_background && let Some(worktree_path) = worktree_path {
        let notifier = notifier.clone();
        tokio::task::spawn_local(async move {
            run_background_ignored_copy(
                copy_context,
                session_id,
                req.source_path,
                worktree_path,
                req.ignored_skip_patterns,
                notifier,
            )
            .await;
        });
    }
}

pub async fn create_worktree_streaming<N: WorktreeNotificationSender>(
    req: &CreateWorktreeRequest,
    notifier: &N,
) -> WorktreeStatus {
    create_worktree_streaming_in(&grok_home(), req, notifier).await
}

/// [`create_worktree_streaming`] with the default worktree base and the
/// `worktrees.db` registration under an explicit grok home.
pub async fn create_worktree_streaming_in<N: WorktreeNotificationSender>(
    grok_home: &Path,
    req: &CreateWorktreeRequest,
    notifier: &N,
) -> WorktreeStatus {
    let start = std::time::Instant::now();
    let source_path = Path::new(&req.source_path);
    let session_id = req.session_id.clone();
    let grove_enabled = req.grove_worktree.unwrap_or(false);
    let (worktree_path_str, source_git_root) = if let Some(pinned) = &req.worktree_path {
        let source_buf = source_path.to_path_buf();
        let resolved = req.resolved_source_git_root.clone();
        let source_git_root = blocking_copy_on_write(move || {
            source_git_root_for_pinned_dest(&source_buf, grove_enabled, resolved)
        })
        .await
        .ok()
        .flatten();
        (pinned.clone(), source_git_root)
    } else {
        match create_root::resolve_create_source_layout(source_path, grove_enabled).await {
            Ok(layout) => (
                resolve_worktree_path(grok_home, req, &layout.git_root),
                layout.source_git_root,
            ),
            Err(e) => {
                tracing::warn!(
                    target: WORKTREE_LOG,
                    session_id = %session_id,
                    source = %req.source_path,
                    error = %e,
                    "CREATE_ERROR: invalid source path"
                );
                let requested_type = req.worktree_type.unwrap_or(WorktreeType::Linked);
                strategy::emit_worktree_ended(strategy::WorktreeEndedEmit {
                    lifecycle: WorktreeLifecycle::Create,
                    outcome: CloneOutcome::Failed,
                    duration_ms: start.elapsed().as_millis() as u64,
                    grove_enabled,
                    grove_gate_source: req.grove_gate_source.as_deref(),
                    requested_type,
                    rewrite_reason: None,
                    worktree: None,
                    cancellation_disposition: None,
                    builder_failure: None,
                });
                return WorktreeStatus::Error {
                    session_id,
                    message: format!("Invalid source path: {e}"),
                };
            }
        }
    };

    tracing::info!(
        target: WORKTREE_LOG,
        session_id = %session_id,
        source = %req.source_path,
        dest = %worktree_path_str,
        copy_mode = ?req.copy_mode,
        worktree_type = ?req.worktree_type,
        git_ref = req.git_ref.as_deref().unwrap_or("HEAD"),
        "CREATE_START: creating worktree via WorktreeBuilder"
    );

    notifier
        .send_worktree_status(WorktreeStatus::Progress {
            session_id: session_id.clone(),
            message: strategy::creating_progress(grove_enabled).to_string(),
        })
        .await;

    let working_tree_mode = match req.copy_mode {
        WorktreeCopyMode::Dirty => WorkingTreeMode::PreserveWorkingTree,
        WorktreeCopyMode::Clean => WorkingTreeMode::CleanAll,
    };

    // WorktreeBuilder::create() is blocking, so run it on spawn_blocking.
    let source_path = req.source_path.clone();
    let dest_path = worktree_path_str.clone();
    let git_ref = req.git_ref.clone();
    // Determine worktree type; Standalone mode requires the source's .git to be a directory
    // A linked worktree has a `.git` *file* pointing to the main repo; a real repo has a `.git` *directory*.
    let requested_type = req.worktree_type.unwrap_or(WorktreeType::Linked);
    // Status RPC must not run on the async runtime. The rewrite decides
    // before dispatch, so the arms never run and never record a skip.
    let source_for_rewrite = req.source_path.clone();
    let sid_for_rewrite = session_id.clone();
    let rewrite = match blocking_copy_on_write(move || {
        resolve_grove_fuse_creation_type(
            Path::new(&source_for_rewrite),
            requested_type,
            grove_enabled,
            &working_tree_mode,
            sid_for_rewrite.as_str(),
        )
    })
    .await
    {
        Ok(r) => r,
        Err(e) => {
            return WorktreeStatus::Error {
                session_id,
                message: format!("Worktree creation failed: {e}"),
            };
        }
    };
    let effective_type = rewrite.resolved;
    let git_dir_is_directory = std::path::Path::new(&req.source_path).join(".git").is_dir();
    let creation_mode = if effective_type == WorktreeType::Standalone {
        if git_dir_is_directory {
            WorktreeType::Standalone
        } else {
            tracing::warn!(
                target: WORKTREE_LOG,
                session_id = %session_id,
                source = %req.source_path,
                requested_type = ?requested_type,
                git_dir_is_directory,
                "WORKTREE_MODE_FALLBACK: standalone requested from linked worktree source; falling back to linked"
            );
            tracing::warn!(
                "Standalone mode requested but source has a .git file (linked worktree), \
                 falling back to Linked mode"
            );
            WorktreeType::Linked
        }
    } else {
        effective_type
    };
    tracing::info!(
        target: WORKTREE_LOG,
        session_id = %session_id,
        source = %req.source_path,
        requested_type = ?requested_type,
        effective_type = ?effective_type,
        final_creation_mode = ?creation_mode,
        git_dir_is_directory,
        git_ref = req.git_ref.as_deref().unwrap_or("HEAD"),
        "WORKTREE_MODE_RESOLVED: create worktree creation mode"
    );
    let session_id_for_builder = session_id.clone();
    let btrfs_delegate = btrfs_delegate_from_env();
    let user_provided_label = req.worktree_path.is_none()
        && req
            .label
            .as_ref()
            .is_some_and(|n| !n.trim().is_empty() && !sanitize_label(n).is_empty());
    let label_for_meta = label_from_path(&worktree_path_str);
    let label_metadata = build_label_metadata(&label_for_meta, user_provided_label);
    let registry_home = grok_home.to_path_buf();
    let report = match blocking_copy_on_write(move || {
        let mut builder = WorktreeBuilder::new(&source_path, &dest_path)
            .working_tree_mode(working_tree_mode)
            .ignored_files_mode(IgnoredFilesMode::Skip)
            .creation_mode(to_creation_mode(creation_mode))
            .worktree_kind(xai_fast_worktree::WorktreeKind::Session)
            .session_id(session_id_for_builder)
            .metadata(label_metadata)
            .registry_home(registry_home);

        if let Some(ref git_ref) = git_ref {
            builder = builder.git_ref(git_ref);
        }

        // Wire up btrfs delegate for rootless snapshot support.
        if let Some(delegate) = btrfs_delegate {
            builder = builder.btrfs_delegate(delegate);
        }
        if grove_enabled {
            builder = builder.grove_worktree(enabled_grove_opts());
        }

        builder.create()
    })
    .await
    {
        Ok(Ok(report)) => report,
        Ok(Err(e)) => {
            let elapsed_ms = start.elapsed().as_millis() as u64;
            tracing::warn!(
                target: WORKTREE_LOG,
                session_id = %session_id,
                dest = %worktree_path_str,
                elapsed_ms,
                error = %e,
                "CREATE_ERROR: WorktreeBuilder::create failed"
            );
            strategy::emit_worktree_ended(strategy::WorktreeEndedEmit {
                lifecycle: WorktreeLifecycle::Create,
                outcome: CloneOutcome::Failed,
                duration_ms: elapsed_ms,
                grove_enabled,
                grove_gate_source: req.grove_gate_source.as_deref(),
                requested_type,
                rewrite_reason: rewrite.reason,
                worktree: None,
                cancellation_disposition: None,
                builder_failure: strategy::fallback_from_builder_err(&e),
            });
            return WorktreeStatus::Error {
                session_id,
                message: format!("Worktree creation failed: {}", e),
            };
        }
        Err(e) => {
            let elapsed_ms = start.elapsed().as_millis() as u64;
            tracing::warn!(
                target: WORKTREE_LOG,
                session_id = %session_id,
                dest = %worktree_path_str,
                elapsed_ms,
                error = %e,
                "CREATE_PANIC: WorktreeBuilder task panicked"
            );
            strategy::emit_worktree_ended(strategy::WorktreeEndedEmit {
                lifecycle: WorktreeLifecycle::Create,
                outcome: CloneOutcome::Failed,
                duration_ms: elapsed_ms,
                grove_enabled,
                grove_gate_source: req.grove_gate_source.as_deref(),
                requested_type,
                rewrite_reason: rewrite.reason,
                worktree: None,
                cancellation_disposition: None,
                builder_failure: None,
            });
            return WorktreeStatus::Error {
                session_id,
                message: format!("Worktree creation task failed: {}", e),
            };
        }
    };

    let strategy = strategy::report_from_worktree(
        grove_enabled,
        req.grove_gate_source.as_deref(),
        requested_type,
        rewrite.reason,
        &report,
    );
    strategy::emit_worktree_ended(strategy::WorktreeEndedEmit {
        lifecycle: WorktreeLifecycle::Create,
        outcome: CloneOutcome::Success,
        duration_ms: start.elapsed().as_millis() as u64,
        grove_enabled,
        grove_gate_source: req.grove_gate_source.as_deref(),
        requested_type,
        rewrite_reason: rewrite.reason,
        worktree: Some(&report),
        cancellation_disposition: None,
        builder_failure: None,
    });

    let (dirty_modified, dirty_untracked, dirty_deleted) =
        if req.copy_mode == WorktreeCopyMode::Dirty {
            report
                .unignored_copy
                .dirty_files
                .as_ref()
                .map(|d| {
                    (
                        d.modified_files as u32,
                        d.untracked_files as u32,
                        d.deleted_files as u32,
                    )
                })
                .unwrap_or((0, 0, 0))
        } else {
            (0, 0, 0)
        };

    let mut warnings = report.unignored_copy.issues;
    let ignored_files_copied = if let Some(ignored) = report.ignored_copy {
        warnings.extend(ignored.issues);
        ignored.files_copied as u32
    } else {
        0
    };

    let copied_changes = CopiedChangesSummary {
        staged_copied: report.unignored_copy.files_copied as u32,
        modified_copied: dirty_modified,
        untracked_copied: ignored_files_copied + dirty_untracked,
        deletions_applied: dirty_deleted,
        warnings,
    };

    let absolute_path = report.worktree_path.to_string_lossy().to_string();

    let elapsed_ms = start.elapsed().as_millis() as u64;
    tracing::debug!(
        session_id = %req.session_id,
        path = %absolute_path,
        commit = %report.commit,
        copy_mode = ?req.copy_mode,
        files_copied = copied_changes.staged_copied,
        elapsed = ?start.elapsed(),
        "fast worktree created"
    );
    tracing::info!(
        target: WORKTREE_LOG,
        session_id = %req.session_id,
        path = %absolute_path,
        commit = %report.commit,
        copy_mode = ?req.copy_mode,
        files_copied = copied_changes.staged_copied,
        modified_copied = copied_changes.modified_copied,
        untracked_copied = copied_changes.untracked_copied,
        deletions_applied = copied_changes.deletions_applied,
        elapsed_ms,
        "CREATE_OK: worktree created successfully"
    );

    WorktreeStatus::Created {
        session_id: req.session_id.clone(),
        worktree_path: absolute_path,
        commit: report.commit,
        source_git_root,
        copied_changes: Some(copied_changes),
        strategy: Some(strategy),
    }
}

pub async fn remove_worktree(
    req: &RemoveWorktreeRequest,
    copy_context: &BackgroundCopyContext,
) -> Result<RemoveWorktreeResponse> {
    let resolved = match (&req.worktree_path, &req.id_or_path) {
        (Some(_), Some(_)) => {
            anyhow::bail!("exactly one of worktreePath or idOrPath must be set, not both")
        }
        (Some(path), None) => path.clone(),
        (None, Some(id)) => match resolve_worktree_by_id_or_path(id)? {
            Some(p) => p.display().to_string(),
            None => anyhow::bail!("worktree not found: {id}"),
        },
        (None, None) => anyhow::bail!("either worktreePath or idOrPath must be set"),
    };
    let worktree_path = Path::new(&resolved);

    tracing::info!(
        target: WORKTREE_LOG,
        path = %resolved,
        force = req.force,
        dry_run = req.dry_run,
        "REMOVE_START: removing worktree"
    );

    // jj workspace: detect by .jj/repo and route to jj-specific cleanup.
    if worktree_path.join(".jj").join("repo").exists() {
        if req.dry_run {
            return Ok(RemoveWorktreeResponse {
                removed: false,
                resolved_path: Some(resolved),
            });
        }
        tracing::info!(target: WORKTREE_LOG, path = %resolved, "REMOVE_JJ: using jj workspace forget + rm");
        remove_jj_workspace(&resolved).await?;
        return Ok(RemoveWorktreeResponse {
            removed: true,
            resolved_path: Some(resolved),
        });
    }

    if req.dry_run {
        return Ok(RemoveWorktreeResponse {
            removed: false,
            resolved_path: Some(resolved),
        });
    }

    let remove_start = std::time::Instant::now();

    let was_copying = copy_context.cancel(&resolved);
    if was_copying {
        tracing::info!(
            target: WORKTREE_LOG,
            path = %resolved,
            "REMOVE_CANCEL_BG_COPY: cancelled background ignored file copy"
        );
    }

    let wt_path = worktree_path.to_path_buf();
    let force = req.force;

    // The btrfs delegate is used only as a fallback when a direct btrfs op fails (rootless hosts lack CAP_SYS_ADMIN for direct subvolume ops)
    let delegate = btrfs_delegate_from_env();
    let span = tracing::Span::current();
    match tokio::task::spawn_blocking(move || {
        span.in_scope(|| xai_fast_worktree::remove_worktree_with_delegate(&wt_path, delegate))
    })
    .await
    {
        Ok(Ok(report)) => {
            let elapsed_ms = remove_start.elapsed().as_millis() as u64;
            if report.used_btrfs_delete {
                tracing::info!(
                    worktree_path = %resolved,
                    unmounted_bind = report.unmounted_bind,
                    "Worktree removed via btrfs subvolume delete (O(1))"
                );
            }
            tracing::info!(
                target: WORKTREE_LOG,
                path = %resolved,
                elapsed_ms,
                used_btrfs = report.used_btrfs_delete,
                "REMOVE_OK: worktree removed successfully"
            );
            Ok(RemoveWorktreeResponse {
                removed: true,
                resolved_path: Some(resolved),
            })
        }
        Ok(Err(e)) => {
            if force {
                tracing::info!(
                    target: WORKTREE_LOG,
                    path = %resolved,
                    error = %e,
                    "REMOVE_FAST_FAILED: trying git worktree remove --force"
                );
                let git_root = find_main_repo_root_from_path(worktree_path)?;
                git_cli(&git_root, &["worktree", "remove", "--force", &resolved]).await?;
                let elapsed_ms = remove_start.elapsed().as_millis() as u64;
                tracing::info!(
                    target: WORKTREE_LOG,
                    path = %resolved,
                    elapsed_ms,
                    "REMOVE_OK_FORCE: worktree removed via git CLI --force"
                );
                Ok(RemoveWorktreeResponse {
                    removed: true,
                    resolved_path: Some(resolved),
                })
            } else {
                let elapsed_ms = remove_start.elapsed().as_millis() as u64;
                tracing::warn!(
                    target: WORKTREE_LOG,
                    path = %resolved,
                    elapsed_ms,
                    error = %e,
                    "REMOVE_ERROR: fast remove failed (force=false)"
                );
                Err(e)
            }
        }
        Err(e) => {
            let elapsed_ms = remove_start.elapsed().as_millis() as u64;
            tracing::warn!(
                target: WORKTREE_LOG,
                path = %resolved,
                elapsed_ms,
                error = %e,
                "REMOVE_PANIC: remove_worktree task panicked"
            );
            Err(anyhow::anyhow!("remove_worktree task failed: {}", e))
        }
    }
}

/// Recreate a disposed subagent worktree at `dest` from `snapshot_ref`, using the durable snapshot stored in `source_repo`.
/// `session_id` tags the re-registered DB record, matching the create path.
/// Returns the rehydrated worktree path.
pub async fn rehydrate_subagent_worktree(
    dest: &Path,
    source_repo: &Path,
    snapshot_ref: &str,
    session_id: Option<&str>,
) -> Result<std::path::PathBuf> {
    let dest = dest.to_path_buf();
    let source_repo = source_repo.to_path_buf();
    let snapshot_ref = snapshot_ref.to_string();
    let session_id = session_id.map(str::to_owned);
    let recreate = region!("worktree.cwd_recreate", Parent::Inherit);
    let span = recreate.span().clone();
    let report = tokio::task::spawn_blocking(move || {
        span.in_scope(|| {
            xai_fast_worktree::rehydrate_worktree_from_ref(
                &dest,
                &source_repo,
                &snapshot_ref,
                session_id.as_deref(),
            )
        })
    })
    .await
    .map_err(|e| anyhow::anyhow!("rehydrate_subagent_worktree task failed: {e}"))??;
    Ok(report.worktree_path)
}

/// Snapshot a subagent worktree's working state into `ref_name` and make it durable in `source_repo`. Does NOT touch the directory: the caller persists the ref FIRST, then removes the worktree via [`remove_subagent_worktree`].
/// That way a failed (or not-yet-persisted) removal never strands a snapshot the resume path can't find.
pub async fn snapshot_subagent_worktree(
    worktree_path: &Path,
    source_repo: &Path,
    ref_name: &str,
) -> Result<String> {
    let worktree_path = worktree_path.to_path_buf();
    let source_repo = source_repo.to_path_buf();
    let ref_name = ref_name.to_string();
    let span = tracing::Span::current();
    tokio::task::spawn_blocking(move || -> Result<String> {
        span.in_scope(|| {
            let message = format!("subagent worktree snapshot {ref_name}");
            // Capture into the worktree's git, then make it durable in the source repo (and verify) so it survives the worktree's deletion
            xai_fast_worktree::snapshot_worktree_to_ref(&worktree_path, &ref_name, &message)?;
            xai_fast_worktree::transfer_snapshot_to_repo(&worktree_path, &source_repo, &ref_name)?;
            Ok(ref_name)
        })
    })
    .await
    .map_err(|e| anyhow::anyhow!("snapshot_subagent_worktree task failed: {e}"))?
}

/// Remove a subagent worktree directory.
/// Call only AFTER [`snapshot_subagent_worktree`] succeeded and its ref was persisted.
/// A removal failure is then safe to treat as best-effort: the durable ref already backs resume.
pub async fn remove_subagent_worktree(worktree_path: &Path) -> Result<()> {
    let worktree_path = worktree_path.to_path_buf();
    // On rootless hosts the snapshot delete needs the privileged helper; without the delegate the btrfs delete hits EPERM and the snapshot leaks
    let delegate = btrfs_delegate_from_env();
    let span = tracing::Span::current();
    tokio::task::spawn_blocking(move || {
        span.in_scope(|| xai_fast_worktree::remove_worktree_with_delegate(&worktree_path, delegate))
    })
    .await
    .map_err(|e| anyhow::anyhow!("remove_subagent_worktree task failed: {e}"))??;
    Ok(())
}

/// Test-only thin wrapper: snapshot then remove.
/// NOT for production use: the completion path drives [`snapshot_subagent_worktree`] and [`remove_subagent_worktree`] separately.
/// It persists the ref between the two steps; removing without persisting first is a crash-safety footgun.
#[cfg(test)]
async fn snapshot_and_remove_subagent_worktree(
    worktree_path: &Path,
    source_repo: &Path,
    ref_name: &str,
) -> Result<String> {
    let snapshot_ref = snapshot_subagent_worktree(worktree_path, source_repo, ref_name).await?;
    remove_subagent_worktree(worktree_path).await?;
    Ok(snapshot_ref)
}

/// Used during session forking to create a copy of another worktree's state.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorktreeFromWorktreeRequest {
    pub source_worktree_path: String,
    /// Session ID for the new worktree (client-provided optimistic ID)
    pub new_session_id: String,
    /// Copy mode: "clean" or "dirty" (default: "dirty")
    #[serde(default = "default_copy_mode")]
    pub copy_mode: WorktreeCopyMode,
    /// Git ref (branch, tag, or commit SHA) to checkout in the worktree.
    /// If not specified, defaults to HEAD of the source worktree.
    #[serde(default)]
    pub git_ref: Option<String>,
    /// Worktree creation type: "linked", "standalone", or "git".
    /// If not specified, the agent's config default will be used.
    #[serde(default)]
    pub worktree_type: Option<WorktreeType>,
    /// Human-readable label for the worktree directory name.
    /// When absent, an automatic `YYYY-MM-DD-<uuid>` label is generated.
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default, alias = "nfsWorktree", alias = "nfs_worktree")]
    pub grove_worktree: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grove_gate_source: Option<String>,
    /// When tripped, the file copy is aborted mid-flight and the partial worktree is cleaned up.
    #[serde(skip)]
    pub cancellation_token: Option<tokio_util::sync::CancellationToken>,
    /// Destination path pinned by `prepare_worktree_from_worktree` so the async creation reuses the same directory returned to the client.
    #[serde(skip)]
    pub resolved_dest_path: Option<String>,
    /// `Creating.source_git_root` pinned with dest so streaming does not use launch cwd.
    #[serde(skip)]
    pub resolved_source_git_root: Option<String>,
}

impl CreateWorktreeFromWorktreeRequest {
    /// Project onto the lean wire request, dropping `#[serde(skip)]` runtime-only fields.
    /// Consumes `self` so the owned string fields move instead of cloning.
    pub fn into_wire(self) -> CreateWorktreeFromWorktreeRequestWire {
        CreateWorktreeFromWorktreeRequestWire {
            source_worktree_path: self.source_worktree_path,
            new_session_id: self.new_session_id,
            copy_mode: self.copy_mode,
            git_ref: self.git_ref,
            worktree_type: self.worktree_type,
            label: self.label,
            grove_worktree: self.grove_worktree,
            grove_gate_source: self.grove_gate_source,
        }
    }
}

impl From<CreateWorktreeFromWorktreeRequestWire> for CreateWorktreeFromWorktreeRequest {
    fn from(w: CreateWorktreeFromWorktreeRequestWire) -> Self {
        Self {
            source_worktree_path: w.source_worktree_path,
            new_session_id: w.new_session_id,
            copy_mode: w.copy_mode,
            git_ref: w.git_ref,
            worktree_type: w.worktree_type,
            label: w.label,
            grove_worktree: w.grove_worktree,
            grove_gate_source: w.grove_gate_source,
            // Runtime-only fields, never on the wire.
            cancellation_token: None,
            resolved_dest_path: None,
            resolved_source_git_root: None,
        }
    }
}

/// Resolve the target worktree path for a fork operation. When the source path is already inside `~/.grok/worktrees/<repo>/`, the repo name is derived from the directory structure rather than `git_root` (which would be the standalone worktree itself, causing nested paths).
fn resolve_fork_worktree_path(
    source_worktree_path: &Path,
    git_root: &Path,
    label: Option<&str>,
) -> String {
    let grok_home = grok_home();
    let worktrees_dir = grok_home.join("worktrees");
    let base = if let Ok(suffix) = source_worktree_path.strip_prefix(&worktrees_dir) {
        if let Some(component) = suffix.components().next() {
            worktrees_dir.join(component)
        } else {
            worktrees_dir.join("repo")
        }
    } else {
        worktree_base_dir_in(&grok_home, git_root)
    };
    let dir_name = derive_worktree_label(label);
    let dir_name = resolve_label_collision(&base, &dir_name);
    base.join(dir_name).to_string_lossy().into_owned()
}

/// Prepare for creating a worktree from another worktree (fork flow).
pub async fn prepare_worktree_from_worktree(
    req: &CreateWorktreeFromWorktreeRequest,
) -> PrepareWorktreeResult {
    let source_path = Path::new(&req.source_worktree_path);
    let grove_requested = req.grove_worktree.unwrap_or(false);
    let layout = match create_root::resolve_create_source_layout(source_path, grove_requested).await
    {
        Ok(layout) => layout,
        Err(e) => {
            strategy::emit_failed_without_report(
                WorktreeLifecycle::Fork,
                grove_requested,
                req.grove_gate_source.as_deref(),
                req.worktree_type.unwrap_or(WorktreeType::Linked),
            );
            return PrepareWorktreeResult {
                response: Err(anyhow::anyhow!(
                    "Source path is not a valid git repository or worktree: {}: {e}",
                    req.source_worktree_path
                )),
                spawn_task: false,
            };
        }
    };

    if !layout.skipped_libgit2
        && git_cli(source_path, &["rev-parse", "--git-dir"])
            .await
            .is_err()
    {
        strategy::emit_failed_without_report(
            WorktreeLifecycle::Fork,
            grove_requested,
            req.grove_gate_source.as_deref(),
            req.worktree_type.unwrap_or(WorktreeType::Linked),
        );
        return PrepareWorktreeResult {
            response: Err(anyhow::anyhow!(
                "Source path is not a valid git repository or worktree: {}",
                req.source_worktree_path
            )),
            spawn_task: false,
        };
    }

    let worktree_path =
        resolve_fork_worktree_path(source_path, &layout.git_root, req.label.as_deref());
    let git_root_str = layout.source_git_root;

    if is_worktree_in_progress(&req.new_session_id).await {
        return PrepareWorktreeResult {
            response: Ok(CreateWorktreeResponse::Creating {
                session_id: req.new_session_id.clone(),
                worktree_path: worktree_path.clone(),
                source_git_root: git_root_str,
            }),
            spawn_task: false,
        };
    }

    if tokio::fs::metadata(&worktree_path).await.is_ok() {
        let commit = git_cli(Path::new(&worktree_path), &["rev-parse", "HEAD"])
            .await
            .unwrap_or_default();
        return PrepareWorktreeResult {
            response: Ok(CreateWorktreeResponse::Exists {
                session_id: req.new_session_id.clone(),
                worktree_path,
                commit,
                source_git_root: git_root_str,
            }),
            spawn_task: false,
        };
    }

    // Don't set the marker here: in proxy mode the shell never spawns `create_worktree_from_worktree_async`, so a marker set here would never clear
    // A stuck marker wedges the session
    // The async entrypoint owns it; `prepare` only reads it
    PrepareWorktreeResult {
        response: Ok(CreateWorktreeResponse::Creating {
            session_id: req.new_session_id.clone(),
            worktree_path,
            source_git_root: git_root_str,
        }),
        spawn_task: true,
    }
}

/// Create a worktree from another worktree asynchronously (fork flow).
/// Sends progress notifications through the notifier and final status when complete.
pub async fn create_worktree_from_worktree_async<N: WorktreeNotificationSender>(
    mut req: CreateWorktreeFromWorktreeRequest,
    notifier: N,
) {
    let session_id = req.new_session_id.clone();
    // See create_worktree_async: dedup concurrent fork creators via the atomic claim so the loser bails without clearing the winner's marker
    if !claim_worktree_in_progress(&session_id).await {
        return;
    }
    let pinned_path = req.resolved_dest_path.take();
    let result = create_worktree_from_worktree_streaming(&req, &notifier, pinned_path).await;
    mark_worktree_complete(&session_id).await;
    notifier.send_worktree_status(result).await;
}

/// Best-effort removal of a partially-created worktree on a cancelled fork.
///
/// Runs the blocking delegate-aware removal off the reactor; failures are logged rather than swallowed so a leaked snapshot stays visible.
async fn cleanup_cancelled_worktree(worktree_path: &str) {
    let path = std::path::PathBuf::from(worktree_path);
    let delegate = btrfs_delegate_from_env();
    let span = tracing::Span::current();
    match tokio::task::spawn_blocking(move || {
        span.in_scope(|| xai_fast_worktree::remove_worktree_with_delegate(&path, delegate))
    })
    .await
    {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => tracing::warn!(
            target: WORKTREE_LOG,
            path = %worktree_path,
            error = %e,
            "FORK_CANCEL_CLEANUP_FAIL: failed to remove cancelled worktree"
        ),
        Err(e) => tracing::warn!(
            target: WORKTREE_LOG,
            path = %worktree_path,
            error = %e,
            "FORK_CANCEL_CLEANUP_PANIC: cancelled worktree removal task panicked"
        ),
    }
}

pub async fn create_worktree_from_worktree_streaming<N: WorktreeNotificationSender>(
    req: &CreateWorktreeFromWorktreeRequest,
    notifier: &N,
    pinned_dest_path: Option<String>,
) -> WorktreeStatus {
    let start = std::time::Instant::now();
    let source_path = Path::new(&req.source_worktree_path);
    let session_id = req.new_session_id.clone();

    tracing::info!(
        target: WORKTREE_LOG,
        session_id = %session_id,
        source = %req.source_worktree_path,
        copy_mode = ?req.copy_mode,
        worktree_type = ?req.worktree_type,
        git_ref = req.git_ref.as_deref().unwrap_or("HEAD"),
        has_cancel_token = req.cancellation_token.is_some(),
        "FORK_START: creating worktree from existing worktree"
    );

    let grove_enabled = req.grove_worktree.unwrap_or(false);
    let (worktree_path_str, source_git_root) = if let Some(resolved) = pinned_dest_path {
        let source_buf = source_path.to_path_buf();
        let pin = req.resolved_source_git_root.clone();
        let source_git_root = blocking_copy_on_write(move || {
            source_git_root_for_pinned_dest(&source_buf, grove_enabled, pin)
        })
        .await
        .ok()
        .flatten();
        (resolved, source_git_root)
    } else {
        match create_root::resolve_create_source_layout(source_path, grove_enabled).await {
            Ok(layout) => (
                resolve_fork_worktree_path(source_path, &layout.git_root, req.label.as_deref()),
                layout.source_git_root,
            ),
            Err(e) => {
                let requested_type = req.worktree_type.unwrap_or(WorktreeType::Linked);
                strategy::emit_worktree_ended(strategy::WorktreeEndedEmit {
                    lifecycle: WorktreeLifecycle::Fork,
                    outcome: CloneOutcome::Failed,
                    duration_ms: start.elapsed().as_millis() as u64,
                    grove_enabled,
                    grove_gate_source: req.grove_gate_source.as_deref(),
                    requested_type,
                    rewrite_reason: None,
                    worktree: None,
                    cancellation_disposition: None,
                    builder_failure: None,
                });
                return WorktreeStatus::Error {
                    session_id,
                    message: format!(
                        "Source path is not a valid git repository or worktree: {}: {e}",
                        req.source_worktree_path
                    ),
                };
            }
        }
    };

    notifier
        .send_worktree_status(WorktreeStatus::Analyzing {
            session_id: session_id.clone(),
            message: "Analyzing source worktree for fork...".to_string(),
        })
        .await;

    notifier
        .send_worktree_status(WorktreeStatus::Progress {
            session_id: session_id.clone(),
            message: strategy::creating_progress(grove_enabled).to_string(),
        })
        .await;

    let working_tree_mode = match req.copy_mode {
        WorktreeCopyMode::Dirty => WorkingTreeMode::PreserveWorkingTree,
        WorktreeCopyMode::Clean => WorkingTreeMode::CleanAll,
    };

    let source_worktree_path = req.source_worktree_path.clone();
    let dest_path = worktree_path_str.clone();
    let git_ref = req.git_ref.clone();
    let cancel_token = req.cancellation_token.clone();
    // Determine worktree type; Standalone mode requires the source's .git to be a directory
    let requested_type = req.worktree_type.unwrap_or(WorktreeType::Linked);
    let git_dir_is_directory = std::path::Path::new(&req.source_worktree_path)
        .join(".git")
        .is_dir();
    let creation_mode = if requested_type == WorktreeType::Standalone {
        if git_dir_is_directory {
            WorktreeType::Standalone
        } else {
            tracing::warn!(
                target: WORKTREE_LOG,
                session_id = %session_id,
                source = %req.source_worktree_path,
                requested_type = ?requested_type,
                git_dir_is_directory,
                "WORKTREE_MODE_FALLBACK: standalone requested from linked worktree source; falling back to linked"
            );
            tracing::warn!(
                "Standalone mode requested but source has a .git file (linked worktree), \
                 falling back to Linked mode"
            );
            WorktreeType::Linked
        }
    } else {
        requested_type
    };
    tracing::info!(
        target: WORKTREE_LOG,
        session_id = %session_id,
        source = %req.source_worktree_path,
        requested_type = ?requested_type,
        final_creation_mode = ?creation_mode,
        git_dir_is_directory,
        git_ref = req.git_ref.as_deref().unwrap_or("HEAD"),
        "WORKTREE_MODE_RESOLVED: fork worktree creation mode"
    );
    let builder_result = {
        tracing::info!(
            target: WORKTREE_LOG,
            session_id = %session_id,
            worktree_type = ?creation_mode,
            has_cancel_token = cancel_token.is_some(),
            "FORK_BUILDER_START: entering spawn_blocking for WorktreeBuilder::create()"
        );
        let session_id_for_builder = session_id.clone();
        let btrfs_delegate = btrfs_delegate_from_env();
        let label_for_meta = label_from_path(&worktree_path_str);
        let label_metadata = build_label_metadata(&label_for_meta, false);
        blocking_copy_on_write(move || {
            let mut builder = WorktreeBuilder::new(&source_worktree_path, &dest_path)
                .working_tree_mode(working_tree_mode)
                .ignored_files_mode(IgnoredFilesMode::Skip)
                .creation_mode(to_creation_mode(creation_mode))
                .worktree_kind(xai_fast_worktree::WorktreeKind::Fork)
                .session_id(session_id_for_builder)
                .metadata(label_metadata);

            if let Some(ref git_ref) = git_ref {
                builder = builder.git_ref(git_ref);
            }

            if let Some(token) = cancel_token {
                builder = builder.cancellation_token(token);
            }

            if let Some(delegate) = btrfs_delegate {
                builder = builder.btrfs_delegate(delegate);
            }
            if grove_enabled {
                builder = builder.grove_worktree(enabled_grove_opts());
            }

            builder.create()
        })
        .await
    };
    let report = match builder_result {
        Ok(Ok(report)) => {
            tracing::info!(
                target: WORKTREE_LOG,
                session_id = %session_id,
                elapsed_ms = start.elapsed().as_millis() as u64,
                files_copied = report.unignored_copy.files_copied,
                "FORK_BUILDER_DONE: WorktreeBuilder::create() completed successfully"
            );
            report
        }
        Ok(Err(e)) => {
            let was_cancelled = req
                .cancellation_token
                .as_ref()
                .is_some_and(|t| t.is_cancelled());
            tracing::info!(
                target: WORKTREE_LOG,
                session_id = %session_id,
                elapsed_ms = start.elapsed().as_millis() as u64,
                was_cancelled,
                error = %e,
                "FORK_BUILDER_ERR: WorktreeBuilder::create() returned error"
            );
            if was_cancelled {
                cleanup_cancelled_worktree(&worktree_path_str).await;
                strategy::emit_worktree_ended(strategy::WorktreeEndedEmit {
                    lifecycle: WorktreeLifecycle::Fork,
                    outcome: CloneOutcome::Cancelled,
                    duration_ms: start.elapsed().as_millis() as u64,
                    grove_enabled,
                    grove_gate_source: req.grove_gate_source.as_deref(),
                    requested_type,
                    rewrite_reason: None,
                    worktree: None,
                    cancellation_disposition: Some(CloneCancellationDisposition::ClientCancelled),
                    builder_failure: None,
                });
                return WorktreeStatus::Cancelled { session_id };
            }
            strategy::emit_worktree_ended(strategy::WorktreeEndedEmit {
                lifecycle: WorktreeLifecycle::Fork,
                outcome: CloneOutcome::Failed,
                duration_ms: start.elapsed().as_millis() as u64,
                grove_enabled,
                grove_gate_source: req.grove_gate_source.as_deref(),
                requested_type,
                rewrite_reason: None,
                worktree: None,
                cancellation_disposition: None,
                builder_failure: strategy::fallback_from_builder_err(&e),
            });
            return WorktreeStatus::Error {
                session_id,
                message: format!("Worktree creation failed: {}", e),
            };
        }
        Err(e) => {
            strategy::emit_worktree_ended(strategy::WorktreeEndedEmit {
                lifecycle: WorktreeLifecycle::Fork,
                outcome: CloneOutcome::Failed,
                duration_ms: start.elapsed().as_millis() as u64,
                grove_enabled,
                grove_gate_source: req.grove_gate_source.as_deref(),
                requested_type,
                rewrite_reason: None,
                worktree: None,
                cancellation_disposition: None,
                builder_failure: None,
            });
            return WorktreeStatus::Error {
                session_id,
                message: format!("Worktree creation task failed: {}", e),
            };
        }
    };

    // Check if the token was tripped after the builder returned Ok
    let was_cancelled = req
        .cancellation_token
        .as_ref()
        .is_some_and(|t| t.is_cancelled());
    if was_cancelled {
        tracing::info!(
            target: WORKTREE_LOG,
            session_id = %session_id,
            elapsed_ms = start.elapsed().as_millis() as u64,
            "FORK_BUILDER_CANCELLED_POST: token tripped after builder returned Ok, cleaning up"
        );
        cleanup_cancelled_worktree(&worktree_path_str).await;
        strategy::emit_worktree_ended(strategy::WorktreeEndedEmit {
            lifecycle: WorktreeLifecycle::Fork,
            outcome: CloneOutcome::Cancelled,
            duration_ms: start.elapsed().as_millis() as u64,
            grove_enabled,
            grove_gate_source: req.grove_gate_source.as_deref(),
            requested_type,
            rewrite_reason: None,
            worktree: Some(&report),
            cancellation_disposition: Some(CloneCancellationDisposition::ClientCancelled),
            builder_failure: None,
        });
        return WorktreeStatus::Cancelled { session_id };
    }

    let strategy = strategy::report_from_worktree(
        grove_enabled,
        req.grove_gate_source.as_deref(),
        requested_type,
        None,
        &report,
    );
    strategy::emit_worktree_ended(strategy::WorktreeEndedEmit {
        lifecycle: WorktreeLifecycle::Fork,
        outcome: CloneOutcome::Success,
        duration_ms: start.elapsed().as_millis() as u64,
        grove_enabled,
        grove_gate_source: req.grove_gate_source.as_deref(),
        requested_type,
        rewrite_reason: None,
        worktree: Some(&report),
        cancellation_disposition: None,
        builder_failure: None,
    });

    let (dirty_modified, dirty_untracked, dirty_deleted) =
        if req.copy_mode == WorktreeCopyMode::Dirty {
            report
                .unignored_copy
                .dirty_files
                .as_ref()
                .map(|d| {
                    (
                        d.modified_files as u32,
                        d.untracked_files as u32,
                        d.deleted_files as u32,
                    )
                })
                .unwrap_or((0, 0, 0))
        } else {
            (0, 0, 0)
        };

    let mut warnings = report.unignored_copy.issues;
    let ignored_files_copied = if let Some(ignored) = report.ignored_copy {
        warnings.extend(ignored.issues);
        ignored.files_copied as u32
    } else {
        0
    };

    let copied_changes = CopiedChangesSummary {
        staged_copied: report.unignored_copy.files_copied as u32,
        modified_copied: dirty_modified,
        untracked_copied: ignored_files_copied + dirty_untracked,
        deletions_applied: dirty_deleted,
        warnings,
    };

    let absolute_path = report.worktree_path.to_string_lossy().to_string();

    let elapsed_ms = start.elapsed().as_millis() as u64;
    tracing::debug!(
        session_id = %req.new_session_id,
        source = %req.source_worktree_path,
        path = %absolute_path,
        commit = %report.commit,
        copy_mode = ?req.copy_mode,
        files_copied = copied_changes.staged_copied,
        elapsed = ?start.elapsed(),
        "forked worktree created"
    );
    tracing::info!(
        target: WORKTREE_LOG,
        session_id = %req.new_session_id,
        source = %req.source_worktree_path,
        path = %absolute_path,
        commit = %report.commit,
        copy_mode = ?req.copy_mode,
        files_copied = copied_changes.staged_copied,
        modified_copied = copied_changes.modified_copied,
        untracked_copied = copied_changes.untracked_copied,
        deletions_applied = copied_changes.deletions_applied,
        elapsed_ms,
        "FORK_OK: forked worktree created successfully"
    );

    WorktreeStatus::Created {
        session_id: req.new_session_id.clone(),
        worktree_path: absolute_path,
        commit: report.commit,
        source_git_root,
        copied_changes: Some(copied_changes),
        strategy: Some(strategy),
    }
}

/// Synchronously create a worktree from another worktree and return the response.
/// Use this when you need the result directly (no notification stream).
pub async fn create_worktree_from_worktree_sync(
    req: &CreateWorktreeFromWorktreeRequest,
) -> Result<CreateWorktreeFromWorktreeResponse> {
    let start = std::time::Instant::now();
    let source_path = Path::new(&req.source_worktree_path);
    let grove_enabled = req.grove_worktree.unwrap_or(false);
    let layout = match create_root::resolve_create_source_layout(source_path, grove_enabled).await {
        Ok(layout) => layout,
        Err(e) => {
            strategy::emit_failed_without_report(
                WorktreeLifecycle::Fork,
                grove_enabled,
                req.grove_gate_source.as_deref(),
                req.worktree_type.unwrap_or(WorktreeType::Linked),
            );
            return Err(e);
        }
    };
    let source_git_root = layout.source_git_root.clone();
    let worktree_path_str =
        resolve_fork_worktree_path(source_path, &layout.git_root, req.label.as_deref());

    if tokio::fs::metadata(&worktree_path_str).await.is_ok() {
        let commit = git_cli(Path::new(&worktree_path_str), &["rev-parse", "HEAD"])
            .await
            .ok();
        return Ok(CreateWorktreeFromWorktreeResponse {
            status: "exists".to_string(),
            new_session_id: req.new_session_id.clone(),
            worktree_path: worktree_path_str,
            commit,
            copied_changes: None,
            source_git_root,
            strategy: None,
        });
    }

    let working_tree_mode = match req.copy_mode {
        WorktreeCopyMode::Dirty => WorkingTreeMode::PreserveWorkingTree,
        WorktreeCopyMode::Clean => WorkingTreeMode::CleanAll,
    };

    let source_worktree_path = req.source_worktree_path.clone();
    let dest_path = worktree_path_str.clone();
    let git_ref = req.git_ref.clone();
    let requested_type = req.worktree_type.unwrap_or(WorktreeType::Linked);
    let git_dir_is_directory = std::path::Path::new(&req.source_worktree_path)
        .join(".git")
        .is_dir();
    let creation_mode = if requested_type == WorktreeType::Standalone {
        if git_dir_is_directory {
            WorktreeType::Standalone
        } else {
            tracing::warn!(
                target: WORKTREE_LOG,
                session_id = %req.new_session_id,
                source = %req.source_worktree_path,
                requested_type = ?requested_type,
                git_dir_is_directory,
                "WORKTREE_MODE_FALLBACK: standalone requested from linked worktree source; falling back to linked"
            );
            tracing::warn!(
                "Standalone mode requested but source has a .git file (linked worktree), \
                 falling back to Linked mode"
            );
            WorktreeType::Linked
        }
    } else {
        requested_type
    };
    tracing::info!(
        target: WORKTREE_LOG,
        session_id = %req.new_session_id,
        source = %req.source_worktree_path,
        requested_type = ?requested_type,
        final_creation_mode = ?creation_mode,
        git_dir_is_directory,
        git_ref = req.git_ref.as_deref().unwrap_or("HEAD"),
        "WORKTREE_MODE_RESOLVED: sync fork worktree creation mode"
    );
    let session_id_for_builder = req.new_session_id.clone();
    let btrfs_delegate = btrfs_delegate_from_env();
    let label_for_meta = label_from_path(&worktree_path_str);
    let label_metadata = build_label_metadata(&label_for_meta, false);
    let report = blocking_copy_on_write(move || {
        let mut builder = WorktreeBuilder::new(&source_worktree_path, &dest_path)
            .working_tree_mode(working_tree_mode)
            .ignored_files_mode(IgnoredFilesMode::Skip)
            .creation_mode(to_creation_mode(creation_mode))
            .worktree_kind(xai_fast_worktree::WorktreeKind::Fork)
            .session_id(session_id_for_builder)
            .metadata(label_metadata);

        if let Some(ref git_ref) = git_ref {
            builder = builder.git_ref(git_ref);
        }

        if let Some(delegate) = btrfs_delegate {
            builder = builder.btrfs_delegate(delegate);
        }
        if grove_enabled {
            builder = builder.grove_worktree(enabled_grove_opts());
        }

        builder.create()
    })
    .await;
    let report = match report {
        Ok(Ok(report)) => report,
        Ok(Err(e)) => {
            strategy::emit_worktree_ended(strategy::WorktreeEndedEmit {
                lifecycle: WorktreeLifecycle::Fork,
                outcome: CloneOutcome::Failed,
                duration_ms: start.elapsed().as_millis() as u64,
                grove_enabled,
                grove_gate_source: req.grove_gate_source.as_deref(),
                requested_type,
                rewrite_reason: None,
                worktree: None,
                cancellation_disposition: None,
                builder_failure: strategy::fallback_from_builder_err(&e),
            });
            return Err(e);
        }
        Err(e) => {
            strategy::emit_worktree_ended(strategy::WorktreeEndedEmit {
                lifecycle: WorktreeLifecycle::Fork,
                outcome: CloneOutcome::Failed,
                duration_ms: start.elapsed().as_millis() as u64,
                grove_enabled,
                grove_gate_source: req.grove_gate_source.as_deref(),
                requested_type,
                rewrite_reason: None,
                worktree: None,
                cancellation_disposition: None,
                builder_failure: None,
            });
            return Err(anyhow::anyhow!("Worktree creation task failed: {}", e));
        }
    };

    let strategy = strategy::report_from_worktree(
        grove_enabled,
        req.grove_gate_source.as_deref(),
        requested_type,
        None,
        &report,
    );
    strategy::emit_worktree_ended(strategy::WorktreeEndedEmit {
        lifecycle: WorktreeLifecycle::Fork,
        outcome: CloneOutcome::Success,
        duration_ms: start.elapsed().as_millis() as u64,
        grove_enabled,
        grove_gate_source: req.grove_gate_source.as_deref(),
        requested_type,
        rewrite_reason: None,
        worktree: Some(&report),
        cancellation_disposition: None,
        builder_failure: None,
    });

    let (dirty_modified, dirty_untracked, dirty_deleted) =
        if req.copy_mode == WorktreeCopyMode::Dirty {
            report
                .unignored_copy
                .dirty_files
                .as_ref()
                .map(|d| {
                    (
                        d.modified_files as u32,
                        d.untracked_files as u32,
                        d.deleted_files as u32,
                    )
                })
                .unwrap_or((0, 0, 0))
        } else {
            (0, 0, 0)
        };

    let mut warnings = report.unignored_copy.issues;
    let ignored_files_copied = if let Some(ignored) = report.ignored_copy {
        warnings.extend(ignored.issues);
        ignored.files_copied as u32
    } else {
        0
    };

    let copied_changes = CopiedChangesSummary {
        staged_copied: report.unignored_copy.files_copied as u32,
        modified_copied: dirty_modified,
        untracked_copied: ignored_files_copied + dirty_untracked,
        deletions_applied: dirty_deleted,
        warnings,
    };

    Ok(CreateWorktreeFromWorktreeResponse {
        status: "created".to_string(),
        new_session_id: req.new_session_id.clone(),
        worktree_path: report.worktree_path.to_string_lossy().to_string(),
        commit: Some(report.commit),
        copied_changes: Some(copied_changes),
        source_git_root,
        strategy: Some(strategy),
    })
}

#[derive(Debug)]
struct ApplyContext {
    base_commit: String,
    changed_files: Vec<GitFileChange>,
}

/// Get all files that differ between the main repo and the worktree.
async fn get_apply_context(_worktree_path: &str) -> Result<ApplyContext> {
    anyhow::bail!("git worktree apply is disabled in pure-local build")
}

async fn get_file_at_commit(worktree_path: &str, commit: &str, path: &str) -> Option<String> {
    git_cli(
        Path::new(worktree_path),
        &["show", &format!("{}:{}", commit, path)],
    )
    .await
    .ok()
}

async fn apply_file_content(dest: &Path, content: Option<&String>) -> bool {
    match content {
        Some(data) => {
            if let Some(parent) = dest.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            tokio::fs::write(dest, data).await.is_ok()
        }
        None => {
            let _ = tokio::fs::remove_file(dest).await;
            true
        }
    }
}

pub async fn apply_worktree(req: &ApplyWorktreeRequest) -> Result<ApplyWorktreeResponse> {
    let worktree_path = &req.worktree_path;
    let git_root = find_main_repo_root_from_path(Path::new(worktree_path))?;
    let git_root_str = git_root.to_string_lossy().to_string();
    let ctx = get_apply_context(worktree_path).await?;

    if ctx.changed_files.is_empty() {
        return Ok(ApplyWorktreeResponse::Success {
            files: vec![],
            git_root: git_root_str,
        });
    }

    let mut files = Vec::new();
    let mut conflicts = Vec::new();

    for file_change in ctx.changed_files {
        let worktree_file = Path::new(worktree_path).join(&file_change.path);
        let main_file = git_root.join(&file_change.path);
        let theirs = tokio::fs::read_to_string(&worktree_file).await.ok();

        if req.mode == ApplyMode::Overwrite {
            if apply_file_content(&main_file, theirs.as_ref()).await {
                files.push(file_change);
            }
            continue;
        }

        // Merge mode
        let base = get_file_at_commit(worktree_path, &ctx.base_commit, &file_change.path).await;
        let ours = tokio::fs::read_to_string(&main_file).await.ok();

        if base == ours {
            if apply_file_content(&main_file, theirs.as_ref()).await {
                files.push(file_change);
            }
        } else if base != theirs {
            conflicts.push(FileConflict {
                path: file_change.path,
                change_type: file_change.change_type,
                base,
                ours,
                theirs,
            });
        }
    }

    if conflicts.is_empty() {
        Ok(ApplyWorktreeResponse::Success {
            files,
            git_root: git_root_str,
        })
    } else {
        Ok(ApplyWorktreeResponse::Conflicts { files, conflicts })
    }
}

use crate::session::git::{jj_cli, jj_cli_mut};

/// Short commit ID of the working-copy commit in a jj workspace.
async fn jj_commit_id(cwd: &Path) -> Option<String> {
    jj_cli(
        cwd,
        &[
            "log",
            "--no-graph",
            "-r",
            "@",
            "-T",
            "commit_id.shortest(12)",
        ],
    )
    .await
    .ok()
}

/// Create a jj workspace for subagent isolation.
pub async fn create_jj_workspace(
    req: &CreateWorktreeFromWorktreeRequest,
) -> Result<CreateWorktreeFromWorktreeResponse> {
    let source_path = Path::new(&req.source_worktree_path);
    let grove = req.grove_worktree.unwrap_or(false);
    let source_buf = source_path.to_path_buf();
    let (source_git_root, dest_slug) = blocking_copy_on_write(move || {
        let (slug, nearest) = create_root::jj_slug_and_source_git_root(&source_buf, grove);
        (
            nearest.map(|p| p.to_string_lossy().into_owned()),
            slug.unwrap_or(source_buf),
        )
    })
    .await
    .context("jj dest slug join failed")?;
    let dest = resolve_fork_worktree_path(source_path, &dest_slug, req.label.as_deref());

    if tokio::fs::metadata(&dest).await.is_ok() {
        let commit = jj_commit_id(Path::new(&dest)).await;
        return Ok(CreateWorktreeFromWorktreeResponse {
            status: "exists".to_string(),
            new_session_id: req.new_session_id.clone(),
            worktree_path: dest,
            commit,
            copied_changes: None,
            source_git_root,
            strategy: None,
        });
    }

    let name = req.new_session_id.replace(['/', '\\', '.'], "-");

    // Ensure parent directory exists: jj workspace add doesn't create it.
    if let Some(parent) = Path::new(&dest).parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    tracing::info!(
        source = %req.source_worktree_path,
        dest = %dest,
        name = %name,
        "creating jj workspace"
    );

    jj_cli_mut(
        source_path,
        &["workspace", "add", &dest, "--name", &name, "-r", "@"],
    )
    .await
    .map_err(|e| anyhow::anyhow!("jj workspace add failed: {e}"))?;

    let commit = jj_commit_id(Path::new(&dest)).await;
    tracing::info!(dest = %dest, commit = ?commit, "jj workspace created");

    Ok(CreateWorktreeFromWorktreeResponse {
        status: "created".to_string(),
        new_session_id: req.new_session_id.clone(),
        worktree_path: dest,
        commit,
        copied_changes: None,
        source_git_root,
        strategy: None,
    })
}

/// Remove a jj workspace: forget + delete directory.
pub async fn remove_jj_workspace(workspace_path: &str) -> Result<()> {
    let path = Path::new(workspace_path);
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown")
        .replace(['/', '\\', '.'], "-");

    if let Ok(root) = find_git_root_from_path(path) {
        let _ = jj_cli_mut(&root, &["workspace", "forget", &name]).await;
    }

    if path.exists() {
        tracing::info!(path = %workspace_path, "removing jj workspace directory");
        tokio::fs::remove_dir_all(path).await?;
    }
    Ok(())
}

// Resume / Rehydrate types (types only; impl stays in shell)

/// Request to resume an existing session in a fresh worktree.
///
/// ACP equivalent of `grok -w -r <session_id>` (optionally with `--ref`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeSessionInWorktreeRequest {
    pub session_id: String,
    pub source_cwd: String,
    #[serde(default = "default_copy_mode")]
    pub copy_mode: WorktreeCopyMode,
    /// Falls back to the agent's configured default when absent.
    #[serde(default)]
    pub worktree_type: Option<WorktreeType>,
    /// Whether to restore the session's original working-tree state in the worktree.
    #[serde(default)]
    pub restore_code: Option<bool>,
    /// Branch, tag, or commit to base the worktree on (CLI `--ref` / `--worktree-ref`).
    /// When set, the worktree is a clean checkout of this ref (dirty overlay is ignored).
    #[serde(default)]
    pub git_ref: Option<String>,
}

/// Response from `x.ai/git/worktree/resume_session`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeSessionInWorktreeResponse {
    /// The *forked* session ID (not the original); load this in the worktree.
    pub session_id: String,
    pub worktree_path: String,
    /// Working directory inside the worktree, preserving any subdirectory offset from `source_cwd`.
    pub effective_cwd: String,
    pub remote_restored: bool,
    pub parent_session_id: String,
    pub chat_messages_copied: usize,
    pub updates_copied: usize,
    /// Whether working-tree state was restored.
    #[serde(default)]
    pub code_restored: bool,
    /// Human-readable summary of what was restored (for display).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_summary: Option<String>,
    /// Restoration depth: `Full` restores HEAD plus staged, unstaged, and untracked; `HeadOnly` checks out HEAD only.
    /// `None` means no restore was attempted.
    /// Serialises as `"full"` / `"head_only"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_degree: Option<crate::session::git::RestoreDegree>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<StrategyReport>,
}

/// Request to rehydrate a session in a worktree, preserving the original session identity.
/// Designed for host recovery after restart.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RehydrateSessionRequest {
    /// Original session ID to restore (preserved as-is).
    pub session_id: String,
    /// The CWD the session was using.
    pub source_cwd: String,
    /// Path to the main git repository root.
    pub repo_root: String,
    /// Worktree path to recreate.
    #[serde(default)]
    pub worktree_path: Option<String>,
}

/// Response from `x.ai/session/rehydrate`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RehydrateSessionResponse {
    /// Same session ID as the request (identity preserved).
    pub session_id: String,
    /// Same worktree path as the request (recreated in place).
    pub worktree_path: String,
    /// Same CWD as the request.
    pub effective_cwd: String,
    pub codebase_restored: bool,
    pub session_state_restored: bool,
    pub memory_restored: bool,
    pub warnings: Vec<String>,
}

use xai_fast_worktree::{
    DbStats, GcOptions, GcReport, ListFilter, WorktreeAutoGcLayer, WorktreeDb, WorktreeKind,
    WorktreeRecord, gc_worktrees as fw_gc_worktrees, rebuild_worktree_db, resolve_grok_home,
    resolve_worktree_auto_gc_from_layers,
};

pub fn open_db() -> Result<WorktreeDb> {
    WorktreeDb::open_default()
}

pub fn list_worktrees(
    repo: Option<&str>,
    types: &[String],
    include_all: bool,
) -> Result<Vec<WorktreeRecord>> {
    let db = open_db()?;

    let kind = match types {
        [only] => Some(WorktreeKind::from_str_lossy(only)),
        _ => None,
    };

    let filter = ListFilter {
        repo_name: repo.map(str::to_owned),
        source_repo: None,
        kind,
        status: None,
        include_dead: include_all,
    };

    let mut records = db.list(&filter)?;

    // Client-side filter when multiple --type values are given.
    if types.len() > 1 {
        records.retain(|r| types.iter().any(|t| t == r.kind.as_ref()));
    }

    Ok(records)
}

pub fn show_worktree(id_or_path: &str) -> Result<Option<WorktreeRecord>> {
    let db = open_db()?;
    db.get(id_or_path)
}

pub fn gc_worktrees_mgmt(
    dry_run: bool,
    max_age_secs: Option<i64>,
    force: bool,
) -> Result<GcReport> {
    let db = open_db()?;
    let opts = GcOptions {
        max_age_secs,
        force,
        dry_run,
        ..Default::default()
    };
    fw_gc_worktrees(&db, &opts)
}

fn resolve_mgmt_path(id_or_path: &str) -> Result<std::path::PathBuf> {
    // DB lookup only: resolve_worktree_by_id_or_path canonicalizes and calls exists() on path misses
    // That hangs on a wedged NFS dest before salvage/clean/detach can run
    let db = open_db()?;
    if let Some(rec) = db.get(id_or_path)? {
        return Ok(rec.path);
    }
    Ok(std::path::PathBuf::from(id_or_path))
}

pub fn detach_worktree_mgmt(
    id_or_path: &str,
    allow_copy: bool,
) -> Result<xai_fast_worktree::DetachReply> {
    let path = resolve_mgmt_path(id_or_path)?;
    let client = xai_fast_worktree::NfsWorktreeClient::from_opts(
        &xai_fast_worktree::NfsWorktreeOpts::default(),
    );
    client.detach_worktree(&path, allow_copy)
}

pub fn salvage_worktree_mgmt(
    id_or_path: &str,
    out: &str,
) -> Result<xai_fast_worktree::SalvageReply> {
    let path = resolve_mgmt_path(id_or_path)?;
    let client = xai_fast_worktree::NfsWorktreeClient::from_opts(
        &xai_fast_worktree::NfsWorktreeOpts::default(),
    );
    match client.salvage_worktree(&path, std::path::Path::new(out)) {
        Ok(r) => Ok(r),
        Err(e) if e.to_string().contains("unreachable") => {
            xai_fast_worktree::local_salvage(&path, std::path::Path::new(out))
        }
        Err(e) => Err(e),
    }
}

pub fn clean_artifacts_mgmt(id_or_path: &str) -> Result<xai_fast_worktree::CleanArtifactsReply> {
    let path = resolve_mgmt_path(id_or_path)?;
    let client = xai_fast_worktree::NfsWorktreeClient::from_opts(
        &xai_fast_worktree::NfsWorktreeOpts::default(),
    );
    match client.clean_artifacts(&path) {
        Ok(r) => Ok(r),
        Err(e) if e.to_string().contains("unreachable") => {
            xai_fast_worktree::local_clean_artifacts(&path)
        }
        Err(e) => Err(e),
    }
}

/// Map settings to a resolve layer (shared by shell and workspace).
pub fn worktree_auto_gc_layer_from_settings(
    s: &xai_grok_config_types::WorktreeAutoGcSettings,
) -> WorktreeAutoGcLayer {
    use std::collections::BTreeMap;
    use xai_grok_config_types::WorktreeKindMaxAge;

    // Exhaustive destructure: a new settings field becomes a compile error here
    // Otherwise it would be a silently dropped knob on both the shell and workspace resolve paths
    let xai_grok_config_types::WorktreeAutoGcSettings {
        enabled,
        max_age_secs,
        min_interval_secs,
        dry_run,
        include_orphan_snapshots,
        max_age_by_kind,
        include_rebuild,
        rebuild_min_interval_secs,
    } = s;

    let max_age_by_kind = max_age_by_kind
        .as_ref()
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| {
                    let kind = WorktreeKind::from_str_opt(k)?;
                    let age = match v {
                        WorktreeKindMaxAge::Secs(n) => Some(*n),
                        WorktreeKindMaxAge::Never => None,
                    };
                    Some((kind, age))
                })
                .collect::<BTreeMap<_, _>>()
        })
        .unwrap_or_default();

    WorktreeAutoGcLayer {
        enabled: *enabled,
        max_age_secs: *max_age_secs,
        min_interval_secs: *min_interval_secs,
        dry_run: *dry_run,
        include_orphan_snapshots: *include_orphan_snapshots,
        max_age_by_kind,
        include_rebuild: *include_rebuild,
        rebuild_min_interval_secs: *rebuild_min_interval_secs,
    }
}

/// Load `$GROK_HOME/config.toml` through the shell's config pipeline and pull out `[worktree.auto_gc]`.
///
/// `xai_grok_config::load_config_file` is the same reader the shell uses (`$VAR` expansion, `[[version_overrides]]`,
/// redacted parse-error logging), so a table that the shell honors is honored here too.
/// Returns `None` when the file is unreadable or malformed, or the table is absent or fails to deserialize.
/// Takes `home` so the document-to-settings path is testable without touching `$GROK_HOME`.
fn load_local_worktree_auto_gc_settings(
    home: &Path,
) -> Option<xai_grok_config_types::WorktreeAutoGcSettings> {
    let root = xai_grok_config::load_config_file(&home.join(xai_grok_config::USER_CONFIG_FILENAME))
        .inspect_err(|error| {
            // The loader's error is already snippet-free, so it is safe to log
            tracing::debug!(%error, "config.toml did not load; skipping the local auto-GC opt-in");
        })
        .ok()?;
    worktree_auto_gc_settings_from_config(root)
}

/// Pull `[worktree.auto_gc]` out of an already-loaded `config.toml` document.
///
/// Returns `None` when the root or `worktree` is not a table, `auto_gc` is absent, or it fails to deserialize.
fn worktree_auto_gc_settings_from_config(
    mut root: toml::Value,
) -> Option<xai_grok_config_types::WorktreeAutoGcSettings> {
    let auto_gc = root
        .as_table_mut()?
        .remove("worktree")?
        .as_table_mut()?
        .remove("auto_gc")?;
    xai_grok_config_types::WorktreeAutoGcSettings::deserialize(auto_gc)
        .inspect_err(|error| {
            tracing::debug!(%error, "[worktree.auto_gc] did not deserialize; skipping the local auto-GC opt-in");
        })
        .ok()
}

/// Remote-blind (env and `$GROK_HOME/config.toml` only): opts in only when local `[worktree.auto_gc] enabled = true`, else returns `None`.
/// A forced dry-run would stamp the shared throttle and block the shell agent's remote-aware pass over the same DB, so skip instead.
///
/// An explicit local opt-in makes the local layer (over built-in defaults) win for this pass: remote `worktree_auto_gc`
/// knobs are not consulted, and a successful pass stamps the shared throttle, so the shell's remote-aware pass over the
/// same DB is skipped until `min_interval_secs` elapses. Users who opt in locally are choosing their local knobs over remote ones.
fn resolve_worktree_auto_gc_local_in(
    grok_home: &Path,
) -> Option<xai_fast_worktree::ResolvedWorktreeAutoGc> {
    let local = load_local_worktree_auto_gc_settings(grok_home);
    local_auto_gc_policy(local.as_ref())
}

/// Pure opt-in decision (no IO): `None` unless local config explicitly enables the pass.
/// Split out of `resolve_worktree_auto_gc_local_in` so the fail-safe is testable without touching `$GROK_HOME`.
fn local_auto_gc_policy(
    local: Option<&xai_grok_config_types::WorktreeAutoGcSettings>,
) -> Option<xai_fast_worktree::ResolvedWorktreeAutoGc> {
    // Without an explicit local opt-in, the remote-aware shell pass owns GC
    if !local.and_then(|s| s.enabled).unwrap_or(false) {
        return None;
    }
    let layer = local.map(worktree_auto_gc_layer_from_settings);
    Some(resolve_worktree_auto_gc_from_layers(layer.as_ref(), None))
}

/// Sync auto-GC for handle startup (caller must `spawn_blocking`).
pub fn run_auto_gc_best_effort() {
    match resolve_grok_home() {
        Ok(home) => run_auto_gc_best_effort_in(&home),
        Err(error) => tracing::debug!(%error, "auto worktree gc skipped at workspace startup"),
    }
}

/// [`run_auto_gc_best_effort`] reading `<grok_home>/config.toml` and `<grok_home>/worktrees.db`.
pub fn run_auto_gc_best_effort_in(grok_home: &Path) {
    let Some(policy) = resolve_worktree_auto_gc_local_in(grok_home) else {
        tracing::debug!("auto worktree gc skipped at workspace startup: no local opt-in");
        return;
    };
    if let Err(error) =
        WorktreeDb::open(grok_home).and_then(|db| xai_fast_worktree::maybe_auto_gc(&db, &policy))
    {
        tracing::warn!(%error, context = "workspace startup", "auto worktree gc failed");
    }
}

pub fn worktree_db_stats() -> Result<DbStats> {
    let db = open_db()?;
    db.stats()
}

pub fn worktree_db_rebuild() -> Result<xai_fast_worktree::RebuildReport> {
    let home = resolve_grok_home()?;
    let db = WorktreeDb::open(&home)?;
    rebuild_worktree_db(&db, &home)
}

pub fn worktree_db_path() -> Result<std::path::PathBuf> {
    let home = resolve_grok_home()?;
    Ok(WorktreeDb::resolve_db_path(&home))
}

/// Resolve an ID-or-path string to a worktree path via DB lookup, falling back to treating it as a filesystem path.
pub fn resolve_worktree_by_id_or_path(id_or_path: &str) -> Result<Option<std::path::PathBuf>> {
    let db = open_db()?;
    if let Some(rec) = db.get(id_or_path)? {
        return Ok(Some(rec.path));
    }
    let p = std::path::PathBuf::from(id_or_path);
    if p.exists() { Ok(Some(p)) } else { Ok(None) }
}

/// Build a deduplicated, deterministically-ordered list of candidate cwds for the same repository as `current_cwd`.
///
/// Order: exact cwd first, then main repo root (if different), then all tracked worktree paths for the same source repo, sorted alphabetically.
pub fn candidate_worktree_cwds_for_same_repo(current_cwd: &std::path::Path) -> Result<Vec<String>> {
    let main_root = find_main_repo_root_from_path(current_cwd)?;
    let db_records = match open_db() {
        Ok(db) => {
            let filter = xai_fast_worktree::ListFilter {
                source_repo: Some(main_root.clone()),
                include_dead: true,
                ..Default::default()
            };
            db.list(&filter).unwrap_or_default()
        }
        Err(_) => Vec::new(),
    };
    let fs_paths = scan_worktree_dirs_on_disk(&main_root);
    Ok(build_candidate_list(
        &current_cwd.to_string_lossy(),
        &main_root.to_string_lossy(),
        &db_records,
        &fs_paths,
    ))
}

/// Scan `~/.grok/worktrees/<repo_name>/` for subdirectories not tracked
/// in the DB. Returns a sorted list of absolute directory paths.
fn scan_worktree_dirs_on_disk(main_repo_root: &std::path::Path) -> Vec<String> {
    let base = worktree_base_dir(main_repo_root);
    let entries = match std::fs::read_dir(&base) {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };
    let mut paths: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| e.path().join(".git").exists())
        .filter_map(|e| {
            dunce::canonicalize(e.path())
                .ok()
                .and_then(|p| p.to_str().map(String::from))
        })
        .collect();
    paths.sort();
    paths
}

/// Pure logic for candidate list construction, separated so tests need no git repo or worktree DB.
/// Filesystem paths are a fallback for worktrees missing from the DB.
pub fn build_candidate_list(
    current_cwd: &str,
    main_repo_root: &str,
    db_records: &[xai_fast_worktree::WorktreeRecord],
    fs_paths: &[String],
) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut candidates = Vec::new();

    let mut add = |path: &str| {
        if !path.is_empty() && seen.insert(path.to_owned()) {
            candidates.push(path.to_owned());
        }
    };

    add(current_cwd);
    add(main_repo_root);

    let mut wt_paths: Vec<&str> = db_records
        .iter()
        .map(|r| r.path.to_str().unwrap_or_default())
        .collect();
    wt_paths.sort();
    for p in wt_paths {
        add(p);
    }

    for p in fs_paths {
        add(p);
    }
    candidates
}

