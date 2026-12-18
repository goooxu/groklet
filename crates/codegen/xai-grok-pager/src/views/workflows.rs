use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::render::SafeBuf;
use crate::theme::Theme;
use crate::views::agent_status::format_tokens_compact;
use crate::views::goal_detail::{format_elapsed, strip_control_chars, truncate_to_width};
use crate::views::picker::{PickerRow, render_picker_row};

#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowAgentRowView {
    pub agent_id: String,
    pub label: String,
    pub phase: Option<String>,
    pub model: Option<String>,
    pub state: String,
    pub tokens_used: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct WorkflowAgentLiveStatus {
    pub activity: Option<String>,
    pub context_tokens: Option<u64>,
    pub context_window_tokens: Option<u64>,
    pub elapsed_ms: Option<u64>,
}

pub type WorkflowAgentLiveMap = std::collections::HashMap<String, WorkflowAgentLiveStatus>;

#[derive(Debug, Clone)]
pub struct WorkflowRunSnapshot {
    pub run_id: String,
    pub name: String,
    pub objective: String,
    pub status: String,
    pub management_available: bool,
    pub builtin: bool,
    pub phases: Vec<(String, String)>,
    pub current_phase: Option<String>,
    pub agents: Vec<WorkflowAgentRowView>,
    pub agent_budget: Option<u64>,
    pub agents_used: u64,
    pub agents_reserved: u64,
    pub agents_remaining: Option<u64>,
    pub agent_usage_incomplete: bool,
    pub active_agents: u32,
    pub elapsed_ms: u64,
    pub received_at: std::time::Instant,
    pub pause_message: Option<String>,
    pub result_summary: Option<String>,
}

impl WorkflowRunSnapshot {
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self.status.as_str(),
            "interrupted" | "complete" | "failed" | "cancelled"
        )
    }

    pub fn can_pause(&self) -> bool {
        self.management_available && self.is_active()
    }

    pub fn can_resume(&self) -> bool {
        if !self.management_available {
            return false;
        }
        matches!(
            self.status.as_str(),
            "user_paused"
                | "back_off_paused"
                | "no_progress_paused"
                | "infra_paused"
                | "blocked"
                | "failed"
                | "cancelled"
        )
    }

    pub fn can_stop(&self) -> bool {
        self.management_available && !self.is_terminal()
    }

    pub fn can_save(&self) -> bool {
        self.management_available && !self.builtin
    }

    pub fn active_agent_count(&self) -> usize {
        self.agents.iter().filter(|a| a.state == "running").count()
    }

    pub fn activity_label(&self) -> String {
        if self.is_active() {
            let phase = self
                .current_phase
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty());
            let agents = match self.active_agent_count() {
                0 => None,
                1 => Some("1 agent".to_owned()),
                n => Some(format!("{n} agents")),
            };
            match (phase, agents) {
                (Some(p), Some(a)) => format!("{p} · {a}"),
                (Some(p), None) => p.to_owned(),
                (None, Some(a)) => a,
                (None, None) => "running".to_owned(),
            }
        } else {
            self.status.replace('_', " ")
        }
    }

    pub fn live_elapsed_ms(&self) -> u64 {
        let base = self.elapsed_ms;
        if self.is_active() {
            base.saturating_add(self.received_at.elapsed().as_millis() as u64)
        } else {
            base
        }
    }

    pub fn agents_in_phase(&self, phase: Option<&str>) -> Vec<&WorkflowAgentRowView> {
        match phase {
            Some(title) => self
                .agents
                .iter()
                .filter(|a| a.phase.as_deref() == Some(title))
                .collect(),
            None => self.agents.iter().collect(),
        }
    }

    pub fn phase_has_running_agents(&self, phase: &str) -> bool {
        self.agents
            .iter()
            .any(|a| a.state == "running" && a.phase.as_deref() == Some(phase))
    }

    pub fn effective_active_phase(&self) -> Option<String> {
        phase_rail(self)
            .iter()
            .rev()
            .find(|(title, _)| self.phase_has_running_agents(title))
            .map(|(title, _)| title.clone())
            .or_else(|| self.current_phase.clone())
    }

    fn done_agents(&self) -> usize {
        self.agents.iter().filter(|a| a.state != "running").count()
    }
}

