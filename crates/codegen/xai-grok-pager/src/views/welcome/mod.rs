//! Welcome screen: the first thing users see.
//!
//! Layout (top to bottom):
//! - Top margin row (always preserved)
//! - Top bar: `{branch} worktree {cwd}` from [`location_parts`](crate::views::location::location_parts)
//! - Vertically centered content: logo, gap, menu, gap, prompt
//! - Bottom margin

use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Constraint, Flex, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Padding, Paragraph, Widget, Wrap};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::app::app_view::{AuthMode, AuthState, SessionPickerEntry, TrustState};
use crate::app::consent::ConsentState;
use crate::startup::StartupWarning;
use crate::theme::Theme;
use crate::views::prompt_widget::{PromptFlag, PromptInfo, PromptWidget};
use crate::views::session_picker_surface::{
    SessionPickerRenderCtx, SessionPickerRenderMode, render_session_picker,
};
mod consent;
mod hero_box;
pub(crate) mod logo;
mod menu;
mod prompt;
mod toast;
mod top_bar;
#[cfg(feature = "local-workspace")]
pub(crate) mod workspace_mode;

/// Compact welcome/session/waiting/dock share this one-col left gutter.
pub(crate) const PROMPT_GUTTER: u16 = 1;

pub(crate) use logo::shimmer_frame;
use logo::{LogoTier, logo_line_count, render_logo, render_logo_tier};
use menu::render_menu;
pub(crate) use toast::paint_welcome_toast;
use top_bar::render_top_bar;
#[cfg(feature = "local-workspace")]
pub use workspace_mode::{
    WelcomeWorkspaceMode, WorkspaceModeHitRects, hit_test_workspace_mode,
    render_workspace_mode_picker,
};

/// True for VS Code and xterm.js embeds (VS Code-family IDEs and Zed) where quit is `Ctrl+D` (canonical: [`TerminalName::is_vscode_family`]).
fn welcome_in_vscode_family() -> bool {
    crate::terminal::terminal_context().brand.is_vscode_family()
}

/// Build the quit hint spans used in Authenticating sub-screens.
fn quit_hint_spans(theme: &Theme) -> Vec<Span<'static>> {
    let key = if welcome_in_vscode_family() {
        "ctrl+d"
    } else {
        "ctrl+q"
    };
    vec![
        Span::styled(
            key,
            Style::default()
                .fg(theme.accent_user)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  quit", Style::default().fg(theme.gray)),
    ]
}

/// Style for a clickable welcome block: bright primary while `hovered`, else `base`.
/// Shared by the announcement and changelog renderers.
pub(super) fn hover_style(theme: &Theme, hovered: bool, base: Style) -> Style {
    if hovered {
        // Brighten to the primary fg; on the terminal palette the base fgs
        // and text_primary are all Reset, so bold carries the cue instead.
        if theme.is_bandless() {
            Style::default()
                .fg(theme.text_primary)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text_primary)
        }
    } else {
        base
    }
}

/// Takes the version badge's row on screens with no shortcuts bar.
pub(super) fn render_pending_hint(
    area: Rect,
    buf: &mut Buffer,
    theme: &Theme,
    pending: &crate::views::shortcuts_bar::PendingHint,
) {
    let key_style = Style::default()
        .fg(theme.text_primary)
        .add_modifier(Modifier::BOLD);
    let action_style = Style::default().fg(theme.gray);
    let line = Line::from(vec![
        Span::styled(format!("  {}", pending.shortcut.display()), key_style),
        Span::styled(":", action_style),
        Span::styled(format!("press again to {}", pending.label), action_style),
    ]);
    buf.set_line(area.x, area.y, &line, area.width);
}

/// Horizontal margin (left and right) in normal mode.
const H_MARGIN: u16 = 2;
/// Horizontal margin in compact mode.
const H_MARGIN_COMPACT: u16 = 1;

/// Minimum width for the menu and changelog sections so they don't resize when the import row toggles.
/// Derivation: "[ " (2) + import-claude label (22) + gap (4) + "ctrl+i  [x]" (11) + " ]" (2) = 41.
/// The extra 10 columns leave breathing room.
const MENU_MIN_WIDTH: u16 = 51;

/// Whether the welcome prompt is currently focused (accepting text input).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WelcomePromptFocus {
    #[default]
    Unfocused,
    Focused,
}

