//! The plugin CTA banner (connect-plugin suggestion rendering and state) and how follow-up chips arrive, render, and clear.

#[cfg(test)]
use super::test_fixtures;
use super::{AgentView, CtaPhase, FollowUps, MAX_PENDING_FOLLOW_UPS};
use crate::render::SafeBuf;
use crate::theme::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

impl AgentView {
    /// Refresh the gate for the predicted-next-prompt ghost (tab autocomplete): it only shows on an idle session's normal prompt.
    /// Called before key dispatch and before each draw so a turn starting or an input-mode switch hides the ghost immediately.
    /// Also re-reads the enabled state so a `/settings` toggle applies live.
    pub(crate) fn refresh_prompt_suggestion_gate(&mut self) {
        self.prompt.prompt_suggestion.enabled = crate::views::prompt_suggestion::resolve_enabled();
        self.prompt.prompt_suggestion_active = self.prompt_input_mode
            == super::PromptInputMode::Normal
            && matches!(self.prompt_mode, super::PromptMode::Normal)
            // A card's inline editor borrows the composer to answer a question, and a guess at the next prompt to the model is not an answer
            // In the `/feedback` box it would also paint over the detail placeholder
            && self.question_view.is_none()
            && !self.session.state.is_busy();
    }

    /// Logged exactly once per installed suggestion (latched in the controller).
    /// A suggestion that arrives behind a divergent draft (or a closed gate) renders only once the input is cleared (or the gate re-opens).
    /// `shown` therefore always precedes any `accepted`/`dismissed` for the same suggestion, and the funnel can't exceed 100%.
    pub(crate) fn log_prompt_suggestion_shown_if_visible(&mut self) {
        let Some(ghost) = self.prompt.prompt_suggestion_ghost() else {
            return;
        };
        // Ghost is the remainder after the typed prefix; size the full suggestion (content-free) so shown/accepted measure the same text
        let full = format!("{}{ghost}", self.prompt.text());
        if !self.prompt.prompt_suggestion.mark_shown_logged() {
            return;
        }
        let (chars, words) = crate::views::prompt_suggestion::suggestion_size(&full);
        xai_grok_telemetry::session_ctx::log_event(xai_grok_telemetry::events::PromptSuggestion {
            action: xai_grok_telemetry::events::PromptSuggestionAction::Shown,
            chars,
            words,
            model: None,
            latency_ms: None,
            request_id: None,
            session_id: self.session.session_id.as_ref().map(|s| s.0.to_string()),
        });
    }

    /// Notify the suggestion controller that the prompt text changed.
    /// Returns an Effect to dispatch if the controller wants a debounce.
    /// Outside it the pipeline never fires (no shell-history ghosts over natural-language chat text) and any leftover ghost/dropdown is torn down.
    pub(crate) fn notify_suggestion_text_changed(&mut self) -> Option<super::actions::Effect> {
        use crate::views::suggestion_controller::SuggestionAction;

        if self.prompt_input_mode != super::PromptInputMode::Bash {
            self.prompt.suggestions.clear_ghost();
            return None;
        }

        let snap = self.prompt.slash_state.snapshot();
        let slash_active = snap.active;
        let has_inline_ghost = snap.inline_ghost.is_some();
        // Copy text before passing to text_changed to satisfy the borrow checker.
        let text = self.prompt.text().to_owned();
        let action = self
            .prompt
            .suggestions
            .text_changed(&text, slash_active, has_inline_ghost)?;

        match action {
            SuggestionAction::Matched => None,
            SuggestionAction::Debounce { generation } => {
                Some(super::actions::Effect::DebounceSuggestions {
                    agent_id: self.session.id,
                    generation,
                })
            }
        }
    }

    /// Bump the plugin-CTA debounce generation and request a debounce.
    /// Returns an Effect to dispatch; the match is recomputed when the debounce expires (see `TaskResult::PluginCtaDebounceExpired`).
    pub(crate) fn notify_plugin_cta_text_changed(&mut self) -> Option<super::actions::Effect> {
        if self.plugin_cta.source_url_or_path.is_none() || self.plugin_cta.candidates.is_empty() {
            return None;
        }
        self.plugin_cta.debounce_generation = self.plugin_cta.debounce_generation.wrapping_add(1);
        Some(super::actions::Effect::DebouncePluginCta {
            agent_id: self.session.id,
            generation: self.plugin_cta.debounce_generation,
        })
    }

