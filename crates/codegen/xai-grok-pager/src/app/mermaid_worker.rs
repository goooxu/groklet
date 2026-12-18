//! Disabled Mermaid diagram render stub (stripped non-core feature).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use crate::app::agent_view::AgentView;
use crate::scrollback::blocks::mermaid_content::{MermaidCacheKey, MermaidRenderQuality};

pub const MERMAID_RENDER_SUBCOMMAND: &str = "__mermaid-render";
pub const MERMAID_TRACING_TARGET: &str = "mermaid";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MermaidClickAction {
    Open,
    CopyPath,
}

pub struct MermaidJob {
    pub key: MermaidCacheKey,
    pub source: String,
    pub out_path: PathBuf,
    pub theme_dark: bool,
    pub target_width_px: u32,
    pub quality: MermaidRenderQuality,
}

pub enum MermaidOutcome {
    Ready { path: PathBuf },
    Failed,
}

pub struct MermaidResult {
    pub key: MermaidCacheKey,
    pub outcome: MermaidOutcome,
}

pub fn spawn_worker() -> (Sender<MermaidJob>, Receiver<MermaidResult>) {
    let (job_tx, _job_rx) = std::sync::mpsc::channel();
    let (_res_tx, res_rx) = std::sync::mpsc::channel();
    (job_tx, res_rx)
}

pub fn render_via_subprocess(
    _exe: &Path,
    _source: &str,
    _theme_dark: bool,
    _target_width_px: u32,
    _quality: MermaidRenderQuality,
    _out_path: &Path,
    _timeout: Duration,
) -> Result<(), &'static str> {
    Err("disabled")
}

pub fn maybe_run_render_subprocess() -> Option<i32> {
    None
}

pub fn sweep_session_cache(_dir: &Path, _max_bytes: u64) {}

pub struct MermaidRuntime;

impl AgentView {
    pub fn mermaid_needs_tick(&self) -> bool {
        false
    }

    pub fn mermaid_tick(&mut self) -> bool {
        false
    }

    pub(crate) fn mermaid_is_rendering(&self, _source: &str) -> bool {
        false
    }

    pub(crate) fn request_mermaid_render(&mut self, _source: String, _action: MermaidClickAction) {
        self.show_toast("Mermaid diagram rendering is disabled");
    }
}