/// Result of rendering the welcome screen.
#[derive(Default)]
pub struct WelcomeRenderResult {
    /// Cursor position (if the prompt wants a visible cursor).
    pub cursor_pos: Option<(u16, u16)>,
    /// Terminal image/cursor escapes paired with their ownership transition.
    pub post_flush_escapes: Option<crate::terminal::overlay::PostFlush>,
    /// Hit-test rects for each menu item (for click/hover).
    pub menu_rects: Vec<Rect>,
    /// Hit-test rect for the prompt input area (for click to start session).
    pub prompt_rect: Option<Rect>,
    /// Hit-test rect for the import-claude banner (for click to open import modal).
    pub import_banner_rect: Option<Rect>,
    /// Hit areas from the session picker (for mouse hit-testing).
    pub session_picker_hit_areas: Option<crate::views::picker::PickerHitAreas>,
    /// Hit-test rect for the auth copy line (click-to-copy during Authenticating).
    pub auth_url_rect: Option<Rect>,
    /// Hit-test rect for the "show full URL" fallback link.
    pub auth_fallback_rect: Option<Rect>,
    /// Hit-test rect for the "[Refresh]" button on the paywall tier line.
    pub refresh_rect: Option<Rect>,
    /// Hit-test rect for the gate URL link (click to open in browser).
    pub gate_url_rect: Option<Rect>,
    /// Hit-test rects for the inline links, tagged with their index, one per row a link wraps to.
    pub consent_link_rects: Vec<(usize, Rect)>,
    /// `None` when this frame did not paint the notice.
    pub consent_legibility: Option<crate::app::consent::ConsentLegibility>,
    /// Whether a "Changelog" menu action was rendered (above Quit).
    /// The input handler uses it to map the extra menu row to the release-notes action once markdown is available.
    pub changelog_action_present: bool,
    /// Hit-test rect for the clickable changelog info block (opens release notes).
    pub changelog_cta_rect: Option<Rect>,
    /// Whether the announcement overflowed (the "expandable" signal).
    pub announcement_truncated: bool,
    /// Hit-test rect for the full announcement block (click anywhere to toggle).
    pub announcement_rect: Option<Rect>,
    /// Hit-test rect for the promo upgrade CTA `[label]` button (click to open).
    pub upgrade_cta_rect: Option<Rect>,
    pub privacy_banner_opt_in_rect: Option<Rect>,
    pub privacy_banner_opt_out_rect: Option<Rect>,
    pub privacy_banner_terms_rect: Option<Rect>,
    pub privacy_banner_policy_rect: Option<Rect>,
    /// Hit-test rects for the chat workspace-mode segmented control.
    #[cfg(feature = "local-workspace")]
    pub workspace_mode_rects: WorkspaceModeHitRects,
}

use hero_box::HERO_BOX_MIN_WIDTH;

/// Prompt input height for a one-line draft (shared across hero and stacked layout paths).
const PROMPT_HEIGHT: u16 = 3;

/// Half the content area, as in the session view, but never more than the logo-less stacked column leaves beside the menu, tip, version and announcement rows.
/// The draft can therefore push the logo out, never the announcement.
fn prompt_max_height(input: &WelcomeLayoutInput<'_>) -> u16 {
    let content_height = input.content_area.height;
    let column = StackedColumn::new(input, 0);
    let info = stacked_announcement_rows(input);
    let info_gap = if info > 0 { 1u16 } else { 0 };
    let column_fit = content_height.saturating_sub(
        column.fixed_above(LogoTier::Hidden)
            + input.menu_height
            + info_gap
            + info
            + 1
            + column.fixed_below,
    );
    (content_height / 2).min(column_fit).max(PROMPT_HEIGHT)
}

/// Rows the stacked info slot gives the announcement: its desired rows at the stacked slot width, clamped to what fits
/// beside a one-line prompt with the logo hidden. Independent of the draft, so a growing draft never reflows it.
/// Zero without an announcement or in compact mode (the picker owns the column).
fn stacked_announcement_rows(input: &WelcomeLayoutInput<'_>) -> u16 {
    let Some(ann) = input.announcement else {
        return 0;
    };
    if input.compact {
        return 0;
    }
    let content_area = input.content_area;
    let avail = content_area
        .width
        .saturating_sub(prompt::prompt_inset(input.prompt_compact) * 2);
    let width = stacked_info_width(avail, content_area.height, MENU_MIN_WIDTH);
    let column = StackedColumn::new(input, PROMPT_HEIGHT);
    // +1 info-slot gap, +1 min flex gap above the tip
    let budget = content_area.height.saturating_sub(
        column.fixed_above(LogoTier::Hidden) + input.menu_height + 1 + column.fixed_below + 1,
    );
    hero_box::announcement_desired_rows(ann, width, input.expanded, input.has_upgrade_cta)
        .min(budget)
}

/// The stacked column's rows around the logo, for one prompt height.
struct StackedColumn {
    content_height: u16,
    gap_after_logo: u16,
    error_height: u16,
    menu_height: u16,
    fixed_below: u16,
}

impl StackedColumn {
    fn new(input: &WelcomeLayoutInput<'_>, prompt_height: u16) -> Self {
        Self {
            content_height: input.content_area.height,
            gap_after_logo: if input.error_height > 0 { 1 } else { 0 },
            error_height: input.error_height,
            menu_height: input.menu_height,
            fixed_below: WelcomeLayout::fixed_below(input.tip_height, prompt_height),
        }
    }

    /// Logo rows, the gap after them, and the error block.
    fn fixed_above(&self, tier: LogoTier) -> u16 {
        tier.rows() + 1 + self.gap_after_logo + self.error_height
    }

    /// Whether the column fits with this tier beside `reserved` info rows (slot + gap) and a one-row flex gap.
    fn fits(&self, tier: LogoTier, reserved: u16) -> bool {
        self.fixed_above(tier) + self.menu_height + reserved + 1 + self.fixed_below
            <= self.content_height
    }

    /// The tier the terminal height allows, stepped down only while the column would overflow beside the draft and the reserved rows.
    fn logo_tier(&self, reserved: u16) -> LogoTier {
        let mut tier = LogoTier::for_height(self.content_height);
        while !self.fits(tier, reserved) {
            match tier.step_down() {
                Some(smaller) => tier = smaller,
                None => break,
            }
        }
        tier
    }
}
/// Gap between prompt and version line.
const VERSION_GAP: u16 = 1;