    /// Draw the inline plugin CTA into `area` and record click rects.
    /// No-op (clears rects) when the phase is `Hidden` or `area` doesn't fit.
    /// Spinner phases (`Installing`/`AwaitingReload`/`AwaitingMcps`) and the brief `Installed` confirmation render status text without buttons.
    pub(super) fn draw_plugin_cta(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let tick = self.scrollback.animation_tick();
        let spinner = {
            let frames = crate::glyphs::braille_spinner_frames();
            match frames.len() {
                0 => "",
                n => frames
                    .get((tick / crate::views::turn_status::SPINNER_DIVISOR) as usize % n)
                    .copied()
                    .unwrap_or(""),
            }
        };
        let secondary = Style::default().fg(theme.text_secondary);
        let name_style = Style::default().fg(theme.accent_model);
        let (left_spans, connect_label): (Vec<Span<'static>>, Option<&'static str>) =
            match &self.plugin_cta.phase {
                CtaPhase::Hidden => {
                    self.plugin_cta.hit_connect.clear();
                    self.plugin_cta.hit_dismiss.clear();
                    return;
                }
                CtaPhase::Matched { name, .. } => (
                    vec![
                        Span::styled("Install ", secondary),
                        Span::styled(name.clone(), name_style),
                        Span::styled(" plugin?", secondary),
                    ],
                    Some("[Install]"),
                ),
                CtaPhase::Installing { name, .. } => (
                    vec![
                        Span::styled(format!("{spinner} Installing "), secondary),
                        Span::styled(name.clone(), name_style),
                        Span::styled(" plugin\u{2026}", secondary),
                    ],
                    None,
                ),
                CtaPhase::AwaitingReload { name } | CtaPhase::AwaitingMcps { name } => (
                    vec![
                        Span::styled(format!("{spinner} Setting up "), secondary),
                        Span::styled(name.clone(), name_style),
                        Span::styled(" plugin\u{2026}", secondary),
                    ],
                    None,
                ),
                CtaPhase::Installed { name } => (
                    vec![
                        Span::styled(name.clone(), name_style),
                        Span::styled(
                            format!(" plugin installed {}", crate::glyphs::check_mark()),
                            secondary,
                        ),
                    ],
                    None,
                ),
                CtaPhase::Error { name, .. } => (
                    vec![
                        Span::styled("Couldn't install ", secondary),
                        Span::styled(name.clone(), name_style),
                        Span::styled(" plugin", secondary),
                    ],
                    Some("[Retry]"),
                ),
            };

        use unicode_width::UnicodeWidthStr;
        let dismiss_label = "[x]";
        const KEY_HINT: &str = " ctrl+/";
        const CTA_HINT_MIN_LEFT: u16 = 12;
        let short_buttons_w = match connect_label {
            Some(label) => label.width() as u16 + 1 + dismiss_label.width() as u16,
            None => 0,
        };
        let key_hint_w = KEY_HINT.width() as u16;
        // Compare against the label's own width; the inset shortens it by a column
        let show_hint = connect_label.is_some()
            && area.width.saturating_sub(1u16)
                > short_buttons_w + key_hint_w + CTA_HINT_MIN_LEFT;
        let hint_w = if show_hint { key_hint_w } else { 0 };
        let right_w = short_buttons_w + hint_w;
        if area.height == 0 || area.width <= short_buttons_w {
            self.plugin_cta.hit_connect.clear();
            self.plugin_cta.hit_dismiss.clear();
            return;
        }

        let bg = theme.bg_base;
        for col in 0..area.width {
            if let Some(cell) = buf.cell_mut((area.x + col, area.y)) {
                cell.set_char(' ');
                cell.fg = theme.text_secondary;
                cell.bg = bg;
            }
        }

        let left = Line::from(left_spans);
        // Budget from the inset width, or the label eats the gap before the buttons.
        let text = Rect::new(area.x.saturating_add(1), area.y, area.width.saturating_sub(1), area.height);
        let left_budget = if right_w > 0 {
            text.width.saturating_sub(right_w + 1)
        } else {
            text.width
        };
        buf.set_line_safe(text.x, text.y, &left, left_budget);

        let Some(connect_label) = connect_label else {
            self.plugin_cta.hit_connect.clear();
            self.plugin_cta.hit_dismiss.clear();
            return;
        };

        let connect_x = area.x + area.width - right_w;
        let connect_w = connect_label.width() as u16 + hint_w;
        let connect_style = if self.plugin_cta.hit_connect.hovered {
            theme.hover_overlay().fg(theme.link_fg)
        } else {
            Style::default().fg(theme.text_secondary)
        };
        if show_hint {
            let button = match connect_label.strip_suffix(']') {
                Some(stem) => format!("{stem}{KEY_HINT}]"),
                None => connect_label.to_owned(),
            };
            buf.set_span_safe(
                connect_x,
                area.y,
                &Span::styled(button, connect_style),
                connect_w,
            );
        } else {
            buf.set_span_safe(
                connect_x,
                area.y,
                &Span::styled(connect_label, connect_style),
                connect_w,
            );
        }

        let dismiss_x = connect_x + connect_w + 1;
        let dismiss_style = if self.plugin_cta.hit_dismiss.hovered {
            theme.hover_overlay().fg(theme.text_secondary)
        } else {
            Style::default().fg(theme.gray)
        };
        buf.set_span_safe(
            dismiss_x,
            area.y,
            &Span::styled(dismiss_label, dismiss_style),
            dismiss_label.width() as u16,
        );

        self.plugin_cta.hit_connect.rect = Some(Rect::new(connect_x, area.y, connect_w, 1));
        self.plugin_cta.hit_dismiss.rect = Some(Rect::new(
            dismiss_x,
            area.y,
            dismiss_label.width() as u16,
            1,
        ));
    }

