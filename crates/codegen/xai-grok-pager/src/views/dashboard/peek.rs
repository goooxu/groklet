//! Disabled dashboard peek panel stub (dashboard UI stripped).

#![allow(dead_code, unused_imports, unused_variables)]

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::state::DashboardRowId;
use crate::app::actions::Action;
use crate::app::agent_view::AgentView;
use crate::theme::Theme;

pub const MAX_REPLY_ROWS: u16 = 6;

pub struct PeekLiveTailArgs<'a> {
    pub scrollback: &'a crate::scrollback::ScrollbackState,
}

#[derive(Debug, Clone, Default)]
pub struct PeekFields {
    pub label: String,
    pub time_ago: String,
    pub response_type: String,
    pub last_user_message: Option<String>,
    pub question: Option<String>,
    pub options: Vec<(String, String)>,
    pub request_id: Option<usize>,
    pub reject_option: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct PeekPanelState {
    pub row: DashboardRowId,
    pub label: String,
    pub time_ago: String,
    pub response_type: String,
    pub last_user_message: Option<String>,
    pub question: Option<String>,
    pub options: Vec<(String, String)>,
    pub request_id: Option<usize>,
    pub reject_option: Option<usize>,
    pub focused: bool,
    pub selected_option: Option<usize>,
    pub model_name: Option<String>,
    pub auto_approve: bool,
    pub auto: bool,
    pub mode_label: Option<&'static str>,
}

impl PeekPanelState {
    pub fn new(row: DashboardRowId, fields: PeekFields) -> Self {
        Self {
            row,
            label: fields.label,
            time_ago: fields.time_ago,
            response_type: fields.response_type,
            last_user_message: fields.last_user_message,
            question: fields.question,
            options: fields.options,
            request_id: fields.request_id,
            reject_option: fields.reject_option,
            focused: false,
            selected_option: None,
            model_name: None,
            auto_approve: false,
            auto: false,
            mode_label: None,
        }
    }

    pub fn is_ask_question(&self) -> bool {
        false
    }

    pub fn apply_fields(&mut self, row: DashboardRowId, fields: PeekFields) -> bool {
        let changed = row != self.row;
        self.row = row;
        self.label = fields.label;
        self.time_ago = fields.time_ago;
        self.response_type = fields.response_type;
        self.last_user_message = fields.last_user_message;
        self.question = fields.question;
        self.options = fields.options;
        self.request_id = fields.request_id;
        self.reject_option = fields.reject_option;
        changed
    }
}

#[derive(Debug, Clone, Default)]
pub struct PeekModeBadge {
    pub model_name: Option<String>,
    pub auto_approve: bool,
    pub auto: bool,
    pub mode_label: Option<&'static str>,
}

#[derive(Debug, Default)]
pub struct PeekRenderResult {
    pub cursor: Option<(u16, u16)>,
}

pub fn compute_peek_fields(_agent: &AgentView, _label: String, _time_ago: String) -> PeekFields {
    PeekFields::default()
}

pub fn peek_model_and_mode(_agent: &AgentView) -> PeekModeBadge {
    PeekModeBadge::default()
}

pub fn render_peek_panel(
    _buf: &mut Buffer,
    _area: Rect,
    _peek: &PeekPanelState,
    _theme: &Theme,
) -> PeekRenderResult {
    PeekRenderResult::default()
}

pub fn reply_row_count(_text: &str, _width: u16) -> u16 {
    1
}

pub fn extract_last_response_type(_agent: &AgentView) -> String {
    "Idle".to_string()
}

pub fn extract_last_user_message(_agent: &AgentView) -> Option<String> {
    None
}

pub fn extract_first_user_message(_agent: &AgentView) -> Option<String> {
    None
}

pub fn extract_recent_lines(_agent: &AgentView, _count: usize) -> Vec<String> {
    Vec::new()
}

pub fn peek_number_key(_state: &super::state::DashboardState, _n: usize) -> Option<Action> {
    None
}