/// Computed areas for the welcome screen vertical layout.
pub(super) struct WelcomeLayout {
    pub(super) logo: Rect,
    pub(super) error: Rect,
    pub(super) menu: Rect,
    /// Stacked info slot below the menu (narrow layout only): it shows either the announcement or the changelog (the announcement takes priority).
    /// Zero in the hero box layout, which uses `hero_info` instead.
    pub(super) changelog: Rect,
    pub(super) tip: Rect,
    pub(super) prompt: Rect,
    pub(super) version: Rect,
    // Hero box sub-rects (all zero when hero box is inactive).
    pub(super) hero_box: Rect,
    pub(super) hero_logo: Rect,
    pub(super) hero_version: Rect,
    pub(super) hero_subtitle: Rect,
    /// In-box info slot: it shows either the announcement or the changelog (the announcement takes priority).
    pub(super) hero_info: Rect,
    pub(super) hero_menu: Rect,
    /// The art the stacked `logo` rows were reserved for; paint it with [`render_logo_tier`].
    pub(super) logo_tier: LogoTier,
}

/// Inputs to [`WelcomeLayout::compute`] / [`WelcomeLayout::compute_stacked`].
///
/// Bundled (and `Default`-able) so call sites name each field; in particular the two distinct compaction flags can't be silently transposed.
#[derive(Default)]
struct WelcomeLayoutInput<'a> {
    content_area: Rect,
    /// Error/warning row height; 0 when there's nothing to show.
    error_height: u16,
    menu_height: u16,
    tip_height: u16,
    /// Desired changelog height (collapsed to 0 if the terminal is too short).
    changelog_height: u16,
    /// Vertical compaction (session picker visible): skip the logo and the info slot.
    compact: bool,
    /// Horizontal-inset compaction (appearance setting) for the stacked slot.
    prompt_compact: bool,
    announcement: Option<&'a xai_grok_announcements::RemoteAnnouncement>,
    /// Whether a long announcement is expanded inline (vs. collapsed to 2 lines).
    expanded: bool,
    /// Whether the info slot reserves a promo upgrade CTA (spacer and button).
    has_upgrade_cta: bool,
    /// Rows reserved for the prompt box.
    /// `None` keeps the default; the blocking screens that paint no prompt pass 0 to give the rows back to their message.
    prompt_height: Option<u16>,
}

impl WelcomeLayout {
    /// Whether the hero box (side-by-side logo and menu inside a border) is active.
    pub(super) fn has_hero_box(&self) -> bool {
        self.hero_box.width > 0 && self.hero_box.height > 0
    }

    pub(super) fn fixed_below(tip_height: u16, prompt_height: u16) -> u16 {
        let tip_gap = if tip_height > 0 { 1u16 } else { 0 };
        tip_height + tip_gap + prompt_height + VERSION_GAP + 1
    }

    pub(super) fn effective_changelog(
        content_height: u16,
        fixed_above: u16,
        content_slot: u16,
        fixed_below: u16,
        requested: u16,
    ) -> (u16, u16) {
        let gap = if requested > 0 { 1u16 } else { 0 };
        let min_without = fixed_above + content_slot + 1 + fixed_below;
        if requested > 0 && content_height >= min_without + gap + requested {
            (requested, 1)
        } else {
            (0, 0)
        }
    }

    /// Compute the welcome screen layout, allowing the wide hero-box variant.
    fn compute(input: WelcomeLayoutInput<'_>) -> Self {
        Self::compute_inner(input, true)
    }

    /// That renderer only paints the stacked `logo`/`menu` rects (and never an announcement). The
    /// hero-box layout zeroes those, so the blocked path must stay stacked regardless of terminal size.
    fn compute_stacked(input: WelcomeLayoutInput<'_>) -> Self {
        Self::compute_inner(input, false)
    }

