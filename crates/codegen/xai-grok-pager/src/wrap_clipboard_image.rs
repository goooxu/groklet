//! Disabled SSH wrap clipboard image stub (`grok wrap` & `image` crate removed).

#![allow(dead_code, unused_variables)]

use xai_grok_pager_render::clipboard::ImageData;

pub const MAGIC_NONE: &str = "\x1b]777;grok-wrap-img-none\x07";

pub enum WrapImagePaste {
    Image(ImageData),
    NoImage,
}

pub fn maybe_request_wrap_host_image(
    _local_image: Option<&ImageData>,
    _local_text: Option<&str>,
    _local_file_urls: Option<&str>,
) -> bool {
    false
}

pub fn try_decode_wrap_host_image_paste(_text: &str) -> Option<WrapImagePaste> {
    None
}