#[derive(Debug, Clone, Default)]
pub struct WorkflowsViewState {
    pub selected_run: usize,
    pub selected_run_id: Option<String>,
    pub run_viewport: usize,
    pub detail_run_id: Option<String>,
    pub selected_phase: usize,
    pub selected_phase_name: Option<String>,
    pub phase_viewport: usize,
    pub phase_pinned: bool,
    pub pin_active_phase: Option<String>,
    pub window: crate::views::modal_window::ModalWindowState,
    pub run_hits: Vec<(Rect, String)>,
    pub phase_hits: Vec<(Rect, String)>,
    pub agent_hits: Vec<(Rect, String)>,
    pub list_area: Option<Rect>,
    pub rail_area: Option<Rect>,
    pub roster_area: Option<Rect>,
    pub roster_scroll: usize,
    pub roster_top_agent_id: Option<String>,
    pub roster_anchor: Option<(String, String)>,
}

pub mod shortcut_ids {
    pub const OPEN: usize = 1;
    pub const RUNS: usize = 2;
    pub const PAUSE: usize = 3;
    pub const RESUME: usize = 4;
    pub const STOP: usize = 5;
    pub const SAVE: usize = 6;
}

pub fn footer_shortcuts(
    in_detail: bool,
    has_run_list: bool,
    run: Option<&WorkflowRunSnapshot>,
) -> Vec<crate::views::modal_window::Shortcut<'static>> {
    use crate::views::modal_window::Shortcut;
    let mut s = Vec::new();
    if in_detail {
        s.push(Shortcut {
            label: "↑↓ phase · enter agent",
            clickable: false,
            id: 0,
        });
        if has_run_list {
            s.push(Shortcut {
                label: "←/tab runs",
                clickable: true,
                id: shortcut_ids::RUNS,
            });
        }
        if run.is_some_and(WorkflowRunSnapshot::can_pause) {
            s.push(Shortcut {
                label: "p pause",
                clickable: true,
                id: shortcut_ids::PAUSE,
            });
        }
        if run.is_some_and(WorkflowRunSnapshot::can_resume) {
            s.push(Shortcut {
                label: "r resume",
                clickable: true,
                id: shortcut_ids::RESUME,
            });
        }
        if run.is_some_and(WorkflowRunSnapshot::can_stop) {
            s.push(Shortcut {
                label: "x stop",
                clickable: true,
                id: shortcut_ids::STOP,
            });
        }
        if run.is_some_and(WorkflowRunSnapshot::can_save) {
            s.push(Shortcut {
                label: "s save",
                clickable: true,
                id: shortcut_ids::SAVE,
            });
        }
    } else {
        s.push(Shortcut {
            label: "↑↓ select",
            clickable: false,
            id: 0,
        });
        s.push(Shortcut {
            label: "enter open",
            clickable: true,
            id: shortcut_ids::OPEN,
        });
        if run.is_some_and(WorkflowRunSnapshot::can_stop) {
            s.push(Shortcut {
                label: "x stop",
                clickable: true,
                id: shortcut_ids::STOP,
            });
        }
    }
    s.push(Shortcut {
        label: "esc close",
        clickable: false,
        id: 0,
    });
    s
}

pub fn modal_config(
    in_detail: bool,
    has_run_list: bool,
    run: Option<&WorkflowRunSnapshot>,
) -> (
    Vec<crate::views::modal_window::Shortcut<'static>>,
    crate::views::modal_window::ModalSizing,
) {
    (
        footer_shortcuts(in_detail, has_run_list, run),
        crate::views::modal_window::ModalSizing::large(),
    )
}

impl WorkflowsViewState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn normalize(&mut self, runs: &[&WorkflowRunSnapshot]) {
        if runs.is_empty() {
            self.selected_run = 0;
            self.selected_run_id = None;
            self.run_viewport = 0;
        } else if let Some(id) = self.selected_run_id.as_deref() {
            if let Some(idx) = runs.iter().position(|run| run.run_id == id) {
                self.selected_run = idx;
            } else {
                self.selected_run = self.selected_run.min(runs.len() - 1);
                self.selected_run_id = runs.get(self.selected_run).map(|run| run.run_id.clone());
            }
        } else {
            self.selected_run = self.selected_run.min(runs.len() - 1);
            self.selected_run_id = runs.get(self.selected_run).map(|run| run.run_id.clone());
        }

