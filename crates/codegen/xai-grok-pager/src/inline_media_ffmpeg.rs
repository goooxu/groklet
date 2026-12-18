//! Disabled inline media ffmpeg stub (stripped).

use crate::prompt_images::InlineMediaInfo;

pub const FFMPEG_HINT_TEXT: &str = "Inline video playback is disabled";

pub fn ffmpeg_available() -> bool {
    false
}

pub fn ffmpeg_install_cmd() -> Option<&'static str> {
    None
}

pub fn inline_media_reserved_rows(_info: &InlineMediaInfo, _content_width: u16) -> (u16, u16) {
    (0, 0)
}