    /// Monotonic accept-the-newer: a never-seen `response_id` is strictly newer than any previously accepted one, so it supersedes the shown chips.
    /// A re-delivery of an already-accepted (hence older) response is ignored, so a buffer-replay or duplicate cannot clobber the newest chips.
    /// A re-delivery of the currently-shown response refreshes it in place (no-op when identical).
    #[cfg(test)]
    pub(crate) fn apply_follow_ups(
        &mut self,
        response_id: String,
        suggestions: Vec<String>,
    ) -> bool {
        self.apply_follow_ups_with_prompt(response_id, None, suggestions)
    }

    /// Chips that were applied and then cleared reappear instead of being lost until reload.
    /// Stale chips are therefore never revived on the new turn.
    /// It falls back to the monotonic newest-wins seen-ring and never revives a cleared prior turn.
    pub(crate) fn apply_follow_ups_with_prompt(
        &mut self,
        response_id: String,
        prompt_id: Option<&str>,
        suggestions: Vec<String>,
    ) -> bool {
        // Re-delivery of the currently-shown response: refresh in place.
        if self
            .follow_ups
            .as_ref()
            .is_some_and(|c| c.response_id == response_id)
        {
            if self
                .follow_ups
                .as_ref()
                .is_some_and(|c| c.suggestions == suggestions)
            {
                return false;
            }
            self.follow_up_chips.clear();
            self.hovered_follow_up_chip = None;
            if suggestions.is_empty() {
                // Otherwise the id recorded at first acceptance would make the re-delivery hit the `follow_up_seen` reject below and never display
                // This only ever affects the currently-shown (newest) id
                // A genuinely older, superseded id is never the shown one, so it never reaches this branch and stays rejected (newest-wins intact)
                self.follow_up_seen.remove(&response_id);
                self.follow_ups = None;
                self.follow_up_shown_prompt_id = None;
            } else {
                self.follow_ups = Some(FollowUps {
                    response_id,
                    suggestions,
                });
                self.follow_up_shown_prompt_id = prompt_id.map(str::to_owned);
            }
            return true;
        }

        // Does this notification belong to the turn the client has currently adopted?
        // Deterministic when the shell stamped the `promptId`
        // `false` for older shells / replay paths without one; those rely on the newest-wins seen-ring below and never revive a prior turn
        let current_prompt_id = self.session.current_prompt_id.as_deref();
        let is_current_turn =
            matches!((prompt_id, current_prompt_id), (Some(pid), Some(cur)) if pid == cur);
        // A stamped `promptId` that names a different turn than the one currently adopted is a non-current turn's follow_ups
        // That is either a prior turn's late first-time arrival or a not-yet-adopted turn
        // It must never render while another turn is active, as a re-delivery or as "newest", or its chips would appear over the running turn
        let names_other_active_turn =
            matches!((prompt_id, current_prompt_id), (Some(pid), Some(cur)) if pid != cur);

        if self.follow_up_seen.contains_key(&response_id) {
            // A stale prior-turn buffer-replay must not revive chips
            // A re-delivery whose chips were cleared by turn adoption must re-render
            // That is scoped deterministically to the active turn, so a prior turn is never revived
            if is_current_turn && !suggestions.is_empty() {
                self.follow_up_chips.clear();
                self.hovered_follow_up_chip = None;
                self.follow_ups = Some(FollowUps {
                    response_id,
                    suggestions,
                });
                self.follow_up_shown_prompt_id = prompt_id.map(str::to_owned);
                return true;
            }
            return false;
        }

        // First-time (never-seen) arrival for a turn that is not the active one
        // It must not render now (it would draw over the running turn)
        // Dropping it would lose the chips forever if it is the only delivery
        if names_other_active_turn {
            if let Some(pid) = prompt_id
                && !suggestions.is_empty()
            {
                self.buffer_pending_follow_ups(pid.to_owned(), response_id, suggestions);
            }
            return false;
        }

        // Strictly newer response: supersede the prior chips (already recorded in `follow_up_seen` at its own acceptance, so no re-record needed)
        let had_chips = self.follow_ups.take().is_some();
        self.follow_up_shown_prompt_id = None;
        self.follow_up_chips.clear();
        self.hovered_follow_up_chip = None;
        if suggestions.is_empty() {
            // An empty payload for a never-seen response is a no-op retraction and is deliberately not recorded
            // A later non-empty delivery for the same response therefore still renders
            return had_chips;
        }
        self.follow_up_seen
            .insert(response_id.clone(), self.follow_up_next_gen);
        self.follow_up_next_gen += 1;
        self.follow_ups = Some(FollowUps {
            response_id,
            suggestions,
        });
        self.follow_up_shown_prompt_id = prompt_id.map(str::to_owned);
        true
    }

