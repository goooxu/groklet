//! Disabled Dashboard dispatchers stub (Dashboard removed in this lightweight build).

#![allow(dead_code, unused_variables)]

use crate::app::actions::Effect;
use crate::app::agent_view::AgentView;
use crate::app::app_view::AppView;
use crate::views::dashboard::{DashboardRowId, DashboardStopAction, Focusable, SessionIdResolver};

pub(super) fn rebind_workspace_identities(_app: &mut AppView, _old: &SessionIdResolver) {}

pub(super) struct WorkspaceIdentityRebind;

impl WorkspaceIdentityRebind {
    pub(super) fn capture(_app: &AppView) -> Self {
        Self
    }

    pub(super) fn apply(self, _app: &mut AppView) {}

    #[cfg(test)]
    pub(super) fn is_active(&self) -> bool {
        false
    }
}

pub(super) fn ensure_dashboard_state(_app: &mut AppView) {}

pub(super) fn dispatch_open_dashboard(app: &mut AppView) -> Vec<Effect> {
    app.show_toast("Dashboard is disabled in this lightweight build.");
    vec![]
}

pub(super) fn dispatch_exit_dashboard(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_open_session_picker(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_close_session_picker(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_pick_session(_app: &mut AppView, _index: usize) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_attach(_app: &mut AppView, _id: DashboardRowId) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_overlay_exit(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_overlay_stop(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_toggle_worktree(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_toggle_auto_approve(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_create_new_agent_with_detail(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_open_shortcuts_help(_app: &mut AppView) {}

pub(super) fn dispatch_dashboard_open_location_picker(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_change_location(_app: &mut AppView, _input: String) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_confirm_worktree(
    _app: &mut AppView,
    _label: Option<String>,
) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_overlay_cycle(_app: &mut AppView, _delta: i32) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_dispatch(
    _app: &mut AppView,
    _text: String,
    _attach: bool,
) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_dispatch_slash(_app: &mut AppView, _text: String) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_peek_cycle_mode(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_peek_reply(
    _app: &mut AppView,
    _row: DashboardRowId,
    _text: String,
    _attach: bool,
) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_toggle_pin(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_begin_rename(_app: &mut AppView) {}

pub(super) fn dispatch_dashboard_commit_rename(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dashboard_focusables(_app: &AppView) -> Vec<Focusable> {
    Vec::new()
}

pub(super) fn dashboard_neighbor_row(_app: &AppView, _row: &DashboardRowId) -> Option<DashboardRowId> {
    None
}

pub(super) fn dispatch_dashboard_stop(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DashboardStopReadiness {
    Archiveable,
    LocallyClosable,
    Stoppable,
    Busy,
}

impl DashboardStopReadiness {
    pub(crate) fn can_close(self) -> bool {
        matches!(self, Self::Archiveable | Self::LocallyClosable)
    }

    pub(crate) fn action(self) -> DashboardStopAction {
        match self {
            Self::Archiveable => DashboardStopAction::Archive,
            Self::LocallyClosable => DashboardStopAction::Close,
            Self::Stoppable | Self::Busy => DashboardStopAction::Stop,
        }
    }
}

pub(crate) fn dashboard_stop_readiness(_agent: &AgentView) -> DashboardStopReadiness {
    DashboardStopReadiness::LocallyClosable
}

pub(super) fn dispatch_dashboard_delete(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_toggle_grouping(_app: &mut AppView) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_select(_app: &mut AppView, _next: bool) {}

pub(super) fn dispatch_dashboard_reorder(_app: &mut AppView, _up: bool) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_permission_select(
    _app: &mut AppView,
    _row: DashboardRowId,
    _request_id: usize,
    _option_id: agent_client_protocol::PermissionOptionId,
) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_permission_followup(
    _app: &mut AppView,
    _row: DashboardRowId,
    _request_id: usize,
    _text: String,
) -> Vec<Effect> {
    vec![]
}

pub(super) fn dispatch_dashboard_question_answer(
    _app: &mut AppView,
    _row: DashboardRowId,
    _option_idx: Option<usize>,
    _freeform: String,
) -> Vec<Effect> {
    vec![]
}
