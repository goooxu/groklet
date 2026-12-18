//! Disabled dashboard renderer stub (dashboard UI stripped).

#![allow(dead_code, unused_imports, unused_variables)]

use indexmap::IndexMap;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::chrome::HeaderUpgradeCta;
use super::row::DashboardRow;
use super::state::{DashboardState, Filter, Focusable, Grouping, SectionKey};
use crate::app::agent::AgentId;
use crate::app::agent_view::AgentView;
use crate::theme::Theme;

pub const MAX_VISIBLE_IDLE: usize = 8;

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_dashboard(
    _buf: &mut Buffer,
    area: Rect,
    state: &mut DashboardState,
    _agents: &mut IndexMap<AgentId, AgentView>,
    _registry: &crate::actions::ActionRegistry,
    _pending_hint: Option<crate::views::shortcuts_bar::PendingHint>,
    _roster: &[crate::app::roster::RosterEntry],
    _workspace_dashboard_enabled: bool,
    _row_inputs: super::row::WorkspaceRowInputs<'_>,
    _dashboard_session_picker: Option<
        &mut crate::views::session_picker_surface::SessionPickerSurface,
    >,
    _dashboard_sessions_loading: bool,
    _upgrade_cta: Option<HeaderUpgradeCta<'_>>,
    _credit_balance: Option<&crate::views::credit_bar::CreditBalance>,
) -> Option<(u16, u16)> {
    state.last_area = area;
    None
}

pub(crate) fn focusables(
    _rows: &[DashboardRow],
    _grouping: Grouping,
    _filter: &Filter,
    _collapsed: &std::collections::HashSet<SectionKey>,
    _idle_show_all: bool,
    _search_active: bool,
) -> Vec<Focusable> {
    Vec::new()
}

pub(crate) fn section_of_row(
    _rows: &[DashboardRow],
    _grouping: Grouping,
    _filter: &Filter,
    _row_id: &super::DashboardRowId,
) -> Option<SectionKey> {
    None
}

pub(super) fn paint_record_badge(_buf: &mut Buffer, _area: Rect, _theme: &Theme, _listening: bool) {}

pub(crate) fn cached_home() -> Option<&'static str> {
    None
}

pub fn popup_rect(view: Rect) -> Rect {
    view
}

pub fn render_popup_overlay(
    buf: &mut Buffer,
    area: Rect,
    _theme: &Theme,
    _title_label: &str,
    state: &mut DashboardState,
    draw_agent: impl FnOnce(
        Rect,
        &mut Buffer,
    ) -> (
        Option<(u16, u16)>,
        Option<crate::terminal::overlay::PostFlush>,
    ),
) -> (
    Option<(u16, u16)>,
    Option<crate::terminal::overlay::PostFlush>,
    bool,
) {
    state.popup_outer_rect = Some(area);
    let (cursor, post) = draw_agent(area, buf);
    (cursor, post, false)
}
