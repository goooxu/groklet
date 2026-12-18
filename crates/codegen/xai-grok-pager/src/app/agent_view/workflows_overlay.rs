use super::AgentView;
#[cfg(test)]
use super::test_fixtures;
use crate::app::actions::Action;
use crate::app::app_view::InputOutcome;
use crate::key;
use crossterm::event::{Event, KeyCode, KeyEventKind};

fn management_command(
    op: &str,
    target: Option<&crate::views::workflows::WorkflowRunSnapshot>,
) -> Option<String> {
    let run = target?;
    let allowed = match op {
        "pause" => run.can_pause(),
        "resume" => run.can_resume(),
        "stop" => run.can_stop(),
        "save" => run.can_save(),
        _ => false,
    };
    if !allowed {
        return None;
    }
    Some(format!("/workflow {op} {}", run.name))
}

fn resolve_management_command(
    op: &str,
    target: Option<&crate::views::workflows::WorkflowRunSnapshot>,
) -> Option<String> {
    management_command(op, target).or_else(|| {
        if op == "resume"
            && target.is_some_and(|r| r.status == "budget_limited" && r.management_available)
        {
            target.map(|r| format!("/workflow resume {}", r.name))
        } else {
            None
        }
    })
}

fn transcript_target(
    run: &crate::views::workflows::WorkflowRunSnapshot,
    phase: Option<&str>,
) -> Option<String> {
    let all_agents = run.phases.is_empty() && run.current_phase.is_none();
    let agents = run.agents_in_phase(if all_agents { None } else { phase });
    agents
        .iter()
        .rev()
        .find(|agent| agent.state == "running")
        .or_else(|| agents.last())
        .map(|agent| agent.agent_id.clone())
}

impl AgentView {
    pub(crate) fn open_workflow_detail(&mut self, name: &str) {
        let Some(run_id) = self
            .workflow_runs
            .iter()
            .find(|r| r.name == name)
            .map(|r| r.run_id.clone())
        else {
            return;
        };
        self.open_workflow_detail_by_run_id(&run_id);
    }

    pub(crate) fn open_workflow_detail_by_run_id(&mut self, run_id: &str) {
        if !self.workflow_runs.iter().any(|r| r.run_id == run_id) {
            return;
        }
        self.workflows_view.reset();
        self.workflows_view.selected_run_id = Some(run_id.to_string());
        self.workflows_view.detail_run_id = Some(run_id.to_string());
        self.show_workflows = true;
        self.show_goal_detail = false;
    }