    /// Width depends only on content size, so the two phases cannot disagree. `allow_hero_box` gates
    /// the wide variant; stacked-only callers pass `false`.
    fn compute_inner(input: WelcomeLayoutInput<'_>, allow_hero_box: bool) -> Self {
        if allow_hero_box
            && !input.compact
            && input.content_area.width >= HERO_BOX_MIN_WIDTH
            && input.menu_height > 0
            && let Some(layout) = hero_box::compute_hero_box(&input)
        {
            return layout;
        }

        let WelcomeLayoutInput {
            content_area,
            error_height,
            menu_height,
            tip_height,
            changelog_height,
            compact,
            announcement,
            prompt_height,
            ..
        } = input;
        let zero = Rect::default();
        let prompt_height = prompt_height.unwrap_or(PROMPT_HEIGHT);
        // Centering and the info budget see the one-line box, so a growing draft does not shift the column or reflow the slot
        // The consent screen passes 0 rows and must not be charged for a box it never paints
        let one_line_prompt = prompt_height.min(PROMPT_HEIGHT);

        let gap_after_logo = if error_height > 0 { 1 } else { 0 };
        let tip_gap = if tip_height > 0 { 1u16 } else { 0 };
        let fixed_below = Self::fixed_below(tip_height, prompt_height);
        let column = StackedColumn::new(&input, prompt_height);

        // Stacked info slot: the announcement at its draft-independent rows, else the changelog
        // The announcement outranks the logo, so the tier steps down to keep it on screen; the changelog yields to the logo as before
        let announcement_rows = stacked_announcement_rows(&input);
        let info_height = if announcement.is_some() {
            announcement_rows
        } else {
            changelog_height
        };
        let reserved = if announcement_rows > 0 {
            announcement_rows + 1
        } else {
            0
        };
        // Stacked layout: skip the logo in compact mode (the session picker needs the space); otherwise the height picks the tier and only an overflowing column steps it down
        let logo_tier = if compact {
            LogoTier::Hidden
        } else {
            column.logo_tier(reserved)
        };
        let fixed_above = column.fixed_above(logo_tier);

        // The stacked info slot below the menu holds whichever block is shown (announcement or changelog), matching the hero box's single-slot rule
        let (eff_changelog_height, _) = if !compact {
            Self::effective_changelog(
                content_area.height,
                fixed_above,
                menu_height,
                fixed_below,
                info_height,
            )
        } else {
            (0, 0)
        };
        let eff_changelog_gap = if eff_changelog_height > 0 { 1u16 } else { 0 };
        let logo_gap = 1u16;
        let flex_gap = 1u16;
        // Compute top_pad using the *default* menu height (4 items, 7 rows) and the one-line prompt so the logo position stays constant regardless of picker/focus state or draft length
        let top_pad = if compact {
            0
        } else {
            let default_menu_height = 4u16;
            let remaining = content_area.height.saturating_sub(fixed_above);
            let centered = remaining
                .saturating_sub(default_menu_height)
                .saturating_sub(eff_changelog_gap + eff_changelog_height)
                .saturating_sub(Self::fixed_below(tip_height, one_line_prompt))
                / 3;
            // A growing draft consumes the flex gap before the padding
            centered.min(content_area.height.saturating_sub(
                fixed_above
                    + menu_height
                    + eff_changelog_gap
                    + eff_changelog_height
                    + flex_gap
                    + fixed_below,
            ))
        };
        let [
            _,
            logo,
            _,
            _,
            error,
            menu,
            _,
            changelog,
            _,
            tip,
            _,
            prompt,
            _,
            version,
        ] = Layout::vertical([
            Constraint::Length(top_pad),
            Constraint::Length(logo_tier.rows()),
            Constraint::Length(logo_gap), // gap after logo
            Constraint::Length(gap_after_logo),
            Constraint::Length(error_height),
            Constraint::Length(menu_height),
            Constraint::Length(eff_changelog_gap),
            Constraint::Length(eff_changelog_height),
            Constraint::Min(flex_gap),
            Constraint::Length(tip_height),
            Constraint::Length(tip_gap),
            Constraint::Length(prompt_height),
            Constraint::Length(VERSION_GAP),
            Constraint::Length(1), // version
        ])
        .areas(content_area);
        Self {
            logo,
            error,
            menu,
            changelog,
            tip,
            prompt,
            version,
            hero_box: zero,
            hero_logo: zero,
            hero_version: zero,
            hero_subtitle: zero,
            hero_info: zero,
            hero_menu: zero,
            logo_tier,
        }
    }
}

/// Controls what the version badge renders.
pub(super) enum VersionBadgeMode<'a> {
    /// Full badge: team | tier | api_key | **Grok Build** VERSION+channel (right-aligned).
    Full { subscription_tier: Option<&'a str> },
    /// Hero footer: team | api_key | channel (right-aligned, gray).
    HeroFooter,
    /// Hero inline: **Grok Build**  VERSION (left-aligned).
    HeroInline,
}