        if let Some(id) = &self.detail_run_id
            && !runs.iter().any(|run| &run.run_id == id)
        {
            self.detail_run_id = None;
        }
        if runs.len() == 1 && self.detail_run_id.is_none() {
            self.detail_run_id = runs.first().map(|run| run.run_id.clone());
        }

        if let Some(run) = self.detail_run(runs) {
            self.selected_run_id = Some(run.run_id.clone());
            if let Some(idx) = runs
                .iter()
                .position(|candidate| candidate.run_id == run.run_id)
            {
                self.selected_run = idx;
            }
            let rail = phase_rail(run);
            if self.phase_pinned && run.effective_active_phase() != self.pin_active_phase {
                self.phase_pinned = false;
                self.pin_active_phase = None;
            }
            if self.phase_pinned {
                if let Some(name) = self.selected_phase_name.as_deref()
                    && let Some(idx) = rail.iter().position(|(title, _)| title == name)
                {
                    self.selected_phase = idx;
                } else {
                    self.selected_phase = self.selected_phase.min(rail.len().saturating_sub(1));
                }
            } else {
                self.selected_phase = default_phase_index(run);
            }
            self.selected_phase_name = rail
                .get(self.selected_phase)
                .map(|(title, _)| title.clone());
        } else {
            self.selected_phase = 0;
            self.selected_phase_name = None;
            self.phase_viewport = 0;
        }

        let anchor = self
            .detail_run_id
            .clone()
            .zip(self.selected_phase_name.clone());
        if self.roster_anchor != anchor {
            self.roster_anchor = anchor;
            self.roster_scroll = 0;
            self.roster_top_agent_id = None;
        }
    }

    pub fn select_run(&mut self, idx: usize, runs: &[&WorkflowRunSnapshot]) {
        if runs.is_empty() {
            self.selected_run = 0;
            self.selected_run_id = None;
            return;
        }
        self.selected_run = idx.min(runs.len() - 1);
        self.selected_run_id = runs.get(self.selected_run).map(|run| run.run_id.clone());
    }

    pub fn select_phase(&mut self, idx: usize, run: &WorkflowRunSnapshot) {
        let rail = phase_rail(run);
        self.selected_phase = idx.min(rail.len().saturating_sub(1));
        self.selected_phase_name = rail
            .get(self.selected_phase)
            .map(|(title, _)| title.clone());
        self.phase_pinned = true;
        self.pin_active_phase = run.effective_active_phase();
    }

    pub fn ensure_run_visible(&mut self, visible_rows: usize, total_rows: usize) {
        self.run_viewport = ensure_selection_visible(
            self.run_viewport,
            self.selected_run,
            visible_rows,
            total_rows,
        );
    }

    pub fn ensure_phase_visible(&mut self, visible_rows: usize, total_rows: usize) {
        self.phase_viewport = ensure_selection_visible(
            self.phase_viewport,
            self.selected_phase,
            visible_rows,
            total_rows,
        );
    }

    pub fn handle_scroll(&mut self, lines: i32, col: u16, row: u16, runs: &[&WorkflowRunSnapshot]) {
        if lines == 0 {
            return;
        }
        self.normalize(runs);
        let over = |area: Option<Rect>| area.is_some_and(|area| area.contains((col, row).into()));
        match self.detail_run(runs) {
            None => {
                if over(self.list_area) {
                    let idx = if lines > 0 {
                        self.selected_run.saturating_add(1)
                    } else {
                        self.selected_run.saturating_sub(1)
                    };
                    self.select_run(idx, runs);
                }
            }
            Some(run) if over(self.rail_area) => {
                let idx = if lines > 0 {
                    self.selected_phase.saturating_add(1)
                } else if lines < 0 {
                    self.selected_phase.saturating_sub(1)
                } else {
                    self.selected_phase
                };
                self.select_phase(idx, run);
                self.normalize(runs);
            }
            Some(_) if over(self.roster_area) => {
                if lines < 0 {
                    self.roster_scroll = self.roster_scroll.saturating_add((-lines) as usize);
                    self.roster_top_agent_id = None;
                } else {
                    self.roster_scroll = self.roster_scroll.saturating_sub(lines as usize);
                    if self.roster_scroll == 0 {
                        self.roster_top_agent_id = None;
                    }
                }
            }
            Some(_) => {}
        }
    }

    pub fn detail_run<'a>(
        &self,
        runs: &[&'a WorkflowRunSnapshot],
    ) -> Option<&'a WorkflowRunSnapshot> {
        let id = self.detail_run_id.as_ref()?;
        runs.iter().copied().find(|run| &run.run_id == id)
    }
}