    /// Buffer a stamped `x.ai/follow_ups` for a turn that is not yet current, keyed by its `promptId`.
    /// A newer delivery for the same `promptId` overwrites the earlier one (keep the latest).
    /// The FIFO order list bounds the map to [`MAX_PENDING_FOLLOW_UPS`], evicting only the oldest entry.
    fn buffer_pending_follow_ups(
        &mut self,
        prompt_id: String,
        response_id: String,
        suggestions: Vec<String>,
    ) {
        let is_new_key = self
            .follow_up_pending
            .insert(
                prompt_id.clone(),
                FollowUps {
                    response_id,
                    suggestions,
                },
            )
            .is_none();
        if is_new_key {
            self.follow_up_pending_order.push_back(prompt_id);
            if self.follow_up_pending_order.len() > MAX_PENDING_FOLLOW_UPS
                && let Some(evicted) = self.follow_up_pending_order.pop_front()
            {
                self.follow_up_pending.remove(&evicted);
            }
        }
    }

    /// Flush a buffered `x.ai/follow_ups` for `prompt_id` (a turn that has just become current).
    /// Renders the chips through [`apply_follow_ups_with_prompt`].
    /// Returns whether chips were rendered; a no-op when nothing is buffered for `prompt_id`.
    pub(crate) fn flush_pending_follow_ups(&mut self, prompt_id: &str) -> bool {
        let Some(pending) = self.follow_up_pending.remove(prompt_id) else {
            return false;
        };
        if let Some(pos) = self
            .follow_up_pending_order
            .iter()
            .position(|p| p == prompt_id)
        {
            self.follow_up_pending_order.remove(pos);
        }
        self.apply_follow_ups_with_prompt(pending.response_id, Some(prompt_id), pending.suggestions)
    }

    /// Drop the shown follow-up chips at a turn start (UX: they belong to the previous response).
    /// The response stays recorded in `follow_up_seen`, so a stale re-delivery stays rejected.
    /// This is therefore used for both viewer-adoption and self-driven turn starts.
    pub(crate) fn clear_follow_ups(&mut self) {
        self.follow_ups = None;
        self.follow_up_shown_prompt_id = None;
        self.follow_up_chips.clear();
        self.hovered_follow_up_chip = None;
    }

    /// [`clear_follow_ups`] at a turn boundary keeps `follow_up_seen` so a stale re-delivery stays rejected.
    /// A reload instead starts a fresh streaming session.
    /// Follow-ups never persist across a reload, so the prior session's seen ids must also be dropped or they would suppress chips streamed after it.
    pub(crate) fn reset_follow_ups_for_reload(&mut self) {
        self.reset_follow_ups_for_reload_preserving(None);
    }

    /// An unconditional reset would drop them before adoption could re-render them, so the chips would never appear unless the server resent them.
    /// [`follow_up_pending`](Self::follow_up_pending): buffered, never displayed (the turn was not current when the chips arrived); or
    /// A reload therefore never leaves stale chips behind.
    pub(crate) fn reset_follow_ups_for_reload_preserving(&mut self, keep_prompt_id: Option<&str>) {
        // Capture the running turn's follow_ups before wiping state
        // Prefer the on-screen copy (it rendered, so it is the latest accepted delivery); fall back to the pending buffer
        let kept = keep_prompt_id.and_then(|keep| {
            let displayed = self
                .follow_up_shown_prompt_id
                .as_deref()
                .filter(|shown| *shown == keep)
                .and_then(|_| self.follow_ups.clone());
            displayed
                .or_else(|| self.follow_up_pending.get(keep).cloned())
                .map(|entry| (keep.to_owned(), entry))
        });

        self.follow_ups = None;
        self.follow_up_shown_prompt_id = None;
        self.follow_up_chips.clear();
        self.hovered_follow_up_chip = None;
        self.follow_up_seen.clear();
        self.follow_up_next_gen = 0;
        self.follow_up_pending.clear();
        self.follow_up_pending_order.clear();
        if let Some((pid, entry)) = kept {
            self.follow_up_pending.insert(pid.clone(), entry);
            self.follow_up_pending_order.push_back(pid);
        }
    }

