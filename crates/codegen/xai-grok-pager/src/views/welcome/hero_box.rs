//! Disabled fullscreen hero box stub (Minimal mode only).

#![allow(dead_code, unused_variables)]

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;

use super::{WelcomeLayout, WelcomeLayoutInput};
use crate::theme::Theme;

pub(super) const HERO_BOX_MIN_WIDTH: u16 = 90;

pub(super) fn min_content_height(
    _input: &WelcomeLayoutInput<'_>,
    _width: u16,
    _info_max: u16,
) -> u16 {
    0
}

pub(super) fn compute_hero_box(_input: &WelcomeLayoutInput<'_>) -> Option<WelcomeLayout> {
    None
}

#[derive(Debug, Default)]
pub(super) struct HeroBoxRects {
    pub announcement_rect: Option<Rect>,
    pub upgrade_cta_rect: Option<Rect>,
    pub changelog_rect: Option<Rect>,
}

pub(super) fn wrapped_line_count(text: &str, width: u16) -> u16 {
    let w = (width as usize).max(1);
    text.lines()
        .map(|l| l.chars().count().div_ceil(w).max(1))
        .sum::<usize>() as u16
}

pub(super) fn announcement_text_rows(
    _announcement: &xai_grok_announcements::RemoteAnnouncement,
    _width: u16,
) -> u16 {
    0
}

pub(super) fn announcement_desired_rows(
    _announcement: &xai_grok_announcements::RemoteAnnouncement,
    _width: u16,
    _expanded: bool,
    _has_upgrade_cta: bool,
) -> u16 {
    0
}

pub(super) fn render_announcement_block(
    _area: Rect,
    _buf: &mut Buffer,
    _theme: &Theme,
    _announcement: &xai_grok_announcements::RemoteAnnouncement,
    _accent: Style,
) -> (Option<Rect>, bool) {
    (None, false)
}
