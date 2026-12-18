//! Dashboard rows: classification, build, filter, sort.
use super::state::{DashboardRowId, Filter, RowState};
use crate::app::agent::AgentId;
use crate::app::agent_view::AgentView;
use crate::app::roster::{RosterActivity, RosterEntry};
use crate::views::dashboard::row_activity::{
    has_live_parent_activity, live_work_badges, top_level_activity, top_level_secondary_line,
};
use indexmap::IndexMap;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Instant, SystemTime};
/// Title prefix for a session that has no name / generated title / prompt yet.
/// [`RowTitle::render_wide`](crate::views::dashboard::row_title::RowTitle::render_wide) paints the trailing ` #<id>` suffix dimly.
pub(crate) const NEW_SESSION_LABEL: &str = "New session";
/// A single row in the dashboard. Built per-frame from `app.agents`.
#[derive(Debug, Clone)]
pub struct DashboardRow {
    /// The row's identity on the dashboard, which a loaded saved session replaces.
    pub id: DashboardRowId,
    /// Unlike the row id, this stays the same when a saved session is loaded.
    pub session_id: Option<String>,
    /// Display label (e.g. `"implementer · fix login bug"`).
    pub label: String,
    /// Right-of-label subtitle painted after a ` · ` separator in dim text (e.g. `"xai my-branch-2 worktree"`).
    /// `None` when the row has no repo / branch context worth showing.
    pub subtitle: Option<String>,
    /// Coarse state used for grouping.
    pub state: RowState,
    /// Activity summary (e.g. `"Running: cargo test"`). `None` when idle or finished.
    pub activity: Option<String>,
    /// Secondary dim line painted directly below the title row.
    /// Holds the last tool call, the last assistant message, or (for `NeedsInput`) a "Pending: …" preview of the front-most permission request.
    /// `None` collapses the row to a single line (e.g. very recently created with no activity yet).
    pub secondary_line: Option<String>,
    /// Working directory display string (already compacted to `~/...`).
    pub cwd_display: String,
    /// Raw location for downstream filter / grouping consumers, the same one `cwd_display` shows.
    pub cwd: PathBuf,
    /// Wall-clock moment of the row's last change. A wall-clock [`SystemTime`]: roster timestamps can
    /// predate this process, even the machine's boot, which an [`Instant`] cannot represent.
    pub last_change_at: SystemTime,
    /// True when this row is pinned (always floats above non-pinned).
    pub pinned: bool,
    /// Optional row badges (e.g. `worktree`, `needs-input`).
    pub badges: Vec<RowBadge>,
    /// Context window usage percent, when known. Drives the mini gauge.
    pub context_pct: Option<u8>,
}
/// Compact badge rendered next to the label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowBadge {
    Worktree,
    NeedsInput,
    Subagents(usize),
    Tasks(usize),
    Watchers(usize),
    Workflows(usize),
    Pinned,
    Failed,
}
impl RowBadge {
    pub fn label(self) -> &'static str {
        match self {
            Self::Worktree => "worktree",
            Self::NeedsInput => "needs-input",
            Self::Subagents(_) => "subagents",
            Self::Tasks(_) => "tasks",
            Self::Watchers(_) => "watchers",
            Self::Workflows(_) => "workflows",
            Self::Pinned => "pinned",
            Self::Failed => "failed",
        }
    }
}
/// Process-wide fallback anchor for the age column when an agent lacks both `turn_started_at` and `last_active_at`.
/// Rare: `AgentView::new` always stamps the latter, but a future caller could omit it.
/// Initialised lazily on first call so the fallback stays frozen instead of re-anchoring every frame.
fn fallback_epoch() -> Instant {
    static FALLBACK: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *FALLBACK.get_or_init(Instant::now)
}
/// It appends "roster-only" rows for leader sessions this client is not locally attached to (the
/// FleetView dashboard). Only top-level agents and roster sessions appear (see [`build_local_rows`]).
pub fn build_rows_with_roster(
    agents: &IndexMap<AgentId, AgentView>,
    pinned: &std::collections::BTreeSet<DashboardRowId>,
    reorder: &[DashboardRowId],
    grouping: super::state::Grouping,
    filter: &Filter,
    home: Option<&str>,
    roster: &[RosterEntry],
) -> Vec<DashboardRow> {
    let mut rows = build_local_rows(agents, pinned, home);
    append_roster_rows(&mut rows, roster, agents, pinned, home);
    apply_filter(&mut rows, filter, home);
    sort_rows(&mut rows, grouping, reorder);
    rows
}
pub(crate) fn workspace_member_is_pinned(member: &xai_grok_dashboard_store::Member) -> bool {
    member.pin_rank.is_some()
}
#[derive(Clone, Copy, Default)]
pub(crate) struct WorkspaceRowInputs<'a> {
    /// `None` until the store snapshot has loaded, or when the store failed to open.
    pub workspace: Option<&'a crate::app::workspace_layout::WorkspaceView>,
    /// Live top-level agents with no committed member yet; `crate::app::workspace_sync` decides which qualify.
    pub provisional: &'a [AgentId],
}
impl WorkspaceRowInputs<'_> {
    pub fn grouping(&self) -> super::state::Grouping {
        self.workspace
            .map_or(super::state::Grouping::State, |view| view.grouping.into())
    }
}
/// The store is authoritative for membership, layout, and sessions this process has not loaded.
pub(crate) fn build_rows_with_workspace(
    agents: &IndexMap<AgentId, AgentView>,
    inputs: WorkspaceRowInputs<'_>,
    filter: &Filter,
    home: Option<&str>,
) -> Vec<DashboardRow> {
    let live_by_session: HashMap<&str, (AgentId, &AgentView)> = agents
        .iter()
        .filter_map(|(id, agent)| {
            agent
                .session
                .session_id
                .as_ref()
                .map(|session_id| (session_id.0.as_ref(), (*id, agent)))
        })
        .collect();
    let reorder = inputs
        .workspace
        .map(|workspace| workspace.manual_order())
        .unwrap_or_default()
        .into_iter()
        .map(|key| {
            live_by_session.get(key.session_id.as_ref()).map_or_else(
                || DashboardRowId::Workspace {
                    session_id: key.session_id.to_string(),
                },
                |(id, _)| DashboardRowId::TopLevel(*id),
            )
        })
        .collect::<Vec<_>>();
    let mut rows = inputs
        .workspace
        .into_iter()
        .flat_map(|workspace| workspace.members.iter())
        .filter(|member| matches!(member.kind, xai_grok_dashboard_store::MemberKind::Build))
        .filter_map(|member| {
            let live = live_by_session.get(member.session_id.as_ref()).copied();
            let is_pinned = workspace_member_is_pinned(member);
            if !workspace_member_is_visible(member, live.map(|(_, agent)| agent), is_pinned) {
                return None;
            }
            if let Some((id, agent)) = live {
                return Some(top_level_row(id, agent, is_pinned, home));
            }
            Some(workspace_member_row(member, is_pinned, home))
        })
        .collect::<Vec<_>>();
    rows.extend(inputs.provisional.iter().filter_map(|id| {
        let agent = agents.get(id)?;
        if is_empty_idle_top_level(agent) {
            return None;
        }
        Some(top_level_row(*id, agent, false, home))
    }));
    apply_filter(&mut rows, filter, home);
    sort_rows(&mut rows, inputs.grouping(), &reorder);
    rows
}
pub(crate) fn workspace_member_is_visible(
    member: &xai_grok_dashboard_store::Member,
    live_agent: Option<&AgentView>,
    pinned: bool,
) -> bool {
    if !matches!(member.kind, xai_grok_dashboard_store::MemberKind::Build) {
        return false;
    }
    if pinned {
        return true;
    }
    match live_agent {
        Some(agent) => !is_empty_idle_top_level(agent),
        None => workspace_member_has_content(member),
    }
}
fn workspace_member_has_content(member: &xai_grok_dashboard_store::Member) -> bool {
    let has_text = |value: Option<&str>| value.is_some_and(|text| !text.trim().is_empty());
    has_text(member.title.as_deref()) || has_text(member.last_turn_summary.as_deref())
}
fn workspace_member_row(
    member: &xai_grok_dashboard_store::Member,
    pinned: bool,
    home: Option<&str>,
) -> DashboardRow {
    let session_id = member.session_id.as_ref();
    let cwd = member
        .cwd
        .as_deref()
        .filter(|cwd| !cwd.is_empty())
        .map(PathBuf::from)
        .unwrap_or_default();
    let label = member
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(sanitize)
        .or_else(|| {
            cwd.file_name()
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .map(sanitize)
        })
        .unwrap_or_else(|| sanitize(session_id));
    let mut badges = Vec::new();
    if member.is_worktree {
        badges.push(RowBadge::Worktree);
    }
    if pinned {
        badges.push(RowBadge::Pinned);
    }
    DashboardRow {
        id: DashboardRowId::Workspace {
            session_id: session_id.to_owned(),
        },
        session_id: Some(session_id.to_owned()),
        label,
        subtitle: None,
        state: RowState::Idle,
        activity: None,
        secondary_line: member
            .last_turn_summary
            .as_deref()
            .or(member.model.as_deref())
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(sanitize),
        cwd_display: if cwd.as_os_str().is_empty() {
            String::new()
        } else {
            super::state::compact_cwd(&cwd, home)
        },
        cwd,
        last_change_at: crate::util::system_time_from_unix_ms(member.last_change_unix_ms),
        pinned,
        badges,
        context_pct: None,
    }
}
/// Build the local-agent rows WITHOUT applying filter or sort. [`build_rows_with_roster`] appends
/// roster rows on top.
fn build_local_rows(
    agents: &IndexMap<AgentId, AgentView>,
    pinned: &std::collections::BTreeSet<DashboardRowId>,
    home: Option<&str>,
) -> Vec<DashboardRow> {
    let mut rows = Vec::new();
    for (id, agent) in agents.iter() {
        let top_id = DashboardRowId::TopLevel(*id);
        if is_empty_idle_top_level(agent) && !pinned.contains(&top_id) {
            continue;
        }
        rows.push(top_level_row(*id, agent, pinned.contains(&top_id), home));
    }
    rows
}
/// Map a leader [`RosterActivity`] to the dashboard's coarse [`RowState`].
/// Public so the dispatcher can gate roster-row deletion through the same `RowState::allows_delete` predicate the renderer paints `[✗]` with.
pub fn roster_activity_to_state(activity: RosterActivity) -> RowState {
    match activity {
        RosterActivity::Working => RowState::Working,
        RosterActivity::NeedsInput => RowState::NeedsInput,
        RosterActivity::Idle | RosterActivity::Dormant => RowState::Inactive,
        RosterActivity::Completed => RowState::Completed,
        RosterActivity::Dead => RowState::Failed,
    }
}
/// Append "roster-only" rows for leader sessions not represented by a local `AgentView`.
/// Skips any roster entry whose `session_id` already matches a locally-attached agent (those carry richer data via [`build_local_rows`]).
fn append_roster_rows(
    rows: &mut Vec<DashboardRow>,
    roster: &[RosterEntry],
    agents: &IndexMap<AgentId, AgentView>,
    pinned: &std::collections::BTreeSet<DashboardRowId>,
    home: Option<&str>,
) {
    if roster.is_empty() {
        return;
    }
    let local_ids: std::collections::HashSet<&str> = agents
        .values()
        .filter_map(|a| a.session.session_id.as_ref().map(|s| s.0.as_ref()))
        .collect();
    for entry in roster {
        if local_ids.contains(entry.session_id.as_str()) {
            continue;
        }
        let id = DashboardRowId::Roster {
            session_id: entry.session_id.clone(),
        };
        let has_title = entry
            .title
            .as_deref()
            .map(str::trim)
            .is_some_and(|t| !t.is_empty());
        let active = matches!(
            entry.activity,
            RosterActivity::Working | RosterActivity::NeedsInput
        );
        if !has_title && !active && !pinned.contains(&id) {
            continue;
        }
        let cwd = PathBuf::from(&entry.cwd);
        let label = entry
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(sanitize)
            .or_else(|| {
                cwd.file_name()
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty())
                    .map(sanitize)
            })
            .unwrap_or_else(|| sanitize(&entry.session_id));
        let state = roster_activity_to_state(entry.activity);
        let activity = match state {
            RowState::NeedsInput => Some("Awaiting input".to_string()),
            RowState::Working => Some("Working".to_string()),
            _ => None,
        };
        let mut badges = Vec::new();
        if entry.is_worktree {
            badges.push(RowBadge::Worktree);
        }
        if entry.activity == RosterActivity::NeedsInput {
            badges.push(RowBadge::NeedsInput);
        }
        let cwd_display = super::state::compact_cwd(&cwd, home);
        let is_pinned = pinned.contains(&id);
        let subtitle = None;
        rows.push(DashboardRow {
            id,
            session_id: Some(entry.session_id.clone()),
            label,
            subtitle,
            state,
            activity,
            secondary_line: entry
                .last_turn_summary
                .as_deref()
                .or(entry.model_id.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(sanitize),
            cwd_display,
            cwd,
            last_change_at: crate::util::system_time_from_unix_ms(entry.last_change_unix_ms),
            pinned: is_pinned,
            badges,
            context_pct: None,
        });
    }
}
/// Classify a top-level agent. A row in `AgentState::CommandRunning { Compact, .. }` is therefore
/// "Working" and its activity label reads `Compacting`. Each is ongoing, user-dispatched work, and
/// monitors and loops can wake the agent for a fresh turn, so the agent isn't meaningfully idle.
pub fn classify_top_level(agent: &AgentView) -> RowState {
    if !agent.permission_queue.is_empty() || agent.question_view.is_some() {
        return RowState::NeedsInput;
    }
    if has_live_parent_activity(agent) {
        return RowState::Working;
    }
    if has_background_work(agent) {
        return RowState::Working;
    }
    RowState::Idle
}
/// Whether `agent` has live background work that keeps it out of the `Idle` group even when its
/// turn is idle.
pub fn has_background_work(agent: &AgentView) -> bool {
    agent
        .session
        .bg_tasks
        .values()
        .any(|t| t.status == crate::app::agent::BgTaskStatus::Running)
        || !agent.session.scheduled_tasks.is_empty()
}
/// Sanitise every string derived from backend / model-controlled content before returning.
/// The dashboard's renderer paints raw via `set_string`, which preserves embedded escape sequences in the ratatui buffer.
pub(crate) fn sanitize(s: &str) -> String {
    crate::views::session_title::sanitize_display_text(s).into_owned()
}
/// Whether a top-level agent has no real conversation yet. These are the exact conditions under
/// which [`top_level_label`] falls back to `New session #<id>`. A session created on pager launch
/// carries only the system prompt and injected `<system-reminder>` context.
fn is_empty_top_level(agent: &AgentView) -> bool {
    let has_text = |s: Option<&str>| s.map(str::trim).is_some_and(|t| !t.is_empty());
    if has_text(agent.display_name.as_deref()) {
        return false;
    }
    if has_text(agent.generated_session_title.as_deref()) {
        return false;
    }
    if !agent.session.pending_prompts.is_empty() {
        return false;
    }
    if !agent.subagent_sessions.is_empty() || !agent.session.bg_tasks.is_empty() {
        return false;
    }
    if super::peek::extract_first_user_message(agent).is_some() {
        return false;
    }
    true
}
pub(crate) fn is_empty_idle_top_level(agent: &AgentView) -> bool {
    is_empty_top_level(agent)
        && !matches!(
            classify_top_level(agent),
            RowState::Working | RowState::NeedsInput
        )
}
fn top_level_label(agent: &AgentView) -> String {
    if let Some(name) = agent.display_name.as_deref() {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return sanitize(trimmed);
        }
    }
    if let Some(title) = agent.generated_session_title.as_deref() {
        let trimmed = title.trim();
        if !trimmed.is_empty() {
            return sanitize(trimmed);
        }
    }
    if let Some(first) = agent.session.pending_prompts.front() {
        let preview: String = first.text.trim().chars().take(30).collect();
        if !preview.is_empty() {
            return sanitize(&preview);
        }
    }
    if let Some(first_msg) = super::peek::extract_first_user_message(agent) {
        let preview: String = first_msg.chars().take(30).collect();
        if !preview.is_empty() {
            return preview;
        }
    }
    if let Some(sid) = agent.session.session_id.as_ref() {
        let short: String = sid.0.chars().take(8).collect();
        return format!("{NEW_SESSION_LABEL} #{short}");
    }
    NEW_SESSION_LABEL.to_string()
}
fn top_level_row(id: AgentId, agent: &AgentView, pinned: bool, home: Option<&str>) -> DashboardRow {
    let state = classify_top_level(agent);
    let label = top_level_label(agent);
    let subtitle = top_level_subtitle(agent);
    let activity = top_level_activity(agent, state);
    let secondary_line = top_level_secondary_line(agent, state, activity.as_deref());
    let last_change_at = top_level_last_change_at(agent, state);
    let mut badges = Vec::new();
    let local_worktree = agent.is_worktree;
    if local_worktree {
        badges.push(RowBadge::Worktree);
    }
    if state == RowState::NeedsInput {
        badges.push(RowBadge::NeedsInput);
    }
    badges.extend(live_work_badges(agent));
    if pinned {
        badges.push(RowBadge::Pinned);
    }
    let cwd_display = super::state::compact_cwd(agent.location_path(), home);
    DashboardRow {
        id: DashboardRowId::TopLevel(id),
        session_id: agent.session.session_id.as_ref().map(|id| id.0.to_string()),
        label,
        subtitle,
        state,
        activity,
        secondary_line,
        cwd_display,
        cwd: agent.location_path().to_path_buf(),
        last_change_at,
        pinned,
        badges,
        context_pct: agent.context_state.as_ref().map(|c| c.usage_pct),
    }
}
/// Wall-clock anchor used by both dashboard rows and workspace metadata sync.
pub(crate) fn top_level_last_change_at(agent: &AgentView, state: RowState) -> SystemTime {
    let anchor: Instant = match state {
        RowState::Working => agent
            .turn_started_at
            .or(agent.last_active_at)
            .unwrap_or_else(fallback_epoch),
        RowState::NeedsInput
        | RowState::Idle
        | RowState::Inactive
        | RowState::Completed
        | RowState::Failed => agent.last_active_at.unwrap_or_else(fallback_epoch),
    };
    crate::util::system_time_from_instant(anchor)
}
/// Basename of a directory (the leaf folder name), or `None` for the filesystem root / an empty path.
fn cwd_basename(cwd: &std::path::Path) -> Option<String> {
    cwd.file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_string())
}
/// The branch shown is therefore the latest, not a stale notification value.
fn top_level_subtitle(agent: &AgentView) -> Option<String> {
    let lazy = crate::git_info::cwd_git_info_lazy(&agent.session.cwd);
    let trimmed = |s: &str| {
        let t = s.trim();
        (!t.is_empty()).then(|| t.to_string())
    };
    let branch = agent
        .current_branch
        .as_deref()
        .and_then(trimmed)
        .or_else(|| {
            lazy.as_ref()
                .and_then(|i| i.branch.as_deref())
                .and_then(trimmed)
        });
    let is_worktree = agent.is_worktree || lazy.as_ref().is_some_and(|i| i.is_worktree);
    let location = if is_worktree {
        agent
            .worktree_label
            .as_deref()
            .and_then(trimmed)
            .or_else(|| {
                lazy.as_ref()
                    .and_then(|i| i.worktree_label.as_deref())
                    .and_then(trimmed)
            })
            .or_else(|| cwd_basename(&agent.session.cwd))
    } else {
        cwd_basename(&agent.session.cwd)
    };
    let mut parts: Vec<String> = Vec::new();
    if let Some(b) = branch {
        parts.push(sanitize(&b));
    }
    if let Some(loc) = location {
        parts.push(sanitize(&loc));
    }
    if parts.is_empty() {
        return None;
    }
    if is_worktree {
        parts.push("worktree".to_string());
    }
    Some(parts.join(" "))
}
/// Apply a filter to the list in place.
///
/// Needle is lowercased once outside `retain` instead of per-row, so a 100-row list doesn't allocate 100 fresh lowercase Strings per keystroke.
pub fn apply_filter(rows: &mut Vec<DashboardRow>, filter: &Filter, _home: Option<&str>) {
    if matches!(filter, Filter::None) {
        return;
    }
    let needle_lower: Option<String> = match filter {
        Filter::Agent(s) | Filter::Substring(s) => Some(s.to_lowercase()),
        _ => None,
    };
    rows.retain(|r| match filter {
        Filter::None => true,
        Filter::Agent(_) => {
            let n = needle_lower.as_deref().unwrap_or("");
            r.label.to_lowercase().contains(n)
        }
        Filter::State(rs) => r.state == *rs,
        Filter::Substring(_) => {
            let n = needle_lower.as_deref().unwrap_or("");
            if n.is_empty() {
                return true;
            }
            r.label.to_lowercase().contains(n) || r.cwd_display.to_lowercase().contains(n)
        }
    });
}
/// Pinned rows keep manual order across activity and grouping changes.
/// Unpinned rows reorder only within their state or directory group.
pub fn sort_rows(
    rows: &mut [DashboardRow],
    grouping: super::state::Grouping,
    reorder: &[DashboardRowId],
) {
    use super::state::Grouping;
    match grouping {
        Grouping::State => sort_within_groups(rows, reorder),
        Grouping::Directory => sort_within_directory_groups(rows, reorder),
    }
}
fn sort_within_groups(rows: &mut [DashboardRow], reorder: &[DashboardRowId]) {
    let mut keyed: Vec<(RowKey, DashboardRow)> = rows
        .iter()
        .cloned()
        .map(|row| {
            let key = row_key(&row, reorder);
            (key, row)
        })
        .collect();
    keyed.sort_by(|(left, _), (right, _)| sort_row_key(left, right, true));
    for (slot, (_, row)) in rows.iter_mut().zip(keyed) {
        *slot = row;
    }
}
fn sort_within_directory_groups(rows: &mut [DashboardRow], reorder: &[DashboardRowId]) {
    let mut keyed: Vec<(String, RowKey, DashboardRow)> = rows
        .iter()
        .cloned()
        .map(|row| {
            let cwd = row.cwd_display.clone();
            let key = row_key(&row, reorder);
            (cwd, key, row)
        })
        .collect();
    keyed.sort_by(|(left_cwd, left, _), (right_cwd, right, _)| {
        if left.pinned || right.pinned {
            return sort_row_key(left, right, false);
        }
        left_cwd
            .cmp(right_cwd)
            .then_with(|| sort_row_key(left, right, false))
    });
    for (slot, (_, _, row)) in rows.iter_mut().zip(keyed) {
        *slot = row;
    }
}
fn row_key(row: &DashboardRow, reorder: &[DashboardRowId]) -> RowKey {
    RowKey {
        pinned: row.pinned,
        state: row.state.group_priority(),
        last_change_at: row.last_change_at,
        reorder_idx: reorder.iter().position(|id| *id == row.id),
        session_id: row.session_id.clone(),
        id: row.id.clone(),
    }
}
#[derive(Debug, Clone)]
struct RowKey {
    pinned: bool,
    state: u8,
    last_change_at: SystemTime,
    reorder_idx: Option<usize>,
    session_id: Option<String>,
    /// Final tiebreak: when every other field is equal, fall back to the row id so the order is deterministic across rebuilds.
    /// This avoids relying on `sort_by`'s stable-on-equal pass-through.
    id: DashboardRowId,
}
/// `state_before_reorder` restricts manual ordering of unpinned rows to the same state.
fn sort_row_key(a: &RowKey, b: &RowKey, state_before_reorder: bool) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if a.pinned != b.pinned {
        return b.pinned.cmp(&a.pinned);
    }
    let by_reorder = |a: &RowKey, b: &RowKey| match (a.reorder_idx, b.reorder_idx) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    };
    if a.pinned {
        return by_reorder(a, b)
            .then_with(|| a.session_id.cmp(&b.session_id))
            .then_with(|| a.id.cmp(&b.id));
    }
    let by_state = |a: &RowKey, b: &RowKey| b.state.cmp(&a.state);
    if state_before_reorder {
        if a.state != b.state {
            return by_state(a, b);
        }
        match by_reorder(a, b) {
            Ordering::Equal => {}
            ord => return ord,
        }
    } else {
        match by_reorder(a, b) {
            Ordering::Equal => {}
            ord => return ord,
        }
        if a.state != b.state {
            return by_state(a, b);
        }
    }
    b.last_change_at
        .cmp(&a.last_change_at)
        .then_with(|| a.id.cmp(&b.id))
}
