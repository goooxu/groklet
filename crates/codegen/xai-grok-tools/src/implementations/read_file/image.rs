//! Disabled image read/embed stub (`image` crate removed).

#![allow(dead_code, unused_variables)]

#[derive(Debug, thiserror::Error)]
pub enum CompressImageError {
    #[error("image dimensions {width}x{height} exceed the {limit_pixels} pixel decode limit")]
    PixelLimitExceeded {
        width: u32,
        height: u32,
        limit_pixels: u64,
    },
    #[error("compressed image still exceeds the {0}-byte conversation payload cap")]
    PayloadCapExceeded(usize),
    #[error("image format could not be detected")]
    FormatDetectionFailed,
    #[error("image decode failed: {0}")]
    DecodeFailed(String),
}

pub const MAX_IMAGE_PAYLOAD_BYTES: usize = 768 * 1024;
pub(crate) const MAX_IMAGE_RAW_BYTES: usize = MAX_IMAGE_PAYLOAD_BYTES * 3 / 4;
pub(crate) const MAX_IMAGE_PIXELS: u64 = 1_048_576;
pub(crate) const MAX_IMAGE_DIMENSION: u32 = 2000;

pub fn compress_image_for_conversation(
    _raw_bytes: Vec<u8>,
    _original_mime: String,
) -> Result<(Vec<u8>, String), CompressImageError> {
    Err(CompressImageError::DecodeFailed(
        "Image decoding is disabled in this lightweight text-only build.".to_string(),
    ))
}

pub async fn image_read_output(
    _file_bytes: Vec<u8>,
    _mime_type: String,
) -> crate::types::output::ReadFileOutput {
    crate::types::output::ReadFileOutput::ImageSizeError(
        "Image reading is disabled in this lightweight text-only build.".to_string(),
    )
}
