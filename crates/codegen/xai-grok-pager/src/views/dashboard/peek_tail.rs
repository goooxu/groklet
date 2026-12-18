//! Disabled dashboard peek-tail stub.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use crate::scrollback::ScrollbackState;

pub fn densified_body_line_count(_scrollback: &ScrollbackState, _width: u16) -> u16 {
    0
}

pub fn scrollback_has_last_user(_scrollback: &ScrollbackState) -> bool {
    false
}

pub fn paint_peek_live_tail(_scrollback: &ScrollbackState, _area: Rect, _buf: &mut Buffer) {}