pub(super) fn render_version_badge(
    version_rect: Rect,
    buf: &mut Buffer,
    theme: &Theme,
    team_name: Option<&str>,
    h_margin: u16,
    is_api_key_auth: bool,
    mode: VersionBadgeMode<'_>,
) {
    let version_area = Rect {
        width: version_rect.width.saturating_sub(h_margin),
        ..version_rect
    };
    const SEP: &str = "  \u{2502}  ";
    let sep = Span::styled(
        SEP,
        Style::default().fg(theme.gray).add_modifier(Modifier::DIM),
    );
    let mut spans = Vec::new();

    let (show_team, show_tier, show_api_key, align) = match &mode {
        VersionBadgeMode::Full { .. } => (true, true, true, Alignment::Right),
        VersionBadgeMode::HeroFooter => (true, false, true, Alignment::Right),
        VersionBadgeMode::HeroInline => (false, false, false, Alignment::Left),
    };

    if show_team && let Some(team) = team_name {
        spans.push(Span::styled(team, Style::default().fg(theme.gray)));
        spans.push(sep.clone());
    }
    if show_tier
        && let VersionBadgeMode::Full {
            subscription_tier: Some(tier),
        } = &mode
    {
        spans.push(Span::styled(
            format!("Tier: {tier}"),
            Style::default().fg(theme.gray),
        ));
        spans.push(sep.clone());
    }
    if show_api_key && is_api_key_auth {
        spans.push(Span::styled(
            "Logged in with API key",
            Style::default().fg(theme.gray),
        ));
        spans.push(sep);
    }

    let channel = xai_grok_update::channel_label();
    match &mode {
        VersionBadgeMode::Full { .. } => {
            spans.push(Span::styled(
                "Grok Build  ",
                Style::default()
                    .fg(theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(
                format!("{}{}", xai_grok_version::VERSION, channel),
                Style::default().fg(theme.gray),
            ));
        }
        VersionBadgeMode::HeroFooter => {
            if !channel.is_empty() {
                spans.push(Span::styled(
                    channel.trim(),
                    Style::default().fg(theme.gray),
                ));
            }
        }
        VersionBadgeMode::HeroInline => {
            spans.push(Span::styled(
                "Grok Build  ",
                Style::default()
                    .fg(theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(
                xai_grok_version::VERSION,
                Style::default().fg(theme.gray),
            ));
        }
    }

    // Only alpha and beta builds print a channel, so on stable the spans can end on a separator.
    if spans.last().is_some_and(|s| s.content == SEP) {
        spans.pop();
    }

    let version_line = Line::from(spans).alignment(align);
    Paragraph::new(version_line).render(version_area, buf);
}

/// Render the prompt box and version line (shared across welcome states). When `skip_version` is
/// true the version badge is not rendered (it was already drawn inside the hero box).
#[allow(clippy::too_many_arguments)]
fn render_prompt_and_version(
    layout: &WelcomeLayout,
    content_width: u16,
    buf: &mut Buffer,
    theme: &Theme,
    focus: WelcomePromptFocus,
    prompt: &mut PromptWidget,
    info: &PromptInfo<'_>,
    tip: Option<&str>,
    team_name: Option<&str>,
    h_margin: u16,
    compact: bool,
    pending_hint: Option<crate::views::shortcuts_bar::PendingHint>,
    is_api_key_auth: bool,
    skip_version: bool,
) -> (
    Option<(u16, u16)>,
    Option<crate::terminal::overlay::PostFlush>,
) {
    let [_, prompt_centered, _] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(content_width),
        Constraint::Min(0),
    ])
    .flex(Flex::Center)
    .areas(layout.prompt);

    if let Some(tip_text) = tip
        && layout.tip.height > 0
    {
        let [_, tip_centered, _] = Layout::horizontal([
            Constraint::Min(0),
            Constraint::Length(content_width),
            Constraint::Min(0),
        ])
        .flex(Flex::Center)
        .areas(layout.tip);
        let inset = prompt::prompt_inset(compact);
        let tip_inset = Rect {
            x: tip_centered.x + inset,
            y: tip_centered.y,
            width: tip_centered.width.saturating_sub(inset * 2),
            height: tip_centered.height,
        };
        let _ = (tip_inset, tip_text);
    }
    let prompt_result = prompt::render_prompt(prompt_centered, buf, focus, prompt, info, compact);

    if let Some(pending) = &pending_hint {
        render_pending_hint(layout.version, buf, theme, pending);
    } else if !skip_version {
        render_version_badge(
            layout.version,
            buf,
            theme,
            team_name,
            h_margin,
            is_api_key_auth,
            VersionBadgeMode::Full {
                subscription_tier: None,
            },
        );
    } else {
        render_version_badge(
            layout.version,
            buf,
            theme,
            team_name,
            h_margin,
            is_api_key_auth,
            VersionBadgeMode::HeroFooter,
        );
    }

    prompt_result
}

/// All display state for rendering the welcome screen.
pub struct WelcomeRenderParams<'a> {
    pub prompt_focus: WelcomePromptFocus,
    pub auth_state: &'a AuthState,
    /// Folder-trust state.
    /// When `Pending` (auth done, access granted), the welcome screen renders the trust question instead of the normal prompt.
    pub trust_state: &'a TrustState,
    pub consent_state: &'a crate::app::consent::ConsentState,
    pub consent_hover_link: Option<usize>,
    pub login_label: Option<&'a str>,
    pub auth_code_input: &'a str,
    pub auth_code_cursor_byte: usize,
    pub clipboard_delivery: Option<crate::clipboard::ClipboardDelivery>,
    pub show_raw_url: bool,
    pub announcement: Option<&'a xai_grok_announcements::RemoteAnnouncement>,
    pub tip: Option<&'a str>,
    pub model_name: &'a str,
    /// The current model's notice, painted directly above the prompt.
    pub model_notice: Option<&'a xai_grok_shell::sampling::types::ModelNotice>,
    pub flags: &'a [PromptFlag<'a>],
    pub selected: Option<usize>,
    pub team_name: Option<&'a str>,
    pub has_access: bool,
    pub has_claude_import: bool,
    pub mouse_pos: Option<(u16, u16)>,
    pub is_zdr_blocked: bool,
    pub session_picker: Option<&'a [SessionPickerEntry]>,
    pub session_picker_loading: bool,
    pub compact: bool,
    pub pending_hint: Option<crate::views::shortcuts_bar::PendingHint>,
    pub startup_warnings: &'a [StartupWarning],
    pub pending_update_version: Option<&'a str>,
    /// Recent foreign session offered on ctrl+u, suppressed by a pending update.
    pub foreign_resume_hint: Option<&'a xai_grok_foreign_sessions::RecentForeignSession>,
    pub is_api_key_auth: bool,
    pub session_picker_content_results:
        Option<&'a [xai_grok_shell::extensions::session_search::SearchSessionHit]>,
    pub session_picker_content_loading: bool,
    /// The query the picker entries were server-fetched with (see [`crate::views::session_picker::effective_filter_query`]).
    pub session_picker_entries_query: Option<&'a str>,
    pub welcome_tick: u64,
    pub gate: Option<&'a xai_grok_login::GateInfo>,
    pub subscription_tier: Option<&'a str>,
    pub session_picker_grouped: bool,
    /// Source filter for the session picker.
    pub session_picker_source_filter: crate::views::session_picker::SourceFilter,
    pub session_picker_pending_delete: bool,
    /// Process-wide `--chat`: the picker lists backend conversations only, so the source filter and local deep search are hidden.
    pub chat_mode: bool,
    /// Live working directory (tracks `Effect::SetWorkingDir`), used to pin the current repo's session group to the top of the picker.
    pub cwd: &'a std::path::Path,
    /// App-level credit balance for showing the usage warning on the welcome screen.
    pub credit_balance: Option<&'a crate::views::credit_bar::CreditBalance>,
    /// Auto top-up rule paired with `credit_balance` for the welcome warning.
    pub auto_topup: Option<&'a crate::views::credit_bar::AutoTopupInfo>,
    /// Whether the consumer billing UI applies (false for team / API-key, which get no credit warning).
    pub usage_visible: bool,
    /// Cached changelog bullets for the welcome screen (up to 3).
    pub changelog_bullets: &'a [String],
    /// Whether full release notes markdown is available (controls the CTA hint).
    pub changelog_has_full_notes: bool,
    /// Whether a long managed-config announcement is expanded inline (vs the default 2-line collapsed view with a trailing `…`).
    pub welcome_announcement_expanded: bool,
    /// Promo upgrade CTA `[label]` to paint below the hero announcement: `Some` drives both the reserved row height and the `[label]` button.
    /// `None` means no CTA on the welcome screen.
    pub upgrade_cta: Option<&'a str>,
    /// Non-blocking welcome privacy banner above the prompt.
    pub privacy_banner: bool,
    /// Chat-mode workspace picker selection (`local-workspace` feature).
    #[cfg(feature = "local-workspace")]
    pub workspace_mode: WelcomeWorkspaceMode,
    /// CLI/env already stamped the local workspace, so the picker is display-only.
    #[cfg(feature = "local-workspace")]
    pub workspace_mode_startup_locked: bool,
    /// In-TUI ACK confirm pending for Local.
    #[cfg(feature = "local-workspace")]
    pub workspace_mode_ack_pending: bool,
}