    /// Index of the follow-up chip under a screen position, if any.
    /// Used by the mouse handler to submit the clicked suggestion as a literal prompt.
    pub(crate) fn follow_up_chip_at(&self, col: u16, row: u16) -> Option<usize> {
        self.follow_up_chips
            .iter()
            .position(|r| r.contains((col, row).into()))
    }

    /// Update hover highlight for follow-up chips.
    /// Returns true if the hover index changed (caller should re-render).
    pub(crate) fn set_hovered_follow_up_chip(&mut self, idx: Option<usize>) -> bool {
        if self.hovered_follow_up_chip == idx {
            return false;
        }
        self.hovered_follow_up_chip = idx;
        true
    }

    /// Dismiss the shown plugin CTA: hide the row, sync the in-memory dismissed set, queue the persist effect (the locked config write must not run on the render path).
    /// persist effect (the locked config write must not run on the render path).
    pub(in crate::app) fn dismiss_matched_plugin(&mut self) {
        let (CtaPhase::Matched { name, .. } | CtaPhase::Error { name, .. }) =
            &self.plugin_cta.phase
        else {
            return;
        };
        let plugin_id = name.clone();
        self.plugin_cta.dismissed.insert(plugin_id.clone());
        xai_grok_telemetry::session_ctx::log_event(
            xai_grok_telemetry::events::PluginCtaDismissed {
                plugin_name: plugin_id.clone(),
            },
        );
        self.plugin_cta.phase = CtaPhase::Hidden;
        self.plugin_cta.hit_connect.clear();
        self.plugin_cta.hit_dismiss.clear();
        self.pending_effects
            .push(super::actions::Effect::PersistPluginCtaDismissed { plugin_id });
    }

    /// Install the plugin the CTA currently shows.
    /// Transitions the CTA into `Installing` and queues the install effect.
    /// Usable from `Matched` (Connect) and `Error` (Retry); a no-op otherwise or without a session.
    pub(in crate::app) fn connect_matched_plugin(&mut self) {
        let (plugin_relative_path, name, is_retry) = match &self.plugin_cta.phase {
            CtaPhase::Matched {
                plugin_relative_path,
                name,
            } => (plugin_relative_path.clone(), name.clone(), false),
            CtaPhase::Error {
                plugin_relative_path,
                name,
                ..
            } => (plugin_relative_path.clone(), name.clone(), true),
            _ => return,
        };
        xai_grok_telemetry::session_ctx::log_event(
            xai_grok_telemetry::events::PluginCtaConnectClicked {
                plugin_name: name.clone(),
                is_retry,
            },
        );
        let Some(session_id) = self.session.session_id.clone() else {
            return;
        };
        // No install target: the CTA source vanished from the last catalog scan (reachable via Error/Retry), so an install can't be routed
        let Some(source_url_or_path) = self.plugin_cta.source_url_or_path.clone() else {
            return;
        };
        // Whether to probe for MCP servers after install
        // URL-sourced plugins are not cloned at scan time, so their `has_mcp` is always false
        // Treat a remote URL as "may ship MCP" and probe anyway; otherwise the probe would be skipped for exactly the plugins that need it
        let expects_mcp = self
            .plugin_cta
            .candidates
            .iter()
            .find(|c| c.name == name)
            .is_some_and(|c| c.has_mcp || c.remote_url.is_some());
        self.plugin_cta.phase = CtaPhase::Installing {
            plugin_relative_path: plugin_relative_path.clone(),
            name,
        };
        self.plugin_cta.expects_mcp = expects_mcp;
        self.plugin_cta.mcp_attempt = 0;
        self.plugin_cta.hit_connect.clear();
        self.plugin_cta.hit_dismiss.clear();
        self.pending_effects
            .push(super::actions::Effect::InstallPluginFromCta {
                agent_id: self.session.id,
                session_id,
                source_url_or_path,
                plugin_relative_path,
            });
    }
}

