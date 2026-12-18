use super::actions::Effect;
use super::app_view::{ActiveView, AppView, SessionPickerEntry};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::Semaphore;
use xai_grok_foreign_sessions::{
    EnabledForeignSessionSources, ForeignSessionSummary, ForeignSessionTool, RecentForeignSession,
};
pub(crate) const RESUME_HINT_WINDOW: std::time::Duration = std::time::Duration::from_secs(10 * 60);
#[derive(Debug, Clone)]
pub(crate) struct ForeignResumeLaunch {
    token: u64,
    requested_cwd: PathBuf,
    canonical_cwd: Option<PathBuf>,
    hint: Option<RecentForeignSession>,
}
impl AppView {
    fn has_foreign_resume_startup_conflict(&self) -> bool {
        !self.deferred_startup.is_empty()
    }
    fn foreign_resume_launch_welcome(&self) -> bool {
        self.active_view == ActiveView::Welcome
            && self.auth_return_view.is_none()
            && self.only_unused_home_or_empty()
            && !self.chat_mode
            && !self.is_zdr_blocked()
            && self.pending_update_version.is_none()
    }
    fn pristine_foreign_resume_welcome(&self) -> bool {
        self.foreign_resume_launch_welcome() && !self.has_foreign_resume_startup_conflict()
    }
    fn foreign_resume_context_matches(&self, launch: &ForeignResumeLaunch) -> bool {
        self.foreign_resume_launch_welcome() && self.cwd == launch.requested_cwd
    }
    fn invalidate_foreign_resume_launch(&mut self) {
        self.foreign_resume_launch_generation =
            self.foreign_resume_launch_generation.wrapping_add(1);
        self.foreign_resume_launch = None;
    }
    pub(crate) fn begin_foreign_resume_detection(&mut self) -> Option<Effect> {
        let compat = self.foreign_session_compat;
        if self.foreign_resume_launch.is_some()
            || !(compat.claude || compat.codex || compat.cursor)
            || !self.pristine_foreign_resume_welcome()
        {
            return None;
        }
        self.foreign_resume_launch_generation =
            self.foreign_resume_launch_generation.wrapping_add(1);
        let token = self.foreign_resume_launch_generation;
        let requested_cwd = self.cwd.clone();
        self.foreign_resume_launch = Some(ForeignResumeLaunch {
            token,
            requested_cwd: requested_cwd.clone(),
            canonical_cwd: None,
            hint: None,
        });
        Some(Effect::CanonicalizeForeignResumeCwd {
            requested_cwd,
            launch_token: token,
        })
    }
    pub(crate) fn accept_foreign_resume_canonical_cwd(
        &mut self,
        token: u64,
        requested_cwd: &Path,
        canonical_cwd: Option<PathBuf>,
    ) -> bool {
        let matches_launch = self
            .foreign_resume_launch
            .as_ref()
            .is_some_and(|launch| launch.token == token && launch.requested_cwd == requested_cwd);
        if !matches_launch {
            return false;
        }
        let Some(canonical_cwd) = canonical_cwd.filter(|_| {
            self.pristine_foreign_resume_welcome()
                && self
                    .foreign_resume_launch
                    .as_ref()
                    .is_some_and(|launch| self.foreign_resume_context_matches(launch))
        }) else {
            self.invalidate_foreign_resume_launch();
            return false;
        };
        if let Some(launch) = self.foreign_resume_launch.as_mut() {
            launch.canonical_cwd = Some(canonical_cwd);
            true
        } else {
            false
        }
    }
    pub(crate) fn apply_foreign_resume_detection(
        &mut self,
        token: u64,
        canonical_cwd: &Path,
        hint: Option<RecentForeignSession>,
    ) {
        let matches_launch = self.foreign_resume_launch.as_ref().is_some_and(|launch| {
            launch.token == token && launch.canonical_cwd.as_deref() == Some(canonical_cwd)
        });
        if !matches_launch {
            return;
        }
        let Some(hint) = hint.filter(|_| {
            self.pristine_foreign_resume_welcome()
                && self
                    .foreign_resume_launch
                    .as_ref()
                    .is_some_and(|launch| self.foreign_resume_context_matches(launch))
        }) else {
            self.invalidate_foreign_resume_launch();
            return;
        };
        if let Some(launch) = self.foreign_resume_launch.as_mut() {
            launch.hint = Some(hint);
        }
    }
    pub(crate) fn foreign_resume_hint(&self) -> Option<&RecentForeignSession> {
        self.foreign_resume_launch
            .as_ref()
            .filter(|launch| self.foreign_resume_context_matches(launch))
            .and_then(|launch| launch.hint.as_ref())
    }
    pub(crate) fn take_foreign_resume_hint(&mut self) -> Option<RecentForeignSession> {
        let hint = self
            .foreign_resume_launch
            .as_ref()
            .filter(|launch| self.foreign_resume_context_matches(launch))
            .and_then(|launch| launch.hint.clone())?;
        self.invalidate_foreign_resume_launch();
        Some(hint)
    }
    pub(crate) fn reconcile_foreign_resume_launch(&mut self) {
        let invalid = self.foreign_resume_launch.as_ref().is_some_and(|launch| {
            !self.foreign_resume_context_matches(launch)
                || (launch.hint.is_none() && self.has_foreign_resume_startup_conflict())
        });
        if invalid {
            self.invalidate_foreign_resume_launch();
        }
    }
}
/// Opaque per-application coordinator for foreign session scans.
#[derive(Debug, Clone)]
pub struct ForeignScanCoordinator {
    inner: Arc<ForeignScanCoordinatorInner>,
}
#[derive(Debug)]
struct ForeignScanCoordinatorInner {
    latest_seq: Arc<AtomicU64>,
    semaphore: Arc<Semaphore>,
    abort_handle: Mutex<Option<tokio::task::AbortHandle>>,
}
impl Drop for ForeignScanCoordinatorInner {
    fn drop(&mut self) {
        if let Some(handle) = self.abort_handle.get_mut().take() {
            handle.abort();
        }
    }
}
impl Default for ForeignScanCoordinator {
    fn default() -> Self {
        Self {
            inner: Arc::new(ForeignScanCoordinatorInner {
                latest_seq: Arc::new(AtomicU64::new(0)),
                semaphore: Arc::new(Semaphore::new(1)),
                abort_handle: Mutex::new(None),
            }),
        }
    }
}
impl ForeignScanCoordinator {
    pub(crate) fn begin_request(&self, seq: u64) {
        self.inner.latest_seq.store(seq, Ordering::Release);
        if let Some(handle) = self.inner.abort_handle.lock().take() {
            handle.abort();
        }
    }
    pub(crate) fn install_abort_handle(&self, seq: u64, handle: tokio::task::AbortHandle) {
        if self.latest_seq() != seq {
            handle.abort();
            return;
        }
        if let Some(previous) = self.inner.abort_handle.lock().replace(handle) {
            previous.abort();
        }
    }
    pub(crate) fn latest_seq(&self) -> u64 {
        self.inner.latest_seq.load(Ordering::Acquire)
    }
    pub(crate) fn latest_seq_handle(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.inner.latest_seq)
    }
    pub(crate) fn semaphore(&self) -> Arc<Semaphore> {
        Arc::clone(&self.inner.semaphore)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ForeignPickerSource {
    Claude,
    Codex,
    Cursor,
}
impl ForeignPickerSource {
    const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Cursor];
    pub(crate) fn from_tool(tool: ForeignSessionTool) -> Self {
        match tool {
            ForeignSessionTool::Claude => Self::Claude,
            ForeignSessionTool::Codex => Self::Codex,
            ForeignSessionTool::Cursor => Self::Cursor,
        }
    }
    pub(crate) const fn tool(self) -> ForeignSessionTool {
        match self {
            Self::Claude => ForeignSessionTool::Claude,
            Self::Codex => ForeignSessionTool::Codex,
            Self::Cursor => ForeignSessionTool::Cursor,
        }
    }
    pub(crate) fn from_picker_source(source: &str) -> Option<Self> {
        match source {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "cursor" => Some(Self::Cursor),
            _ => None,
        }
    }
    pub(crate) const fn picker_source(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
        }
    }
    pub(crate) const fn display_label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
        }
    }
    const fn skill_name(self) -> &'static str {
        match self {
            Self::Claude => "resume-claude",
            Self::Codex => "resume-codex",
            Self::Cursor => "resume-cursor",
        }
    }
    fn compat_enabled(self, compat: EnabledForeignSessionSources) -> bool {
        match self {
            Self::Claude => compat.claude,
            Self::Codex => compat.codex,
            Self::Cursor => compat.cursor,
        }
    }
    fn set_enabled(self, enabled: &mut EnabledForeignSessionSources) {
        match self {
            Self::Claude => enabled.claude = true,
            Self::Codex => enabled.codex = true,
            Self::Cursor => enabled.cursor = true,
        }
    }
    pub(crate) fn resume_prompt(self, native_id: &str) -> String {
        format!("/{} {native_id}", self.skill_name())
    }
    fn skill_paths(self, grok_home: &Path) -> [PathBuf; 2] {
        let skill = self.skill_name();
        [
            grok_home
                .join("bundled")
                .join("skills")
                .join(skill)
                .join("SKILL.md"),
            grok_home.join("skills").join(skill).join("SKILL.md"),
        ]
    }
}
pub(crate) fn is_foreign_picker_source(source: &str) -> bool {
    ForeignPickerSource::from_picker_source(source).is_some()
}
pub(crate) fn badge_for_picker_source(source: &str) -> &'static str {
    match source {
        "conversation" => "chat",
        _ => ForeignPickerSource::from_picker_source(source)
            .map(ForeignPickerSource::picker_source)
            .unwrap_or(""),
    }
}
pub(crate) fn foreign_tool_display_label(tool: ForeignSessionTool) -> &'static str {
    ForeignPickerSource::from_tool(tool).display_label()
}
pub(crate) async fn gated_sources_async_with<F, Fut>(
    compat: EnabledForeignSessionSources,
    grok_home: &Path,
    mut metadata_exists: F,
) -> EnabledForeignSessionSources
where
    F: FnMut(PathBuf) -> Fut,
    Fut: Future<Output = bool>,
{
    let mut enabled = EnabledForeignSessionSources::default();
    for source in ForeignPickerSource::ALL {
        if !source.compat_enabled(compat) {
            continue;
        }
        let mut available = false;
        for path in source.skill_paths(grok_home) {
            if metadata_exists(path).await {
                available = true;
                break;
            }
        }
        if available {
            source.set_enabled(&mut enabled);
        }
    }
    enabled
}
pub(crate) async fn gated_sources_async(
    compat: EnabledForeignSessionSources,
    grok_home: &Path,
) -> EnabledForeignSessionSources {
    gated_sources_async_with(compat, grok_home, |path| async move {
        tokio::fs::metadata(path).await.is_ok()
    })
    .await
}
pub(crate) async fn with_gated_sources_async_with<F, Fut, W, WorkFut, T>(
    compat: EnabledForeignSessionSources,
    grok_home: &Path,
    metadata_exists: F,
    work: W,
) -> Option<T>
where
    F: FnMut(PathBuf) -> Fut,
    Fut: Future<Output = bool>,
    W: FnOnce(EnabledForeignSessionSources) -> WorkFut,
    WorkFut: Future<Output = T>,
{
    let enabled = gated_sources_async_with(compat, grok_home, metadata_exists).await;
    if !(enabled.claude || enabled.codex || enabled.cursor) {
        return None;
    }
    Some(work(enabled).await)
}
pub(crate) async fn with_gated_sources_async<W, WorkFut, T>(
    compat: EnabledForeignSessionSources,
    grok_home: &Path,
    work: W,
) -> Option<T>
where
    W: FnOnce(EnabledForeignSessionSources) -> WorkFut,
    WorkFut: Future<Output = T>,
{
    with_gated_sources_async_with(
        compat,
        grok_home,
        |path| async move { tokio::fs::metadata(path).await.is_ok() },
        work,
    )
    .await
}
pub(crate) fn scan_effect(
    cwd: &Path,
    compat: EnabledForeignSessionSources,
    grok_home: &Path,
    coordinator: ForeignScanCoordinator,
    seq: u64,
) -> Option<Effect> {
    coordinator.begin_request(seq);
    (compat.claude || compat.codex || compat.cursor).then(|| Effect::ScanForeignSessions {
        cwd: cwd.to_path_buf(),
        compat,
        grok_home: grok_home.to_path_buf(),
        coordinator,
        seq,
    })
}
pub(crate) fn map_summary(summary: ForeignSessionSummary) -> SessionPickerEntry {
    let source = ForeignPickerSource::from_tool(summary.tool);
    let updated_at = chrono::DateTime::<chrono::Utc>::from(summary.updated_at);
    let cwd = summary.cwd.to_string_lossy().into_owned();
    SessionPickerEntry {
        id: summary.native_id,
        summary: summary.title,
        updated_at,
        created_at: updated_at,
        cwd: cwd.clone(),
        hostname: None,
        source: source.picker_source().to_owned(),
        model_id: None,
        num_messages: 0,
        last_active_at: Some(updated_at),
        branch: summary.branch,
        repo_name: crate::views::session_picker::repo_name_from_cwd(&cwd),
        worktree_label: None,
        last_turn_summary: None,
        last_recap: None,
        session_kind: None,
        card_detail: None,
    }
}
fn entry_recency(entry: &SessionPickerEntry) -> chrono::DateTime<chrono::Utc> {
    entry.last_active_at.unwrap_or(entry.updated_at)
}
fn sort_picker_entries(entries: &mut [SessionPickerEntry]) {
    entries.sort_by(|left, right| {
        entry_recency(right)
            .cmp(&entry_recency(left))
            .then_with(|| {
                match (
                    ForeignPickerSource::from_picker_source(&left.source),
                    ForeignPickerSource::from_picker_source(&right.source),
                ) {
                    (None, None) => std::cmp::Ordering::Equal,
                    (None, Some(_)) => std::cmp::Ordering::Less,
                    (Some(_), None) => std::cmp::Ordering::Greater,
                    (Some(left_source), Some(right_source)) => left_source
                        .cmp(&right_source)
                        .then_with(|| left.id.cmp(&right.id)),
                }
            })
    });
}
pub(crate) fn replace_foreign_entries(
    entries: &mut Option<Vec<SessionPickerEntry>>,
    mut foreign: Vec<SessionPickerEntry>,
) {
    foreign.retain(|entry| is_foreign_picker_source(&entry.source));
    sort_picker_entries(&mut foreign);
    let mut seen = HashSet::new();
    foreign.retain(|entry| seen.insert((entry.source.clone(), entry.id.clone())));
    let mut merged = entries.take().unwrap_or_default();
    merged.retain(|entry| !is_foreign_picker_source(&entry.source));
    let has_foreign = !foreign.is_empty();
    merged.extend(foreign);
    if has_foreign {
        sort_picker_entries(&mut merged);
    }
    *entries = (!merged.is_empty()).then_some(merged);
}
pub(crate) fn replace_native_entries(
    entries: &mut Option<Vec<SessionPickerEntry>>,
    mut native: Vec<SessionPickerEntry>,
) {
    let foreign: Vec<_> = entries
        .take()
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| is_foreign_picker_source(&entry.source))
        .collect();
    if foreign.is_empty() {
        *entries = (!native.is_empty()).then_some(native);
        return;
    }
    native.extend(foreign);
    sort_picker_entries(&mut native);
    *entries = (!native.is_empty()).then_some(native);
}
