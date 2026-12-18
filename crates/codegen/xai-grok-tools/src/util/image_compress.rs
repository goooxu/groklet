//! Disabled image compression stub (`image` crate removed).

#![allow(dead_code, unused_variables)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterType {
    Nearest,
    Triangle,
    CatmullRom,
    Gaussian,
    Lanczos3,
}

#[derive(Debug, Clone)]
pub struct ReEncodeParams {
    pub max_bytes: usize,
    pub max_pixels: u64,
    pub max_side_px: u32,
    pub min_side_px: u32,
    pub quality_steps: &'static [u8],
    pub filter: FilterType,
}

impl ReEncodeParams {
    pub fn exceeds_dimension_caps(&self, _w: u32, _h: u32) -> bool {
        false
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ReEncodeError {
    #[error("image support is disabled in this lightweight text-only build")]
    Disabled,
}