    pub(super) fn handle_workflows_overlay_input(&mut self, ev: &Event) -> Option<InputOutcome> {
        if self.show_workflows {
            if let Event::Key(key) = ev
                && key.kind != KeyEventKind::Release
            {
                if key!('q', CONTROL).matches(key) {
                    return Some(InputOutcome::Unchanged);
                }
                if !key.modifiers.is_empty() {
                    return Some(InputOutcome::Changed);
                }
                let runs = self.workflow_runs_newest_first();
                let mut view = self.workflows_view.clone();
                view.normalize(&runs);
                let in_detail = view.detail_run(&runs).is_some();
                let manage_target = view
                    .detail_run(&runs)
                    .or_else(|| runs.get(view.selected_run).copied());
                let outcome = match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => {
                        self.show_workflows = false;
                        InputOutcome::Changed
                    }
                    KeyCode::Char('g') => {
                        self.show_workflows = false;
                        InputOutcome::Changed
                    }
                    KeyCode::Tab if in_detail && runs.len() > 1 => {
                        view.detail_run_id = None;
                        view.phase_pinned = false;
                        self.workflows_view = view;
                        InputOutcome::Changed
                    }
                    KeyCode::Left if in_detail => {
                        view.detail_run_id = None;
                        view.phase_pinned = false;
                        self.workflows_view = view;
                        InputOutcome::Changed
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        if let Some(run) = view.detail_run(&runs) {
                            view.select_phase(view.selected_phase.saturating_sub(1), run);
                        } else {
                            view.select_run(view.selected_run.saturating_sub(1), &runs);
                        }
                        self.workflows_view = view;
                        InputOutcome::Changed
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        if let Some(run) = view.detail_run(&runs) {
                            view.select_phase(view.selected_phase.saturating_add(1), run);
                        } else {
                            view.select_run(view.selected_run.saturating_add(1), &runs);
                        }
                        self.workflows_view = view;
                        InputOutcome::Changed
                    }
                    KeyCode::Enter if in_detail => {
                        if let Some(run) = view.detail_run(&runs)
                            && let Some(agent_id) =
                                transcript_target(run, view.selected_phase_name.as_deref())
                        {
                            self.open_subagent_fullscreen(agent_id);
                        }
                        self.workflows_view = view;
                        InputOutcome::Changed
                    }
                    KeyCode::Enter | KeyCode::Right if !in_detail => {
                        if let Some(run) = runs.get(view.selected_run) {
                            view.selected_run_id = Some(run.run_id.clone());
                            view.detail_run_id = Some(run.run_id.clone());
                            view.phase_pinned = false;
                        }
                        self.workflows_view = view;
                        InputOutcome::Changed
                    }
                    KeyCode::Char('p')
                    | KeyCode::Char('r')
                    | KeyCode::Char('x')
                    | KeyCode::Char('s') => {
                        let op = match key.code {
                            KeyCode::Char('p') => "pause",
                            KeyCode::Char('r') => "resume",
                            KeyCode::Char('x') => "stop",
                            KeyCode::Char('s') => "save",
                            _ => unreachable!(),
                        };
                        let command = resolve_management_command(op, manage_target);
                        match command {
                            Some(command) => {
                                self.show_workflows = false;
                                InputOutcome::Action(Action::SendSlashCommandPreservingDraft(
                                    command,
                                ))
                            }
                            None => InputOutcome::Changed,
                        }
                    }
                    _ => InputOutcome::Changed,
                };
                return Some(outcome);
            }
            if let Event::Mouse(mouse) = ev {
                use crate::views::modal_window::{ModalWindowOutcome, handle_modal_mouse};
                use crate::views::workflows::shortcut_ids;

                let runs = self.workflow_runs_newest_first();
                let mut view = self.workflows_view.clone();
                view.normalize(&runs);
                let in_detail = view.detail_run(&runs).is_some();
                let manage_target = view
                    .detail_run(&runs)
                    .or_else(|| runs.get(view.selected_run).copied());
                let outcome =
                    handle_modal_mouse(&mut view.window, mouse.kind, mouse.column, mouse.row);

                let result = match outcome {
                    ModalWindowOutcome::CloseRequested => {
                        // [✗] and click-outside dismiss the overlay. Back to
                        // the run list is Left / Tab / the Runs shortcut.
                        self.show_workflows = false;
                        InputOutcome::Changed
                    }
                    ModalWindowOutcome::ShortcutActivated(shortcut_ids::OPEN) => {
                        if let Some(run) = runs.get(view.selected_run) {
                            view.selected_run_id = Some(run.run_id.clone());
                            view.detail_run_id = Some(run.run_id.clone());
                            view.phase_pinned = false;
                        }
                        InputOutcome::Changed
                    }
                    ModalWindowOutcome::ShortcutActivated(shortcut_ids::RUNS) => {
                        view.detail_run_id = None;
                        view.phase_pinned = false;
                        InputOutcome::Changed
                    }
                    ModalWindowOutcome::ShortcutActivated(id) => {
                        let op = match id {
                            shortcut_ids::PAUSE => Some("pause"),
                            shortcut_ids::RESUME => Some("resume"),
                            shortcut_ids::STOP => Some("stop"),
                            shortcut_ids::SAVE => Some("save"),
                            _ => None,
                        };
                        match op.and_then(|op| resolve_management_command(op, manage_target)) {
                            Some(cmd) => {
                                self.show_workflows = false;
                                InputOutcome::Action(Action::SendSlashCommandPreservingDraft(cmd))
                            }
                            None => InputOutcome::Changed,
                        }
                    }
                    ModalWindowOutcome::Unhandled
                        if matches!(
                            mouse.kind,
                            crossterm::event::MouseEventKind::Down(
                                crossterm::event::MouseButton::Left
                            )
                        ) =>
                    {
                        let hit = |r: &ratatui::layout::Rect| {
                            mouse.column >= r.x
                                && mouse.column < r.x + r.width
                                && mouse.row >= r.y
                                && mouse.row < r.y + r.height
                        };
                        if in_detail {
                            if let Some(agent_id) = view
                                .agent_hits
                                .iter()
                                .find(|(r, _)| hit(r))
                                .map(|(_, id)| id.clone())
                            {
                                self.open_subagent_fullscreen(agent_id);
                            } else if let Some(phase_name) = view
                                .phase_hits
                                .iter()
                                .find(|(rect, _)| hit(rect))
                                .map(|(_, phase_name)| phase_name.clone())
                                && let Some(run) = view.detail_run(&runs)
                                && let Some(idx) = crate::views::workflows::phase_rail(run)
                                    .iter()
                                    .position(|(title, _)| title == &phase_name)
                            {
                                view.select_phase(idx, run);
                            }
                        } else if let Some(run_id) = view
                            .run_hits
                            .iter()
                            .find(|(r, _)| hit(r))
                            .map(|(_, id)| id.clone())
                        {
                            if let Some(pos) = runs.iter().position(|run| run.run_id == run_id) {
                                view.select_run(pos, &runs);
                            }
                            view.detail_run_id = Some(run_id);
                            view.phase_pinned = false;
                        }
                        InputOutcome::Changed
                    }
                    _ => InputOutcome::Changed,
                };
                self.workflows_view = view;
                return Some(result);
            }
        }
        None
    }
}

