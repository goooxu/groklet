//! Disabled memory browser modal stub (cross-session memory stripped).

#![allow(dead_code)]

use std::path::PathBuf;
use crossterm::event::{KeyEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use xai_grok_shell::extensions::memory::{
    MemoryForgetResponse, MemoryListing, MemoryToggleResponse,
};

use crate::app::app_view::InputOutcome;
use crate::views::modal_window::ModalWindowState;

#[derive(Debug, Clone)]
pub struct MemoryFileEntry {
    pub path: PathBuf,
    pub label: String,
}

#[derive(Debug, Clone, Default)]
pub struct MemoryStatusLine;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MemoryModalMode {
    #[default]
    ListFocused,
    FilterFocused,
    PreviewFocused,
}

#[derive(Debug, Default)]
pub struct MemoryModalState {
    pub mode: MemoryModalMode,
    pub window: ModalWindowState,
}

impl MemoryModalState {
    pub fn new(_entries: Vec<MemoryFileEntry>) -> Self {
        Self::default()
    }

    pub fn from_listing(_listing: MemoryListing) -> Self {
        Self::default()
    }

    pub fn apply_listing(&mut self, _listing: MemoryListing) {}

    pub fn apply_toggle_result(&mut self, _result: Result<MemoryToggleResponse, String>) {}

    pub fn apply_forget_result(&mut self, _path: &str, _result: Result<MemoryForgetResponse, String>) {}

    pub fn report_copy(&mut self, _delivery: &crate::clipboard::CopyDelivery) {}

    pub fn tick_status(&mut self) -> bool {
        false
    }

    pub fn status_is_transient(&self) -> bool {
        false
    }
}

pub fn render_memory_modal(
    _buf: &mut Buffer,
    _full_area: Rect,
    _state: &mut MemoryModalState,
    _compact: bool,
) {
}

pub fn handle_memory_key(_state: &mut MemoryModalState, _key: &KeyEvent) -> InputOutcome {
    InputOutcome::Unchanged
}

pub fn handle_memory_paste(_state: &mut MemoryModalState, _text: &str) -> InputOutcome {
    InputOutcome::Unchanged
}

pub fn handle_memory_mouse(
    _state: &mut MemoryModalState,
    _kind: MouseEventKind,
    _column: u16,
    _row: u16,
) -> InputOutcome {
    InputOutcome::Unchanged
}
