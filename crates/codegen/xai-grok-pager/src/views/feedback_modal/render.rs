//! Disabled feedback modal renderer stub (feedback stripped).

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::{FEEDBACK_TABS, FeedbackModalRender, FeedbackModalState};
use crate::theme::Theme;
use crate::views::modal_window::{ModalSizing, ModalWindowConfig, Shortcut};

impl FeedbackModalState {
    pub fn render(
        &mut self,
        _buf: &mut Buffer,
        _area: Rect,
        _theme: &Theme,
        _compact: bool,
    ) -> Option<FeedbackModalRender> {
        None
    }

    pub(super) fn window_config<'a>(
        shortcuts: &'a [Shortcut<'a>],
        compact: bool,
        trace_step: bool,
    ) -> ModalWindowConfig<'a> {
        let mut sizing = ModalSizing::large().with_compact(compact);
        if trace_step {
            sizing.v_margin = sizing.v_margin.min(3);
        }
        ModalWindowConfig {
            title: "Feedback",
            tabs: Some(FEEDBACK_TABS),
            shortcuts,
            sizing,
            fold_info: None,
        }
    }
}
