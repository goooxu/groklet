//! Disabled stub for the stripped `/gboom` easter-egg game.

use crossterm::event::{KeyEvent, MouseEvent};

pub const GBOOM_RED: [u8; 3] = [235, 40, 32];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GboomKeyOutcome {
    Close,
    Changed,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GboomHud {
    pub hp: i32,
    pub kills: u32,
    pub total: u32,
    pub playing: bool,
}

#[derive(Debug, Default)]
pub struct GboomState;

impl GboomState {
    pub fn new() -> Self {
        Self
    }

    pub fn set_release_aware(&mut self, _release_aware: bool) {}

    pub fn set_mouse_region(&mut self, _x: u16, _y: u16, _width: u16, _height: u16) {}

    pub fn clear_mouse_region(&mut self) {}

    pub fn tick(&mut self) {}

    pub fn handle_key(&mut self, _key: &KeyEvent) -> GboomKeyOutcome {
        GboomKeyOutcome::Close
    }

    pub fn handle_release(&mut self, _key: &KeyEvent) {}

    pub fn handle_mouse(&mut self, _mouse: &MouseEvent) {}

    pub fn release_all(&mut self) {}

    #[cfg(any(test, feature = "test-support"))]
    pub fn any_movement_held(&self) -> bool {
        false
    }

    pub fn hud(&self) -> GboomHud {
        GboomHud::default()
    }

    pub fn frame_size_for_cells(_cols: u16, _rows: u16) -> (usize, usize) {
        (0, 0)
    }

    pub fn frame_png(&mut self, _w: usize, _h: usize) -> Option<&[u8]> {
        None
    }
}