fn inset_horizontal(rect: Rect, inset: u16) -> Rect {
    Rect {
        x: rect.x + inset,
        width: rect.width.saturating_sub(inset * 2),
        ..rect
    }
}

fn stacked_info_width(avail_width: u16, logo_height: u16, min_width_hint: u16) -> u16 {
    logo::logo_visual_width(logo_height)
        .max(30)
        .max(min_width_hint)
        .min(avail_width)
}

/// Fullscreen welcome renderer removed (Minimal mode uses xai-grok-pager-minimal::welcome).
#[allow(unused_variables)]
pub fn render_welcome(
    _area: Rect,
    _buf: &mut Buffer,
    _params: &WelcomeRenderParams<'_>,
    _prompt: &mut PromptWidget,
    _session_picker_state: &mut crate::views::picker::PickerState,
) -> WelcomeRenderResult {
    WelcomeRenderResult::default()
}

pub(crate) fn render_session_picker_body(
    area: Rect,
    buf: &mut Buffer,
    theme: &Theme,
    ctx: &mut SessionPickerRenderCtx<'_>,
) -> crate::views::picker::PickerHitAreas {
    use crate::views::picker::{self, PickerConfig, PickerEntry, PickerField, PickerRow};
    use crate::views::session_picker::{
        SessionEntryData, build_grouped_picker_entries, build_session_entry_data,
    };

    let entries_data = match ctx.sessions {
        Some(s) => s,
        None => &[],
    };

    // Filter entries by query and source (shared helper)
    // The same effective query must drive filtering AND the content header/rows gates below
    // Otherwise this render disagrees with `handle_welcome_input`'s `build_entry_map` (which receives the effective query) on row indices
    let filter_query =
        crate::views::session_picker::effective_filter_query(ctx.state.query(), ctx.entries_query);
    let filtered_indices =
        crate::app::app_view::filter_session_entries(ctx.sessions, filter_query, ctx.source_filter);

    let content_width = area.width; // approximate for truncation
    let built = build_session_entry_data(entries_data, &filtered_indices, ctx.state, content_width);

    // Build PickerEntry refs that borrow from `built`.
    let fields_vecs: Vec<Vec<PickerField>> = built
        .iter()
        .map(|b| {
            b.field_data
                .iter()
                .map(|(l, v)| PickerField { label: l, value: v })
                .collect()
        })
        .collect();

    // Build picker entries, optionally grouped by repo_name.
    let (mut picker_entries, non_selectable_indices) = if ctx.grouped {
        let current_repo =
            crate::views::session_picker::repo_name_from_cwd(&ctx.cwd.to_string_lossy());
        build_grouped_picker_entries(
            entries_data,
            &filtered_indices,
            &built,
            &fields_vecs,
            ctx.state,
            Some(current_repo.as_str()),
        )
    } else {
        let entries: Vec<PickerEntry> = built
            .iter()
            .zip(fields_vecs.iter())
            .map(|(b, fields)| {
                PickerEntry::Row(PickerRow {
                    label: &b.summary,
                    right_label: &b.right_text,
                    selected: b.is_selected,
                    expanded: b.is_expanded,
                    fields,
                    description_lines: &[],
                    summary_lines: &[],
                    dimmed: false,
                    indent: 0,
                    badge: b.badge,
                    badge_color: None,
                    collapsible: b.collapsible,
                    underline_last_desc: false,
                })
            })
            .collect();
        (entries, Vec::new())
    };

    // Append content search result rows (shared helper handles dedup).
    use crate::views::session_picker::{build_content_entry_data, build_content_header_label};
    // Content rows will start after fuzzy rows + 1 header row.
    let content_start = picker_entries.len() + 1;
    let content_entry_data: Vec<SessionEntryData> = if let Some(hits) = ctx.content_results
        && !ctx.source_filter.is_content_search_disabled()
        && !filter_query.is_empty()
    {
        build_content_entry_data(
            hits,
            entries_data,
            &filtered_indices,
            ctx.state,
            content_start,
        )
    } else {
        Vec::new()
    };

    // Show header only if there are actual deduped content rows to display.
    let has_content_rows = !content_entry_data.is_empty();
    let content_loading = ctx.content_loading && !ctx.source_filter.is_content_search_disabled();
    let spinner_label = build_content_header_label(content_loading, has_content_rows, ctx.tick);
    // Only show the header when content results exist or when content search is in progress with a
    // non-empty query. This must match the header condition inside `build_entry_map` as called from
    // `handle_welcome_input` (app_view.rs).
    let show_content_header =
        has_content_rows || (content_loading && !filter_query.trim().is_empty());
    if show_content_header {
        picker_entries.push(PickerEntry::Header {
            label: &spinner_label,
        });
    }

    let content_fields: Vec<Vec<PickerField>> = content_entry_data
        .iter()
        .map(|b| {
            b.field_data
                .iter()
                .map(|(l, v)| PickerField { label: l, value: v })
                .collect()
        })
        .collect();

    let content_snippets: Vec<[&str; 1]> = content_entry_data
        .iter()
        .map(|b| [b.snippet_preview.as_deref().unwrap_or("")])
        .collect();

    for (i, (b, fields)) in content_entry_data
        .iter()
        .zip(content_fields.iter())
        .enumerate()
    {
        let has_snippet = b.snippet_preview.is_some();
        picker_entries.push(PickerEntry::Row(PickerRow {
            label: &b.summary,
            right_label: &b.right_text,
            selected: b.is_selected,
            expanded: b.is_expanded,
            fields,
            description_lines: if has_snippet {
                content_snippets.get(i).map(|s| s.as_slice()).unwrap_or(&[])
            } else {
                &[]
            },
            summary_lines: &[],
            dimmed: false,
            indent: 1,
            badge: if has_snippet { "match" } else { "" },
            badge_color: Some(theme.accent_user),
            collapsible: true,
            underline_last_desc: false,
        }));
    }

    let controls_hidden = ctx.chat_mode;
    let hidden_hint = if controls_hidden {
        None
    } else {
        crate::views::session_picker::hidden_external_hint(ctx.sessions, ctx.source_filter)
    };

    // Build shortcuts for fullscreen mode. Chat mode drops the worktree / deep-search / filter hints (local-Build-row actions).
    let worktree_shortcut: &'static str = "ctrl+w";
    use crate::views::shortcuts_bar::HintItem;
    let mut default_shortcuts: Vec<HintItem> = vec![
        HintItem::new(crate::key!(Esc), "back"),
        HintItem::new(crate::key!(Enter), "select"),
    ];
    if !controls_hidden {
        default_shortcuts.push(HintItem {
            keys: vec![],
            label: "worktree".into(),
            custom_display: Some(worktree_shortcut),
            description: None,
            pinned: false,
        });
    }
    default_shortcuts.push(HintItem {
        keys: vec![],
        label: "navigate".into(),
        custom_display: Some("\u{2191}\u{2193}"),
        description: None,
        pinned: false,
    });
    if ctx.pending_delete {
        default_shortcuts.clear();
        default_shortcuts.push(HintItem {
            keys: vec![],
            label: "confirm delete".into(),
            custom_display: Some("y"),
            description: None,
            pinned: false,
        });
        default_shortcuts.push(HintItem {
            keys: vec![],
            label: "cancel".into(),
            custom_display: Some("n"),
            description: None,
            pinned: false,
        });
    } else if !controls_hidden {
        default_shortcuts.push(HintItem {
            keys: vec![],
            label: "filter".into(),
            custom_display: Some("f"),
            description: None,
            pinned: false,
        });
        default_shortcuts.push(HintItem {
            keys: vec![],
            label: "delete".into(),
            custom_display: Some("d"),
            description: None,
            pinned: false,
        });
    }

    let config = PickerConfig {
        title: Some("Resume session"),
        show_search_hint: true,
        expandable: true,
        esc_clears_query: true,
        shortcuts: Some(&default_shortcuts),
        pending_hint: ctx.pending_hint,
        non_selectable: &non_selectable_indices,
        non_selectable_clickable: &[],
        shortcuts_area: ctx.shortcuts_area,
        tabs: None,
        active_tab: 0,
        filter_label: (!controls_hidden).then(|| ctx.source_filter.label()),
        filter_key_hint: (!controls_hidden).then_some("f"),
        filter_active: !controls_hidden && ctx.source_filter.is_active(),
        header_note: hidden_hint.as_deref(),
        action_keys: if controls_hidden || ctx.pending_delete {
            &[]
        } else {
            &[('d', "delete")]
        },
        disable_search: false,
        compact_bottom_bar: false,
        search_only_on_slash: false,
        vim_normal_first: crate::appearance::cache::load_vim_mode(),
    };

    picker::render_picker(
        buf,
        area,
        theme,
        ctx.state,
        &picker_entries,
        &config,
        ctx.loading,
        ctx.tick,
    )
}