fn ensure_selection_visible(
    viewport: usize,
    selected: usize,
    visible_rows: usize,
    total_rows: usize,
) -> usize {
    if visible_rows == 0 || total_rows <= visible_rows {
        return 0;
    }
    let max_viewport = total_rows - visible_rows;
    let viewport = viewport.min(max_viewport);
    if selected < viewport {
        selected
    } else if selected >= viewport + visible_rows {
        selected + 1 - visible_rows
    } else {
        viewport
    }
}

pub fn phase_rail(run: &WorkflowRunSnapshot) -> Vec<(String, String)> {
    let mut phases = run.phases.clone();
    if let Some(current) = run.current_phase.as_deref()
        && !phases.iter().any(|(title, _)| title == current)
    {
        let state = if run.status == "complete" {
            "done"
        } else {
            "active"
        };
        phases.push((current.to_owned(), state.to_owned()));
    }
    if phases.is_empty() {
        phases.push(("All agents".to_owned(), "active".to_owned()));
    }
    phases
}

fn default_phase_index(run: &WorkflowRunSnapshot) -> usize {
    let rail = phase_rail(run);
    run.effective_active_phase()
        .and_then(|current| rail.iter().position(|(title, _)| title == &current))
        .or_else(|| rail.iter().position(|(_, state)| state == "active"))
        .unwrap_or_else(|| {
            if rail.iter().all(|(_, state)| state == "done") {
                rail.len().saturating_sub(1)
            } else {
                0
            }
        })
}

fn span_at(buf: &mut Buffer, x: u16, y: u16, text: &str, style: Style, max_x: u16) {
    if max_x <= x {
        return;
    }
    buf.set_span_safe(
        x,
        y,
        &ratatui::text::Span::styled(text.to_string(), style),
        max_x - x,
    );
}

fn status_glyph_and_style(status: &str, theme: &Theme) -> (&'static str, Style) {
    match status {
        "active" => ("●", Style::default().fg(theme.accent_plan)),
        "complete" => ("✓", Style::default().fg(theme.accent_success)),
        "failed" | "interrupted" => ("✗", Style::default().fg(theme.accent_error)),
        "cancelled" => ("◌", Style::default().fg(theme.gray_dim)),
        _ => ("⏸", Style::default().fg(theme.warning)),
    }
}

fn agent_glyph_and_style(state: &str, theme: &Theme) -> (&'static str, Style) {
    match state {
        "running" => ("●", Style::default().fg(theme.accent_plan)),
        "done" => ("✓", Style::default().fg(theme.accent_success)),
        "failed" => ("✗", Style::default().fg(theme.accent_error)),
        _ => ("◌", Style::default().fg(theme.gray_dim)),
    }
}

fn plural(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("{n} {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

fn strip_control(text: &str) -> String {
    strip_control_chars(text, false)
}

#[allow(clippy::too_many_arguments, unused_variables)]
pub fn render_workflows(
    _area: Rect,
    _buf: &mut Buffer,
    _state: &mut WorkflowsViewState,
    _runs: &[&WorkflowRunSnapshot],
    _agent_live: &WorkflowAgentLiveMap,
    _theme: &Theme,
    _compact: bool,
) -> Option<(u16, u16)> {
    None
}
