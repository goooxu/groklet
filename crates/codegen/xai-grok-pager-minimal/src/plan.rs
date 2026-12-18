//! Disabled plan mode panel stub (Plan mode removed).

#![allow(dead_code, unused_variables)]

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use xai_grok_pager::app::agent_view::AgentView;
use xai_grok_pager::app::app_view::AppView;
use xai_grok_pager::theme::Theme;

pub fn maybe_commit_plan(_app: &mut AppView) {}

pub fn height(_agent: &AgentView) -> u16 {
    0
}

pub fn render(
    _buf: &mut Buffer,
    _area: Rect,
    _agent: &mut AgentView,
    _theme: &Theme,
) -> Option<(u16, u16)> {
    None
}