/// Render the auth token input box (loopback mode).
fn render_auth_input_box(
    area: Rect,
    buf: &mut Buffer,
    theme: &Theme,
    input: &str,
    cursor_byte: usize,
) {
    let prompt_block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent_user))
        .padding(Padding {
            left: 2,
            right: 1,
            top: 0,
            bottom: 0,
        });
    let inner = prompt_block.inner(area);
    prompt_block.render(area, buf);

    if inner.height > 0 && inner.width > 2 {
        let prompt = crate::glyphs::prompt_arrow();
        let prompt_width = prompt.width() as u16;
        let input_width = inner.width.saturating_sub(prompt_width);
        let (display, cursor_column) =
            masked_auth_token_view(input, cursor_byte, input_width as usize);

        let style = if input.is_empty() {
            Style::default().fg(theme.gray_dim)
        } else {
            Style::default().fg(theme.accent_user)
        };

        let line = Line::from(vec![
            Span::styled(prompt, Style::default().fg(theme.accent_user)),
            Span::styled(display, style),
        ]);
        buf.set_line(inner.x, inner.y, &line, inner.width);
        if input_width > 0 {
            let cursor_x = inner.x + prompt_width + cursor_column as u16;
            if let Some(cell) = buf.cell_mut((cursor_x, inner.y)) {
                cell.set_style(theme.block_cursor_over(theme.bg_base));
            }
        }
    }
}

