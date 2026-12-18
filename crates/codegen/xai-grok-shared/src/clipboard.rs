//! Lightweight terminal-only clipboard (OSC 52 only; X11/Wayland GUI clipboard & `arboard`/`wl-clipboard-rs` removed).

#![allow(dead_code, unused_variables)]

use base64::Engine as _;
use std::io::Write as _;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageData {
    pub data: Vec<u8>,
    pub mime_type: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardReadPath {
    Native,
    Osascript,
    Arboard,
    LinuxCli,
}

#[derive(Debug, Clone)]
pub struct ClipboardImageRead {
    pub image: Option<ImageData>,
    pub read_path: ClipboardReadPath,
}

#[derive(Debug, Clone)]
pub struct ClipboardAttachments {
    pub file_urls: Option<String>,
    pub image: Option<ImageData>,
    pub read_path: ClipboardReadPath,
}

#[derive(Debug, Clone, Default)]
pub struct NativeWriteOutcome {
    pub cli_tools_tried: Vec<&'static str>,
    pub cli_ok_tools: Vec<&'static str>,
    pub cli_ok: bool,
    pub arboard_ok: bool,
    pub data_control: bool,
    pub any_ok: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WaylandDataControlProbe {
    Available(bool),
    Unavailable,
    Error(String),
}

#[derive(Debug, Clone, Copy)]
pub struct WaitTimeout(pub Duration);

impl std::fmt::Display for WaitTimeout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "clipboard timed out after {:?}", self.0)
    }
}

impl std::error::Error for WaitTimeout {}

pub const OSASCRIPT_WAIT: Duration = Duration::from_secs(8);

pub fn get_text() -> anyhow::Result<Option<String>> {
    Ok(None)
}

#[cfg(target_os = "linux")]
pub fn get_primary_text() -> anyhow::Result<Option<String>> {
    Ok(None)
}

#[cfg(target_os = "linux")]
pub fn x11_display_env_present() -> bool {
    false
}

pub fn get_image() -> anyhow::Result<ClipboardImageRead> {
    Ok(ClipboardImageRead {
        image: None,
        read_path: ClipboardReadPath::Native,
    })
}

pub fn get_file_urls() -> anyhow::Result<Option<String>> {
    Ok(None)
}

pub fn get_attachments() -> anyhow::Result<ClipboardAttachments> {
    Ok(ClipboardAttachments {
        file_urls: None,
        image: None,
        read_path: ClipboardReadPath::Native,
    })
}

pub fn clipboard_image_snapshot() -> (Option<u64>, bool) {
    (None, false)
}

pub fn clipboard_change_count() -> Option<u64> {
    None
}

pub fn clipboard_image_probe_supported() -> bool {
    false
}

pub fn clipboard_prewarm() {}

pub fn mime_to_extension(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/tiff" => "tiff",
        _ => "bin",
    }
}

pub fn mime_from_bytes(data: &[u8]) -> &'static str {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        "image/gif"
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "application/octet-stream"
    }
}

pub fn set_text_with_outcome(text: &str) -> NativeWriteOutcome {
    let ok = set_text_osc52(text, std::env::var_os("TMUX").is_some()).is_ok();
    NativeWriteOutcome {
        any_ok: ok,
        ..Default::default()
    }
}

pub fn set_text(text: &str) -> anyhow::Result<()> {
    set_text_osc52(text, std::env::var_os("TMUX").is_some())
}

pub fn set_image_file(_path: &Path) -> anyhow::Result<()> {
    anyhow::bail!("Native GUI image clipboard is disabled in this lightweight terminal build.")
}

pub fn native_tool_name() -> &'static str {
    "osc52"
}

pub fn probe_wayland_data_control() -> WaylandDataControlProbe {
    WaylandDataControlProbe::Unavailable
}

pub fn wayland_data_control_supported() -> bool {
    false
}

pub fn wait_with_deadline(
    child: &mut std::process::Child,
    _timeout: Duration,
) -> std::io::Result<std::process::ExitStatus> {
    child.wait()
}

pub fn spool_for_stdin(data: &[u8]) -> anyhow::Result<std::fs::File> {
    let mut f = tempfile::tempfile()?;
    f.write_all(data)?;
    use std::io::Seek as _;
    f.seek(std::io::SeekFrom::Start(0))?;
    Ok(f)
}

pub fn set_text_osc52(text: &str, tmux_passthrough: bool) -> anyhow::Result<()> {
    let encoded = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
    let mut stderr = std::io::stderr().lock();
    if tmux_passthrough {
        write!(stderr, "\x1bPtmux;\x1b\x1b]52;c;{encoded}\x07\x1b\\")?;
    } else {
        write!(stderr, "\x1b]52;c;{encoded}\x07")?;
    }
    stderr.flush()?;
    Ok(())
}

pub fn is_remote_session() -> bool {
    std::env::var_os("SSH_CONNECTION").is_some()
        || std::env::var_os("SSH_TTY").is_some()
        || std::env::var_os("SSH_CLIENT").is_some()
}

pub fn is_containerized_without_display() -> bool {
    std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none()
}
