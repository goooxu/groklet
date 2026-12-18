//! Disabled new worktree dialog stub (worktrees & fullscreen removed).

#![allow(dead_code, unused_variables)]

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use crate::app::app_view::NewWorktreeDialogState;

pub fn render_new_worktree_dialog(
    _area: Rect,
    _buf: &mut Buffer,
    _state: &NewWorktreeDialogState,
) {
}
