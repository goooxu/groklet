//! Disabled image decode/validation stub (`image` crate & codecs removed).

#![allow(dead_code, unused_variables)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    WebP,
}

#[derive(Debug, thiserror::Error)]
pub enum ImageValidateError {
    #[error("image bytes are empty")]
    Empty,
    #[error("unsupported or unrecognised image format")]
    Unsupported,
    #[error("image bytes are truncated")]
    Truncated,
    #[error("image has bad chunk CRC")]
    BadCrc,
    #[error("image format is not in the allow-list")]
    WrongFormat,
    #[error("image decode failed: {0}")]
    Decode(String),
}

pub fn validate_image_bytes_with(
    bytes: &[u8],
    _validate_full_decode: bool,
) -> Result<(u32, u32, &'static str), ImageValidateError> {
    if bytes.is_empty() {
        return Err(ImageValidateError::Empty);
    }
    Err(ImageValidateError::Unsupported)
}

pub fn validate_image_bytes(bytes: &[u8]) -> Result<(u32, u32, &'static str), ImageValidateError> {
    validate_image_bytes_with(bytes, true)
}

pub fn validate_image_bytes_unrestricted(
    bytes: &[u8],
    _validate_full_decode: bool,
) -> Result<(u32, u32, &'static str), ImageValidateError> {
    validate_image_bytes_with(bytes, false)
}

pub fn jpeg_reaches_eoi(_bytes: &[u8]) -> bool {
    false
}

pub fn png_structurally_valid(_bytes: &[u8]) -> bool {
    false
}

pub fn webp_riff_complete(_bytes: &[u8]) -> bool {
    false
}

pub fn format_structurally_complete(_format: ImageFormat, _bytes: &[u8]) -> bool {
    false
}

pub fn image_structurally_complete(_bytes: &[u8]) -> bool {
    false
}

pub fn needs_endpoint_transcode(_bytes: &[u8]) -> bool {
    false
}

pub fn transcode_to_endpoint_png(_bytes: &[u8]) -> Option<Result<Vec<u8>, ImageValidateError>> {
    None
}