/// Only one is rendered: the severity-aware pick from `startup::banner_warning`, so a
/// runtime-pushed Warning displaces an earlier Info entry.
fn render_startup_warnings(
    area: Rect,
    buf: &mut Buffer,
    theme: &Theme,
    warnings: &[StartupWarning],
) -> Option<Rect> {
    let w = crate::startup::banner_warning(warnings)?;

    // Skip the import-claude startup warning entirely
    // The import row in the menu carries the call-to-action with the same visual weight as every other welcome menu item
    // Showing the warning text in addition to the menu row would be redundant
    if w.message.starts_with("Import Claude settings")
        || w.message.starts_with("Claude settings detected")
    {
        return None;
    }
    let color = match w.severity {
        crate::startup::WarningSeverity::Warning => theme.warning,
        crate::startup::WarningSeverity::Info => theme.gray_dim,
    };
    let style = Style::default().fg(color);

    let mut lines: Vec<Line<'_>> = w
        .message
        .lines()
        .map(|l| Line::from(Span::styled(l, style)).alignment(Alignment::Center))
        .collect();
    if let Some(ref action) = w.action {
        lines.push(Line::from(Span::styled(action.as_str(), style)).alignment(Alignment::Center));
    }

    Paragraph::new(lines).render(area, buf);
    None
}

fn auth_token_grapheme_visible(index: usize, total: usize) -> bool {
    total <= 8 || index + 4 >= total
}

struct MaskedAuthToken {
    display: String,
    cursor_byte: usize,
}

fn build_masked_auth_token(input: &str, cursor_byte: usize) -> MaskedAuthToken {
    let graphemes: Vec<(usize, &str)> = input.grapheme_indices(true).collect();
    let total = graphemes.len();
    let mut display = String::new();
    let mut mapped_cursor = None;
    for (index, (byte, grapheme)) in graphemes.into_iter().enumerate() {
        if byte == cursor_byte {
            mapped_cursor = Some(display.len());
        }
        if auth_token_grapheme_visible(index, total) {
            display.push_str(grapheme);
        } else {
            display.push('\u{2022}');
        }
    }
    MaskedAuthToken {
        cursor_byte: mapped_cursor.unwrap_or(display.len()),
        display,
    }
}

fn masked_auth_token_view(input: &str, cursor_byte: usize, width: usize) -> (String, usize) {
    if input.is_empty() {
        return ("Paste your token here...".to_string(), 0);
    }
    let masked = build_masked_auth_token(input, cursor_byte);
    let buffer =
        xai_ratatui_textarea::EditBuffer::from_parts(masked.display.as_str(), masked.cursor_byte);
    let viewport = buffer.single_line_viewport(width);
    (
        masked
            .display
            .get(viewport.visible_byte_range)
            .unwrap_or("")
            .to_owned(),
        viewport.cursor_display_column,
    )
}

