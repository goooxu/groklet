//! Disabled Claude settings import modal stub (external-agent migration stripped).

#![allow(dead_code)]

use std::path::PathBuf;
use crossterm::event::{KeyEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use xai_grok_external_agent_migration::ImportPlan;

use crate::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportClaudeModalOutcome {
    Confirmed,
    Cancelled,
    Changed,
    Unchanged,
}

pub struct ImportClaudeModalState {
    pub cwd: PathBuf,
}

impl ImportClaudeModalState {
    pub fn new(_plan: ImportPlan, cwd: PathBuf) -> Self {
        Self { cwd }
    }

    pub fn total_count(&self) -> usize {
        0
    }

    pub fn filtered_plan(&self) -> ImportPlan {
        ImportPlan::default()
    }

    pub fn handle_key(&mut self, _key: &KeyEvent) -> ImportClaudeModalOutcome {
        ImportClaudeModalOutcome::Cancelled
    }

    pub fn handle_mouse(
        &mut self,
        _kind: MouseEventKind,
        _column: u16,
        _row: u16,
    ) -> ImportClaudeModalOutcome {
        ImportClaudeModalOutcome::Cancelled
    }
}

pub fn render_import_claude_modal(
    _buf: &mut Buffer,
    _area: Rect,
    _state: &mut ImportClaudeModalState,
    _theme: &Theme,
    _compact: bool,
) {
}
