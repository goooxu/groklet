//! Extensions modal popup (Hooks, Plugins, Marketplace, Skills, Workflows, MCP Servers).
//!
//! A centered overlay using the shared [`ModalWindow`](super::modal_window) chrome, opened by the `/hooks` and `/plugins` slash commands.
//! Blocks all input until closed with `Esc`.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthStr;

use crate::input::line_editor::{LineEditOutcome, LineEditor};
use crate::theme::Theme;
use crate::views::managed_connectors_wait::WAIT_BACK_SHORTCUT_ID;
use crate::views::mcps_modal::MCP_SERVERS_REFRESH_KEY;
use crate::views::modal_window::{
    self, ModalContentArea, ModalSizing, ModalWindowConfig, ModalWindowState, Shortcut,
    fill_overlay_content, overlay_content_rect, word_wrap,
};
use crate::views::picker;
use xai_grok_shell::extensions::skills::SkillsListResponse;
use xai_grok_tools::implementations::skills::types::SkillInfo;

mod skills_tab;
mod workflows_picker_rows;
use workflows_picker_rows::build_workflows_picker_rows;

/// Check if a name fuzzy-matches the search query.
/// Empty query matches everything.
fn fuzzy_matches(name: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let query_lower = query.to_lowercase();
    let name_lower = name.to_lowercase();
    // Substring match first (fast path).
    if name_lower.contains(&query_lower) {
        return true;
    }
    // Fuzzy: all query chars appear in order in the name.
    let mut chars = query_lower.chars();
    let mut current = chars.next();
    for c in name_lower.chars() {
        if current == Some(c) {
            current = chars.next();
        }
    }
    current.is_none()
}

/// Check if a hook fuzzy-matches the search query across all its fields.
pub fn fuzzy_matches_hook(hook: &xai_hooks_plugins_types::HookInfo, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    fuzzy_matches(&hook.name, query)
        || fuzzy_matches(&hook.event.to_string(), query)
        || hook
            .matcher
            .as_ref()
            .is_some_and(|m| fuzzy_matches(m, query))
        || hook
            .command
            .as_ref()
            .is_some_and(|c| fuzzy_matches(c, query))
        || hook.url.as_ref().is_some_and(|u| fuzzy_matches(u, query))
}

/// Case-insensitive string order without intermediate allocations.
/// Equal ignoring case falls back to the original byte order for stability.
fn cmp_str_ci(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut ai = a.chars().flat_map(char::to_lowercase);
    let mut bi = b.chars().flat_map(char::to_lowercase);
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x != y => return x.cmp(&y),
            _ => {}
        }
    }
}

fn hook_row_label(hook: &xai_hooks_plugins_types::HookInfo) -> String {
    let matcher = hook
        .matcher
        .as_deref()
        .map(|m| format!(" /{m}"))
        .unwrap_or_default();
    format!("on:{}{matcher}", hook.event)
}

/// Logical source kind for hook group rank (independent of display copy).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum HookSourceKind {
    Project = 0,
    Global = 1,
    Claude = 2,
    Plugin = 3,
    Custom = 4,
}

/// Label plus kind for a hooks source directory.
#[derive(Debug, Clone)]
struct HookSourceMeta {
    label: String,
    kind: HookSourceKind,
}

impl HookSourceMeta {
    fn is_custom(&self) -> bool {
        self.kind == HookSourceKind::Custom
    }
}

/// Sort key for hook source groups: kind rank, then A–Z label, then path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct HookGroupSortKey<'a> {
    kind: HookSourceKind,
    label_lower: String,
    source_dir: &'a str,
}

fn hook_group_sort_key<'a>(source_dir: &'a str, meta: &HookSourceMeta) -> HookGroupSortKey<'a> {
    HookGroupSortKey {
        kind: meta.kind,
        label_lower: meta.label.to_lowercase(),
        source_dir,
    }
}

fn is_official_marketplace_source(_source: &xai_hooks_plugins_types::MarketplaceScanResult) -> bool {
    false
}

/// One marketplace source in display order with plugins sorted A–Z.
#[derive(Debug, Clone)]
pub(crate) struct MarketplaceSourceView {
    pub source_index: usize,
    pub plugin_indices: Vec<usize>,
}

/// Official source first, then A–Z by `source_name`; plugins A–Z within each.
pub(crate) fn ordered_marketplace_view(
    sources: &[xai_hooks_plugins_types::MarketplaceScanResult],
) -> Vec<MarketplaceSourceView> {
    let mut source_order: Vec<usize> = (0..sources.len()).collect();
    let source_keys: Vec<(bool, String)> = sources
        .iter()
        .map(|s| {
            (
                is_official_marketplace_source(s),
                s.source_name.to_lowercase(),
            )
        })
        .collect();
    source_order.sort_by(|&a, &b| match (source_keys.get(a), source_keys.get(b)) {
        (Some(ka), Some(kb)) => match (ka.0, kb.0) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => ka.1.cmp(&kb.1).then_with(|| a.cmp(&b)),
        },
        _ => a.cmp(&b),
    });
    source_order
        .into_iter()
        .filter_map(|si| {
            let source = sources.get(si)?;
            let names: Vec<String> = source
                .plugins
                .iter()
                .map(|p| p.name.to_lowercase())
                .collect();
            let mut plugin_order: Vec<usize> = (0..source.plugins.len()).collect();
            plugin_order.sort_by(|&a, &b| names.get(a).cmp(&names.get(b)).then_with(|| a.cmp(&b)));
            Some(MarketplaceSourceView {
                source_index: si,
                plugin_indices: plugin_order,
            })
        })
        .collect()
}

/// Group header for a skill scope/source.
#[derive(Debug, Clone)]
struct SkillGroup {
    rank: u8,
    label: String,
}

/// Group rank order: Project, User, Plugin, Bundled, Server, Config.
fn skill_group(skill: &SkillInfo) -> SkillGroup {
    use xai_grok_tools::implementations::skills::types::SkillScope;
    use xai_grok_tools::types::config_source::ConfigSource;

    if let Some(ref cs) = skill.config_source {
        return match cs {
            ConfigSource::Project { .. } => SkillGroup {
                rank: 0,
                label: "Project".into(),
            },
            ConfigSource::User { .. } => SkillGroup {
                rank: 1,
                label: "User".into(),
            },
            ConfigSource::Plugin { plugin_name, .. } => SkillGroup {
                rank: 2,
                label: format!("Plugin: {plugin_name}"),
            },
            ConfigSource::Bundled { .. } => SkillGroup {
                rank: 3,
                label: "Bundled".into(),
            },
            ConfigSource::Server { .. } => SkillGroup {
                rank: 4,
                label: "Server".into(),
            },
            ConfigSource::Builtin
            | ConfigSource::ConfigToml { .. }
            | ConfigSource::ClaudeJson { .. }
            | ConfigSource::McpJson { .. }
            | ConfigSource::Cli { .. }
            | ConfigSource::Managed { .. } => SkillGroup {
                rank: 5,
                label: "Config".into(),
            },
        };
    }
    match skill.scope {
        SkillScope::Local | SkillScope::Repo => SkillGroup {
            rank: 0,
            label: "Project".into(),
        },
        SkillScope::User => SkillGroup {
            rank: 1,
            label: "User".into(),
        },
        SkillScope::Plugin => SkillGroup {
            rank: 2,
            label: format!(
                "Plugin: {}",
                skill.plugin_name.as_deref().unwrap_or("unknown")
            ),
        },
        SkillScope::Bundled => SkillGroup {
            rank: 3,
            label: "Bundled".into(),
        },
        SkillScope::Server => SkillGroup {
            rank: 4,
            label: "Server".into(),
        },
    }
}

/// Test fixture: a minimal `PluginInfo` shared by the pager's plugin tests.
#[cfg(test)]
pub(crate) fn test_plugin_info(
    name: &str,
    origin: Option<xai_hooks_plugins_types::PluginOrigin>,
) -> xai_hooks_plugins_types::PluginInfo {
    xai_hooks_plugins_types::PluginInfo {
        name: name.to_string(),
        id: format!("user/abcd1234/{name}"),
        root: format!("/tmp/{name}"),
        scope: xai_hooks_plugins_types::PluginScope::User,
        trusted: true,
        enabled: true,
        version: None,
        description: None,
        skill_count: 0,
        skill_names: vec![],
        agent_count: 0,
        agent_names: vec![],
        hook_status: xai_hooks_plugins_types::HookStatus::None,
        hook_count: 0,
        mcp_server_count: 0,
        mcp_status: xai_hooks_plugins_types::McpStatus::None,
        marketplace_source: None,
        origin,
        conflict: None,
    }
}

/// A plugin's source group on the Plugins tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginGroup {
    /// Ordering bucket (lower renders first; groups with the same rank sort by label).
    pub rank: u8,
    /// Stable collapse key (stored in `entry_group_keys` and `plugins_collapsed_groups`).
    pub key: String,
    /// Header label shown for the group.
    pub label: String,
}

impl PluginGroup {
    fn new(rank: u8, key: &str, label: &str) -> Self {
        Self {
            rank,
            key: key.to_string(),
            label: label.to_string(),
        }
    }

    fn into_sort_key(self) -> PluginGroupSortKey {
        PluginGroupSortKey {
            rank: self.rank,
            label_lower: self.label.to_lowercase(),
            label: self.label,
            key: self.key,
        }
    }
}

/// Sort key for plugin origin groups (rank, then A–Z label).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct PluginGroupSortKey {
    rank: u8,
    label_lower: String,
    label: String,
    key: String,
}

/// Plugins bucketed by group sort key for the Plugins tab.
type GroupedPlugins<'a> = std::collections::BTreeMap<
    PluginGroupSortKey,
    Vec<(usize, &'a xai_hooks_plugins_types::PluginInfo)>,
>;

/// Header count suffix: `1 plugin`, `2 plugins`.
fn plugin_count_label(n: usize) -> String {
    if n == 1 {
        "1 plugin".to_string()
    } else {
        format!("{n} plugins")
    }
}

/// MCP row badge: the policy verdict outranks the personal-disable badge, since policy-blocked
/// rows also carry `enabled = false`.
fn mcp_row_badge(
    server: &crate::views::mcps_modal::McpServerInfo,
    theme: &crate::theme::Theme,
) -> (String, Option<ratatui::style::Color>) {
    if server.status == crate::views::mcps_modal::McpServerDisplayStatus::BlockedByPolicy
        || server.enabled
    {
        (
            format!("[{}]", server.status.label()),
            Some(server.status.theme_color(theme)),
        )
    } else {
        ("[disabled]".to_string(), Some(theme.accent_error))
    }
}

/// Resolve the source group a plugin belongs to on the Plugins tab. Uses the plugin's `origin` when
/// present. A missing origin (older shell) or an unrecognized variant (newer shell) falls back to
/// the scope plus the legacy `marketplace_source` label. The fallback still yields sensible groups.
pub fn plugin_group(plugin: &xai_hooks_plugins_types::PluginInfo) -> PluginGroup {
    use xai_hooks_plugins_types::{PluginOrigin, PluginScope};

    match &plugin.origin {
        Some(PluginOrigin::ProjectGrok) => PluginGroup::new(0, "origin:project", "Project"),
        Some(PluginOrigin::ProjectClaude) => {
            PluginGroup::new(1, "origin:project-claude", "Project (Claude)")
        }
        Some(PluginOrigin::UserGrok) => PluginGroup::new(2, "origin:user", "User"),
        Some(PluginOrigin::UserClaude)
        | Some(PluginOrigin::ClaudeInstalled { marketplace: None }) => {
            PluginGroup::new(3, "origin:user-claude", "User (Claude)")
        }
        Some(PluginOrigin::ClaudeMarketplace { marketplace })
        | Some(PluginOrigin::ClaudeInstalled {
            marketplace: Some(marketplace),
        }) => PluginGroup {
            rank: 4,
            key: format!("claude-mp:{marketplace}"),
            label: marketplace.clone(),
        },
        Some(PluginOrigin::MarketplaceInstall {
            source_name: Some(source),
            ..
        }) => PluginGroup {
            rank: 5,
            key: format!("grok-mp:{source}"),
            label: source.clone(),
        },
        Some(PluginOrigin::MarketplaceInstall {
            source_name: None, ..
        }) => PluginGroup::new(6, "origin:direct", "Direct installs"),
        Some(PluginOrigin::CliOverride) => PluginGroup::new(7, "origin:cli", "CLI override"),
        Some(PluginOrigin::ConfigPath) => PluginGroup::new(8, "origin:config", "Custom paths"),
        Some(PluginOrigin::Unknown) | None => match plugin.scope {
            PluginScope::Project => PluginGroup::new(0, "origin:project", "Project"),
            PluginScope::User => match plugin.marketplace_source.as_deref() {
                Some(source) if source.starts_with("git: ") => {
                    PluginGroup::new(6, "origin:direct", "Direct installs")
                }
                Some(source) => PluginGroup {
                    rank: 5,
                    key: format!("grok-mp:{source}"),
                    label: source.to_string(),
                },
                None => PluginGroup::new(2, "origin:user", "User"),
            },
            PluginScope::Cli => PluginGroup::new(7, "origin:cli", "CLI override"),
            PluginScope::Config => PluginGroup::new(8, "origin:config", "Custom paths"),
        },
    }
}

/// Group and order hooks the same way the renderer does.
struct HookGroupView<'a> {
    source_dir: &'a str,
    label: String,
    indices: Vec<usize>,
}

fn build_hook_groups<'a>(
    hooks: &'a [xai_hooks_plugins_types::HookInfo],
    filter: StatusFilter,
    query: &str,
) -> Vec<HookGroupView<'a>> {
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    for (i, hook) in hooks.iter().enumerate() {
        if !fuzzy_matches_hook(hook, query) {
            continue;
        }
        if !filter.matches(!hook.disabled) {
            continue;
        }
        if let Some(g) = groups.iter_mut().find(|g| g.0 == hook.source_dir) {
            g.1.push(i);
        } else {
            groups.push((&hook.source_dir, vec![i]));
        }
    }
    let mut metas: Vec<HookSourceMeta> = groups
        .iter()
        .map(|(dir, _)| classify_hook_source(dir))
        .collect();
    let group_keys: Vec<HookGroupSortKey<'_>> = groups
        .iter()
        .zip(metas.iter())
        .map(|((dir, _), meta)| hook_group_sort_key(dir, meta))
        .collect();
    let mut group_order: Vec<usize> = (0..groups.len()).collect();
    group_order.sort_by(|&a, &b| group_keys.get(a).cmp(&group_keys.get(b)));
    let mut ordered: Vec<HookGroupView<'a>> = Vec::with_capacity(groups.len());
    for gi in group_order {
        let Some((source_dir, mut indices)) = groups.get_mut(gi).map(std::mem::take) else {
            continue;
        };
        indices.sort_by_cached_key(|&i| {
            (
                hooks
                    .get(i)
                    .map(|h| hook_row_label(h).to_lowercase())
                    .unwrap_or_default(),
                i,
            )
        });
        ordered.push(HookGroupView {
            source_dir,
            label: metas
                .get_mut(gi)
                .map(|m| std::mem::take(&mut m.label))
                .unwrap_or_default(),
            indices,
        });
    }
    ordered
}

/// Which tab is active in the hooks/plugins modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionsTab {
    Hooks,
    Plugins,
    Marketplace,
    Skills,
    Workflows,
    McpServers,
}

impl ExtensionsTab {
    /// Active tabs in display order (local Hooks and Skills only).
    pub const ALL: &[Self] = &[
        Self::Hooks,
        Self::Skills,
    ];

    /// Display label for the tab bar.
    pub fn label(self) -> &'static str {
        match self {
            Self::Hooks => "Hooks",
            Self::Plugins => "Plugins",
            Self::Marketplace => "Marketplace",
            Self::Skills => "Skills",
            Self::Workflows => "Workflows",
            Self::McpServers => "MCP Servers",
        }
    }

    /// Next tab (wraps around).
    pub fn next(self) -> Self {
        match self {
            Self::Hooks => Self::Plugins,
            Self::Plugins => Self::Marketplace,
            Self::Marketplace => Self::Skills,
            Self::Skills => Self::Workflows,
            Self::Workflows => Self::McpServers,
            Self::McpServers => Self::Hooks,
        }
    }
    /// Previous tab (wraps around).
    pub fn prev(self) -> Self {
        match self {
            Self::Hooks => Self::McpServers,
            Self::Plugins => Self::Hooks,
            Self::Marketplace => Self::Plugins,
            Self::Skills => Self::Marketplace,
            Self::Workflows => Self::Skills,
            Self::McpServers => Self::Workflows,
        }
    }

    pub fn telemetry_tab(self) -> xai_grok_telemetry::events::ExtensionsModalTab {
        use xai_grok_telemetry::events::ExtensionsModalTab;
        match self {
            Self::Hooks => ExtensionsModalTab::Hooks,
            Self::Plugins => ExtensionsModalTab::Plugins,
            Self::Marketplace => ExtensionsModalTab::Marketplace,
            Self::Skills => ExtensionsModalTab::Skills,
            Self::Workflows => ExtensionsModalTab::Workflows,
            Self::McpServers => ExtensionsModalTab::McpServers,
        }
    }
}

/// Group toggle direction for a collapsed hooks group.
/// Pinned (managed-policy) hooks always report enabled, so only unpinned hooks drive the direction.
/// A group with no unpinned hooks reads enabled (everything in it always runs), never "off".
pub(crate) fn hook_group_any_enabled<'a>(
    hooks: impl Iterator<Item = &'a xai_hooks_plugins_types::HookInfo>,
) -> bool {
    let unpinned: Vec<_> = hooks.filter(|h| !h.pinned).collect();
    unpinned.is_empty() || unpinned.iter().any(|h| !h.disabled)
}

/// Whether removing this hook's source would touch a managed-policy hook (`x` removes the whole `source_dir`, so the gate is source-level).
pub(crate) fn hook_source_pinned(
    hooks: &[xai_hooks_plugins_types::HookInfo],
    source_dir: &str,
) -> bool {
    hooks.iter().any(|h| h.source_dir == source_dir && h.pinned)
}

/// Filter items by enabled/disabled status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusFilter {
    #[default]
    All,
    Enabled,
    Disabled,
}

impl StatusFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Enabled => "Enabled",
            Self::Disabled => "Disabled",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Enabled,
            Self::Enabled => Self::Disabled,
            Self::Disabled => Self::All,
        }
    }

    pub fn matches(self, enabled: bool) -> bool {
        match self {
            Self::All => true,
            Self::Enabled => enabled,
            Self::Disabled => !enabled,
        }
    }
}

/// What a button does when activated (clicked or keyboard shortcut).
#[derive(Debug, Clone)]
pub enum ButtonAction {
    /// Execute a hooks action via ACP (no args needed).
    HooksAction(xai_hooks_plugins_types::HooksAction),
    /// Execute a plugins action via ACP (no args needed).
    PluginsAction(xai_hooks_plugins_types::PluginsAction),
    /// Remove the hook under the cursor (uses source_dir from selected hook).
    RemoveSelectedHook,
    /// Toggle enable/disable on the hook under the cursor.
    ToggleSelectedHook,
    /// Toggle enable/disable on the plugin under the cursor.
    ToggleSelectedPlugin,
    /// Toggle enable/disable on the skill under the cursor.
    ToggleSelectedSkill,
    /// Toggle enable/disable on the MCP server under the cursor.
    ToggleSelectedMcpServer,
    /// Trigger MCP auth for the selected server.
    McpAuthTrigger,
    /// Add an MCP server (parsed from inline input).
    AddMcpServer {
        name: String,
        config: Box<xai_grok_shell::util::config::McpServerConfig>,
    },
    /// Remove the selected MCP server from config.toml.
    RemoveSelectedMcpServer,
    /// Reload the skills list (re-fetch from shell).
    ReloadSkills,
    /// Refresh MCP server list (re-fetch from shell).
    RefreshMcpList,
    /// Open grok.com connectors page (MCP tab: press `o`).
    OpenManagedConnectors,
    /// Update (fetch latest from source) the selected plugin.
    UpdateSelectedPlugin,
    /// Uninstall the selected plugin.
    UninstallSelectedPlugin,
    /// Install the selected marketplace plugin.
    InstallSelectedMarketplacePlugin,
    /// Update the selected marketplace plugin.
    UpdateSelectedMarketplacePlugin,
    /// Uninstall the selected marketplace plugin.
    UninstallSelectedMarketplacePlugin,
    /// Execute a marketplace action via ACP.
    MarketplaceAction(xai_hooks_plugins_types::MarketplaceAction),

    /// Remove the marketplace source under the cursor (unconfigure it and uninstall all its plugins).
    RemoveSelectedMarketplaceSource,
    ToggleExpand,
    /// Cycle the status filter: All, Enabled, Disabled, back to All.
    CycleFilter,
    /// Enter input mode: show an inline form so the user can type arguments, then submit the full command on Enter.
    StartInput {
        /// Command prefix used to build the typed action on submit.
        command_prefix: String,
        /// Field specifications for the form (one per input field).
        fields: Vec<FieldSpec>,
    },
}

/// Specification for a single input field in the modal form.
#[derive(Debug, Clone)]
pub struct FieldSpec {
    /// Human-readable label shown before the input field (e.g., "Name").
    pub label: String,
    /// Whether the field must be non-empty to submit.
    pub required: bool,
    /// Placeholder text shown when the field is empty.
    pub placeholder: Option<String>,
}

/// Inline input state for commands that need one or more arguments.
#[derive(Debug, Clone)]
pub struct ModalInput {
    /// Command prefix used to build the typed action on submit.
    pub command_prefix: String,
    fields: Vec<ModalInputField>,
    /// Index of the currently focused field.
    focused: usize,
    /// Inline error cleared by text edits, completion, or field navigation.
    pub error: Option<String>,
}

/// State for a single input field in the modal form.
#[derive(Debug, Clone)]
pub struct ModalInputField {
    /// Human-readable label shown before the input field.
    label: String,
    editor: LineEditor,
    /// Whether the field must be non-empty to submit.
    required: bool,
    /// Placeholder text shown when the field is empty.
    placeholder: Option<String>,
}

impl ModalInputField {
    fn new(spec: FieldSpec) -> Self {
        Self {
            label: spec.label,
            editor: LineEditor::default(),
            required: spec.required,
            placeholder: spec.placeholder,
        }
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn text(&self) -> &str {
        self.editor.text()
    }

    pub fn cursor_byte(&self) -> usize {
        self.editor.cursor_byte()
    }

    pub fn required(&self) -> bool {
        self.required
    }

    pub fn placeholder(&self) -> Option<&str> {
        self.placeholder.as_deref()
    }

    pub(crate) fn set_text(&mut self, text: impl Into<String>) {
        self.editor.set_text(text);
    }

    #[cfg(test)]
    fn set_cursor_byte(&mut self, cursor_byte: usize) -> LineEditOutcome {
        self.editor.set_cursor_byte(cursor_byte)
    }

    fn insert_paste(&mut self, text: &str) -> LineEditOutcome {
        self.editor.insert_paste(text)
    }

    fn handle_key(&mut self, key: &KeyEvent) -> LineEditOutcome {
        self.editor.handle_key(key)
    }

    pub(crate) fn viewport(&self, width: usize) -> xai_ratatui_textarea::SingleLineViewport {
        self.editor.viewport(width)
    }
}

impl ModalInput {
    pub fn from_specs(command_prefix: String, specs: Vec<FieldSpec>) -> Self {
        debug_assert!(!specs.is_empty(), "ModalInput needs at least one field");
        let fields = specs.into_iter().map(ModalInputField::new).collect();
        Self {
            command_prefix,
            fields,
            focused: 0,
            error: None,
        }
    }

    pub fn fields(&self) -> &[ModalInputField] {
        &self.fields
    }

    pub fn field(&self, index: usize) -> Option<&ModalInputField> {
        self.fields.get(index)
    }

    #[cfg(test)]
    fn field_mut(&mut self, index: usize) -> Option<&mut ModalInputField> {
        self.fields.get_mut(index)
    }

    pub fn focused_index(&self) -> usize {
        self.focused
    }

    fn focused_field_mut(&mut self) -> Option<&mut ModalInputField> {
        self.fields.get_mut(self.focused)
    }

    /// Whether there are multiple fields to navigate between.
    pub fn is_multi_field(&self) -> bool {
        self.fields.len() > 1
    }

    /// Collect all field texts into a Vec for submission.
    pub fn field_texts(&self) -> Vec<String> {
        self.fields
            .iter()
            .map(|field| field.text().to_owned())
            .collect()
    }

    /// Process a key event on the input form.
    /// Returns what the caller should do (submit, cancel, nothing, etc.) without coupling to `AgentView` or `InputOutcome`.
    pub fn handle_key(&mut self, key: &KeyEvent) -> ModalInputOutcome {
        match key {
            KeyEvent {
                code: KeyCode::Esc, ..
            } => ModalInputOutcome::Cancel,

            KeyEvent {
                code: KeyCode::Enter,
                ..
            } => {
                let field_texts = self.field_texts();
                let empty_required: Vec<&str> = self
                    .fields
                    .iter()
                    .enumerate()
                    .filter(|(i, f)| {
                        f.required() && field_texts.get(*i).is_none_or(|t| t.trim().is_empty())
                    })
                    .map(|(_, f)| f.label())
                    .collect();
                if !empty_required.is_empty() {
                    self.error = Some(format!("Required: {}", empty_required.join(", ")));
                    return ModalInputOutcome::Changed;
                }
                ModalInputOutcome::Submit {
                    command_prefix: self.command_prefix.clone(),
                    field_texts,
                }
            }

            _ if crate::input::key::is_shift_tab(key) => {
                if !self.is_multi_field() {
                    return ModalInputOutcome::Unchanged;
                }
                self.error = None;
                self.focused = if self.focused == 0 {
                    self.fields.len() - 1
                } else {
                    self.focused - 1
                };
                ModalInputOutcome::Changed
            }
            _ if crate::input::key::KeyShortcut::key(KeyCode::Tab).matches(key) => {
                if self.is_multi_field() {
                    self.error = None;
                    self.focused = (self.focused + 1) % self.fields.len();
                    return ModalInputOutcome::Changed;
                }
                let completed = self.focused_field_mut().and_then(|field| {
                    let partial = field
                        .text()
                        .get(..field.cursor_byte())
                        .unwrap_or("")
                        .to_owned();
                    tab_complete_path(&partial)
                });
                if let Some(completed) = completed {
                    if let Some(field) = self.focused_field_mut() {
                        field.set_text(completed);
                    }
                    self.error = None;
                    return ModalInputOutcome::Changed;
                }
                ModalInputOutcome::Unchanged
            }

            _ if crate::input::key::is_paste_key(key) => {
                let Some(clip) = crate::clipboard::system_clipboard_get() else {
                    return ModalInputOutcome::Unchanged;
                };
                let outcome = self
                    .focused_field_mut()
                    .map_or(LineEditOutcome::Unhandled, |field| {
                        field.insert_paste(&clip)
                    });
                if outcome == LineEditOutcome::TextChanged {
                    self.error = None;
                    ModalInputOutcome::Changed
                } else {
                    ModalInputOutcome::Unchanged
                }
            }

            _ => {
                let outcome = self
                    .focused_field_mut()
                    .map_or(LineEditOutcome::Unhandled, |field| field.handle_key(key));
                self.finish_line_edit(outcome)
            }
        }
    }

    fn finish_line_edit(&mut self, outcome: LineEditOutcome) -> ModalInputOutcome {
        match outcome {
            LineEditOutcome::TextChanged => {
                self.error = None;
                ModalInputOutcome::Changed
            }
            LineEditOutcome::HandledNoChange | LineEditOutcome::CursorChanged => {
                ModalInputOutcome::Changed
            }
            LineEditOutcome::Unhandled => ModalInputOutcome::Unchanged,
        }
    }

    fn insert_paste(&mut self, text: &str) -> bool {
        let outcome = self
            .focused_field_mut()
            .map_or(LineEditOutcome::Unhandled, |field| field.insert_paste(text));
        if outcome == LineEditOutcome::TextChanged {
            self.error = None;
            true
        } else {
            false
        }
    }
}

/// Result of processing a key event on the modal input form.
#[derive(Debug)]
pub enum ModalInputOutcome {
    /// Event was consumed and a redraw is needed.
    Changed,
    /// No state change, skip redraw.
    Unchanged,
    /// User pressed Esc, close the input form.
    Cancel,
    /// User pressed Enter and all required fields are filled.
    Submit {
        command_prefix: String,
        field_texts: Vec<String>,
    },
}

#[derive(Debug, Clone)]
pub struct McpSetupFormState {
    pub server_name: String,
    pub field: crate::views::mcps_modal::McpSetupField,
    pub selected: usize,
    pub error: Option<String>,
}

impl McpSetupFormState {
    pub fn new(server: &crate::views::mcps_modal::McpServerInfo) -> Option<Self> {
        let setup = server.setup.as_ref()?.clone();
        Self::from_setup(server.name.clone(), setup, server.setup_values.clone())
    }

    pub fn from_setup(
        server_name: String,
        setup: crate::views::mcps_modal::McpSetupConfig,
        values: std::collections::HashMap<String, String>,
    ) -> Option<Self> {
        if setup.fields.len() != 1 {
            return None;
        }
        let field = setup.fields.into_iter().next()?;
        if field.options.is_empty() {
            return None;
        }
        let selected = values
            .get(&field.id)
            .or(field.default.as_ref())
            .and_then(|value| {
                field
                    .options
                    .iter()
                    .position(|option| option.value == *value)
            })
            .unwrap_or(0);
        Some(Self {
            server_name,
            field,
            selected,
            error: None,
        })
    }

    pub fn selected_value(&self) -> Option<String> {
        self.field
            .options
            .get(self.selected)
            .map(|option| option.value.clone())
    }

    pub fn values(&self) -> Option<std::collections::HashMap<String, String>> {
        let mut values = std::collections::HashMap::new();
        values.insert(self.field.id.clone(), self.selected_value()?);
        Some(values)
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> McpSetupOutcome {
        match key.code {
            KeyCode::Esc => McpSetupOutcome::Cancel,
            KeyCode::Up | KeyCode::Char('k') => {
                self.error = None;
                if self.selected > 0 {
                    self.selected -= 1;
                }
                McpSetupOutcome::Changed
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.error = None;
                if self.selected + 1 < self.field.options.len() {
                    self.selected += 1;
                }
                McpSetupOutcome::Changed
            }
            KeyCode::Enter => {
                if self.selected_value().is_none() {
                    self.error = Some("Select an option".to_string());
                    McpSetupOutcome::Changed
                } else {
                    McpSetupOutcome::Submit
                }
            }
            _ => McpSetupOutcome::Unchanged,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpSetupOutcome {
    Changed,
    Unchanged,
    Cancel,
    Submit,
}

/// Concrete action to run after the user presses `y` on a confirmation overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmationAction {
    /// Replay a hooks action (e.g. remove a hook source directory).
    Hooks(xai_hooks_plugins_types::HooksAction),
    /// Replay a plugins action (e.g. uninstall; may still be `confirmed: false` so multi-plugin repos can return a second server-owned prompt).
    Plugins(xai_hooks_plugins_types::PluginsAction),
    /// Replay a marketplace action (uninstall plugin or remove source).
    Marketplace(xai_hooks_plugins_types::MarketplaceAction),
    /// Delete a removable (local) MCP server by name.
    DeleteMcpServer { server_name: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModalMessage {
    Error(String),
    /// Same covering overlay and any-key dismissal as [`Self::Error`], but rendered in the secondary text color: a policy notice, not a failure.
    Info(String),
    Confirmation {
        message: String,
        action: ConfirmationAction,
        pending_entry_index: Option<usize>,
    },
}

/// A rendered button's hit area and associated action.
#[derive(Debug, Clone)]
pub struct ButtonArea {
    pub rect: Rect,
    pub action: ButtonAction,
    pub key: char,
}

/// Transient, non-covering feedback shown after an extensions action completes.
/// The list, the thing that actually changed (a bumped version, a refreshed list), stays visible.
/// Auto-expires via a per-tick countdown, mirroring `AgentView::toast`.
#[derive(Debug, Clone)]
pub struct ActionResultNotice {
    /// Full result text (used verbatim for the tab-wide status line).
    pub message: String,
    /// Row to anchor a badge to; `None` renders a tab-wide status line.
    pub entry_index: Option<usize>,
    /// Remaining animation ticks before auto-dismiss.
    pub ticks_remaining: u16,
}

/// How long a result notice stays on screen, in animation ticks (~2.5s at 30fps).
pub const RESULT_NOTICE_TICKS: u16 = 75;

/// Single source of truth for the McpServers tab action keys.
/// Consumed by the renderer (hint bar), the picker (`PickerConfig::action_keys`), and `resolve_key` (must have a matching arm for every entry).
pub const MCP_SERVERS_ACTION_KEYS: &[(char, &str)] = &[
    (MCP_SERVERS_REFRESH_KEY, "refresh"),
    ('a', "add"),
    ('i', "auth"),
    (' ', "toggle"),
    ('x', "remove"),
];

/// Footer label for the MCP tab Ctrl+O shortcut (not in [`MCP_SERVERS_ACTION_KEYS`]).
pub const MCP_SERVERS_OPEN_CONNECTORS_FOOTER: &str = "ctrl-o open";

/// Map an action key character to its display string for shortcut hints. Single source of truth
/// shared by [`render_extensions_modal`] (footer shortcuts) and
/// [`crate::views::picker::render_picker`] (hint bar). Returns `""` for unmapped characters.
pub fn action_key_display(ch: char) -> &'static str {
    match ch {
        ' ' => "space",
        'a' => "a",
        'd' => "d",
        'e' => "e",
        'f' => "f",
        'i' => "i",
        'o' => "o",
        'r' => "r",
        'u' => "u",
        'x' => "x",
        _ => "",
    }
}

/// Row-scoped action verbs shared by the footer labels and the row hints, so the two cannot drift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionVerb {
    Install,
    Update,
    Uninstall,
    RemoveSource,
    EnableDisable,
}

impl ActionVerb {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Update => "update",
            Self::Uninstall => "uninstall",
            Self::RemoveSource => "remove source",
            Self::EnableDisable => "enable/disable",
        }
    }
}

/// Per-tab action keys for the extensions modal (footer, picker, telemetry). Space stays labeled
/// `"toggle"` on the wire for telemetry / picker identity. User-facing copy remaps via
/// [`action_key_footer_desc`] / [`action_key_cheatsheet_desc`].
pub fn extensions_action_keys(tab: ExtensionsTab) -> Vec<(char, &'static str)> {
    match tab {
        ExtensionsTab::Hooks => vec![
            ('r', "reload"),
            ('a', "add"),
            (' ', "toggle"),
            ('x', "remove"),
        ],
        ExtensionsTab::Plugins => vec![
            ('r', "reload"),
            ('u', ActionVerb::Update.label()),
            ('a', ActionVerb::Install.label()),
            (' ', "toggle"),
            ('x', ActionVerb::Uninstall.label()),
        ],
        ExtensionsTab::Marketplace => vec![
            ('i', ActionVerb::Install.label()),
            ('r', "refresh"),
            ('u', ActionVerb::Update.label()),
            ('a', "add source"),
            ('d', ActionVerb::Uninstall.label()),
            ('x', ActionVerb::RemoveSource.label()),
        ],
        ExtensionsTab::Skills => vec![(' ', "toggle"), ('f', "filter"), ('r', "reload")],
        ExtensionsTab::Workflows => vec![('r', "reload")],
        ExtensionsTab::McpServers => MCP_SERVERS_ACTION_KEYS.to_vec(),
    }
}

/// Footer verb for an action key.
/// Uses the state's published `entry_data_indices` / `entry_group_keys` (input handling, unit tests).
pub fn action_key_footer_desc(
    ch: char,
    desc: &'static str,
    state: &ExtensionsModalState,
) -> &'static str {
    action_key_footer_desc_for_mapping(
        ch,
        desc,
        state,
        &state.entry_data_indices,
        &state.entry_group_keys,
        state.picker_state.selected,
    )
}

/// Like [`action_key_footer_desc`], but resolves the Space enable/disable verb from freshly built entry-mapping slices (render path).
/// The render path then need not publish `state.entry_*` before paint.
fn action_key_footer_desc_for_mapping(
    ch: char,
    desc: &'static str,
    state: &ExtensionsModalState,
    entry_data_indices: &[Option<usize>],
    entry_group_keys: &[Option<String>],
    selected: usize,
) -> &'static str {
    if ch == ' ' && desc == "toggle" {
        match selected_item_enabled_at(state, entry_data_indices, entry_group_keys, selected) {
            Some(true) => "disable",
            Some(false) => "enable",
            None => ActionVerb::EnableDisable.label(),
        }
    } else {
        desc
    }
}

/// The Marketplace row under the cursor, as the footer sees it.
enum MarketplaceRow<'a> {
    Source,
    Plugin(&'a xai_hooks_plugins_types::MarketplacePluginEntry),
    /// Empty list, or a selection the entry maps cannot place: only `add source` applies.
    Empty,
}

/// Resolve the selected Marketplace row once per frame from freshly built entry-mapping slices.
/// `None` off the Marketplace tab, where the footer never suppresses.
fn marketplace_selected_row<'a>(
    state: &'a ExtensionsModalState,
    entry_labels: &[String],
    entry_data_indices: &[Option<usize>],
    entry_group_keys: &[Option<String>],
    selected: usize,
) -> Option<MarketplaceRow<'a>> {
    if !matches!(state.active_tab, ExtensionsTab::Marketplace) {
        return None;
    }
    if entry_group_keys.get(selected).is_some_and(Option::is_some) {
        return Some(MarketplaceRow::Source);
    }
    let TabDataState::Loaded(data) = &state.marketplace_data else {
        return Some(MarketplaceRow::Empty);
    };
    let plugin = resolve_marketplace_selection_at(
        &data.sources,
        entry_labels,
        entry_data_indices,
        entry_group_keys,
        selected,
    )
    .and_then(|(si, pi)| data.sources.get(si)?.plugins.get(pi?));
    Some(plugin.map_or(MarketplaceRow::Empty, MarketplaceRow::Plugin))
}

/// Marketplace footer: source rows advertise source verbs, plugin rows advertise the plugin verbs
/// their install status admits; an empty list keeps only `add source`.
fn marketplace_key_suppressed(ch: char, row: &MarketplaceRow<'_>) -> bool {
    let status = match row {
        MarketplaceRow::Plugin(plugin) => Some(plugin.install_status.as_str()),
        MarketplaceRow::Source | MarketplaceRow::Empty => None,
    };
    match ch {
        'a' => matches!(row, MarketplaceRow::Plugin(_)),
        'x' => !matches!(row, MarketplaceRow::Source),
        'i' => status != Some("not_installed"),
        'u' => status != Some("update_available"),
        'd' => !matches!(status, Some("installed" | "update_available")),
        _ => false,
    }
}

/// Resolve a Marketplace picker entry to `(source_index, Option<plugin_index_within_source>)`.
/// Source headers carry the source index as their group key; plugin entries carry it as their
/// data index and are matched to a plugin by label (`entry_labels` holds `plugin.name` there).
fn resolve_marketplace_selection_at(
    sources: &[xai_hooks_plugins_types::MarketplaceScanResult],
    entry_labels: &[String],
    entry_data_indices: &[Option<usize>],
    entry_group_keys: &[Option<String>],
    selected: usize,
) -> Option<(usize, Option<usize>)> {
    if let Some(group_key) = entry_group_keys.get(selected).and_then(|k| k.as_ref()) {
        let source_idx = group_key.parse::<usize>().ok()?;
        sources.get(source_idx)?;
        return Some((source_idx, None));
    }
    let source_idx = data_index_at(entry_data_indices, selected)?;
    let source = sources.get(source_idx)?;
    let label = entry_labels.get(selected)?;
    let plugin_idx = source.plugins.iter().position(|p| p.name == *label)?;
    Some((source_idx, Some(plugin_idx)))
}

/// Whether removal can succeed for the Hooks-tab selection (`HookInfo::removable`): only user-registered directories without a managed-policy member are.
/// The `hook_source_pinned` check backstops older shells whose `removable` reflects registration alone; a current shell already reports `removable: false` on every member of a pinned source, so the check is redundant there.
/// Headers resolve via group key.
fn selected_hook_source_removable_at(
    state: &ExtensionsModalState,
    entry_data_indices: &[Option<usize>],
    entry_group_keys: &[Option<String>],
    selected: usize,
) -> bool {
    if !matches!(state.active_tab, ExtensionsTab::Hooks) {
        // Other tabs manage their own action sets; never suppress here.
        return true;
    }
    let TabDataState::Loaded(ref data) = state.hooks_data else {
        return true;
    };
    if let Some(source_dir) = entry_group_keys.get(selected).and_then(|k| k.as_ref()) {
        return data
            .hooks
            .iter()
            .any(|h| &h.source_dir == source_dir && h.removable)
            && !hook_source_pinned(&data.hooks, source_dir);
    }
    let Some(idx) = data_index_at(entry_data_indices, selected) else {
        return true;
    };
    data.hooks
        .get(idx)
        .is_none_or(|h| h.removable && !hook_source_pinned(&data.hooks, &h.source_dir))
}

/// Hooks-tab selections the dispatcher would refuse to toggle: a pinned hook row, or a group header whose group has no unpinned members.
/// Headers resolve via group key (they carry no data index).
fn selected_hook_policy_enforced_at(
    state: &ExtensionsModalState,
    entry_data_indices: &[Option<usize>],
    entry_group_keys: &[Option<String>],
    selected: usize,
) -> bool {
    if !matches!(state.active_tab, ExtensionsTab::Hooks) {
        return false;
    }
    let TabDataState::Loaded(ref data) = state.hooks_data else {
        return false;
    };
    if let Some(source_dir) = entry_group_keys.get(selected).and_then(|k| k.as_ref()) {
        // Headers: policy-locked only when every member is pinned.
        let mut members = data.hooks.iter().filter(|h| &h.source_dir == source_dir);
        return members.all(|h| h.pinned);
    }
    let Some(idx) = data_index_at(entry_data_indices, selected) else {
        return false;
    };
    data.hooks.get(idx).is_some_and(|h| h.pinned)
}

/// MCP-tab selection on a policy-blocked server row: Space would only round-trip to the shell for
/// a refusal.
fn selected_mcp_policy_blocked_at(
    state: &ExtensionsModalState,
    entry_data_indices: &[Option<usize>],
    selected: usize,
) -> bool {
    if !matches!(state.active_tab, ExtensionsTab::McpServers) {
        return false;
    }
    let TabDataState::Loaded(ref servers) = state.mcps_data else {
        return false;
    };
    data_index_at(entry_data_indices, selected)
        .and_then(|idx| servers.get(idx))
        .is_some_and(|s| {
            s.status == crate::views::mcps_modal::McpServerDisplayStatus::BlockedByPolicy
        })
}

pub fn action_key_cheatsheet_desc(ch: char, desc: &'static str) -> &'static str {
    if ch == ' ' && desc == "toggle" {
        ActionVerb::EnableDisable.label()
    } else {
        desc
    }
}

fn data_index_at(entry_data_indices: &[Option<usize>], selected: usize) -> Option<usize> {
    entry_data_indices.get(selected).copied().flatten()
}

/// Resolve picker selection to `(server_index, tool_index)` for an MCP tool row.
/// Uses the given entry-mapping slices (not necessarily yet published on `state`).
fn selected_mcp_tool_at(
    entry_data_indices: &[Option<usize>],
    entry_group_keys: &[Option<String>],
    selected: usize,
) -> Option<(usize, usize)> {
    if entry_group_keys.get(selected)?.is_some() {
        return None;
    }
    let parent_si = data_index_at(entry_data_indices, selected)?;
    let parent_pos = (0..selected).rev().find(|&i| {
        entry_group_keys
            .get(i)
            .and_then(|k| k.as_ref())
            .is_some_and(|k| k.starts_with("mcp-tools:"))
    })?;
    Some((parent_si, selected - parent_pos - 1))
}

/// Whether the selected row is enabled, using the given entry-mapping slices.
/// The render path can then resolve Space enable/disable without an early `state.entry_*` publish.
fn selected_item_enabled_at(
    state: &ExtensionsModalState,
    entry_data_indices: &[Option<usize>],
    entry_group_keys: &[Option<String>],
    selected: usize,
) -> Option<bool> {
    match state.active_tab {
        ExtensionsTab::Plugins => {
            let idx = data_index_at(entry_data_indices, selected)?;
            match &state.plugins_data {
                TabDataState::Loaded(data) => data.plugins.get(idx).map(|p| p.enabled),
                _ => None,
            }
        }
        ExtensionsTab::Hooks => {
            let idx = data_index_at(entry_data_indices, selected)?;
            match &state.hooks_data {
                TabDataState::Loaded(data) => {
                    let hook = data.hooks.get(idx)?;
                    if state.hooks_collapsed_groups.contains(&hook.source_dir) {
                        Some(hook_group_any_enabled(
                            data.hooks
                                .iter()
                                .filter(|h| h.source_dir == hook.source_dir),
                        ))
                    } else {
                        Some(!hook.disabled)
                    }
                }
                _ => None,
            }
        }
        ExtensionsTab::Skills => {
            let idx = data_index_at(entry_data_indices, selected)?;
            match &state.skills_data {
                TabDataState::Loaded(listing) => listing.skills.get(idx).map(|s| s.enabled),
                _ => None,
            }
        }
        ExtensionsTab::McpServers => match &state.mcps_data {
            TabDataState::Loaded(servers) => {
                if let Some((si, ti)) =
                    selected_mcp_tool_at(entry_data_indices, entry_group_keys, selected)
                {
                    return servers
                        .get(si)
                        .and_then(|s| s.tools.get(ti))
                        .map(|t| t.enabled);
                }
                let idx = data_index_at(entry_data_indices, selected)?;
                servers.get(idx).map(|s| s.enabled)
            }
            _ => None,
        },
        ExtensionsTab::Marketplace => None,
        ExtensionsTab::Workflows => None,
    }
}

/// Build the full list of hint items for a given extensions tab.
/// The current section lists all tab action keys, not just the compact subset shown in the bottom bar.
pub fn tab_all_hints(tab: ExtensionsTab) -> Vec<crate::views::shortcuts_bar::HintItem> {
    use crate::input::key::KeyShortcut;
    use crate::views::shortcuts_bar::HintItem;
    use crossterm::event::{KeyCode, KeyModifiers};

    let mut hints: Vec<HintItem> = Vec::new();
    for (ch, label) in extensions_action_keys(tab) {
        let display_key = KeyShortcut::new(KeyCode::Char(ch), KeyModifiers::NONE);
        let mut item = HintItem::new(display_key, action_key_cheatsheet_desc(ch, label));
        if ch == ' ' {
            item.custom_display = Some("Space");
        }
        hints.push(item);
    }
    // Common navigation.
    hints.push(HintItem::paired(crate::key!('j'), crate::key!('k'), "nav"));
    hints.push(HintItem::new(crate::key!(Tab), "switch tab"));
    hints.push(HintItem::new(crate::key!('/'), "search"));
    hints.push(HintItem::new(crate::key!(Enter), "expand"));
    hints.push(HintItem::new(crate::key!(Esc), "close"));
    hints
}

pub fn action_telemetry_label(tab: ExtensionsTab, ch: char) -> Option<String> {
    extensions_action_keys(tab)
        .iter()
        .find(|&&(c, _)| c == ch)
        .map(|&(_, label)| label.replace(' ', "_"))
}

/// Resolve a key press to a button action based on the active tab.
pub fn resolve_key(tab: ExtensionsTab, ch: char) -> Option<ButtonAction> {
    use xai_hooks_plugins_types::{HooksAction, MarketplaceAction, PluginsAction};

    match (tab, ch) {
        // Plugins tab
        (ExtensionsTab::Plugins, 'r') => Some(ButtonAction::PluginsAction(PluginsAction::Reload)),
        // Update (fetch latest from source) the selected installed plugin.
        (ExtensionsTab::Plugins, 'u') => Some(ButtonAction::UpdateSelectedPlugin),
        (ExtensionsTab::Marketplace, 'u') => Some(ButtonAction::UpdateSelectedMarketplacePlugin),
        (ExtensionsTab::Plugins, 'a') => Some(ButtonAction::StartInput {
            command_prefix: "plugins_install".into(),
            fields: vec![FieldSpec {
                label: "Source".into(),
                required: true,
                placeholder: Some("owner/repo, URL, or local path".into()),
            }],
        }),
        // Toggle enable/disable on the selected plugin.
        (ExtensionsTab::Plugins, ' ') => Some(ButtonAction::ToggleSelectedPlugin),
        (ExtensionsTab::Plugins, 'x') => Some(ButtonAction::UninstallSelectedPlugin),
        // Hooks tab
        (ExtensionsTab::Hooks, 'r') => Some(ButtonAction::HooksAction(HooksAction::Reload)),
        (ExtensionsTab::Hooks, 'a') => Some(ButtonAction::StartInput {
            command_prefix: "hooks_add".into(),
            fields: vec![FieldSpec {
                label: "Path".into(),
                required: true,
                placeholder: None,
            }],
        }),
        // Remove acts on the selected hook, resolved at dispatch time
        (ExtensionsTab::Hooks, 'x') => Some(ButtonAction::RemoveSelectedHook),
        // Toggle enable/disable on the selected hook.
        (ExtensionsTab::Hooks, ' ') => Some(ButtonAction::ToggleSelectedHook),
        // Marketplace tab
        (ExtensionsTab::Marketplace, 'i') => Some(ButtonAction::InstallSelectedMarketplacePlugin),
        (ExtensionsTab::Marketplace, 'r') => Some(ButtonAction::MarketplaceAction(
            MarketplaceAction::Refresh {
                source_url_or_path: None,
            },
        )),
        (ExtensionsTab::Marketplace, 'd') => Some(ButtonAction::UninstallSelectedMarketplacePlugin),
        (ExtensionsTab::Marketplace, 'a') => Some(ButtonAction::StartInput {
            command_prefix: "marketplace_add_source".into(),
            fields: vec![FieldSpec {
                label: "Source".into(),
                required: true,
                placeholder: Some("owner/repo, git URL, or local path".into()),
            }],
        }),
        (ExtensionsTab::Marketplace, 'x') => Some(ButtonAction::RemoveSelectedMarketplaceSource),
        (ExtensionsTab::Skills, ' ') => Some(ButtonAction::ToggleSelectedSkill),
        (ExtensionsTab::Skills, 'r') => Some(ButtonAction::ReloadSkills),
        (ExtensionsTab::Skills, 'f') => Some(ButtonAction::CycleFilter),
        // Shares ReloadSkills: its router arm refetches skills and workflows.
        (ExtensionsTab::Workflows, 'r') => Some(ButtonAction::ReloadSkills),
        (ExtensionsTab::McpServers, 'a') => Some(ButtonAction::StartInput {
            command_prefix: "mcp_add".into(),
            // URL is required, Name is optional (auto-derived from URL), so URL goes first to match the natural typing order
            // `build_action_from_input` reads matching indices.
            fields: vec![
                FieldSpec {
                    label: "URL / Command".into(),
                    required: true,
                    placeholder: Some("https://... or command [args...]".into()),
                },
                FieldSpec {
                    label: "Name".into(),
                    required: false,
                    placeholder: Some("Auto generated by URL".into()),
                },
            ],
        }),
        (ExtensionsTab::McpServers, 'x') => Some(ButtonAction::RemoveSelectedMcpServer),
        (ExtensionsTab::McpServers, MCP_SERVERS_REFRESH_KEY) => Some(ButtonAction::RefreshMcpList),
        (ExtensionsTab::McpServers, ' ') => Some(ButtonAction::ToggleSelectedMcpServer),
        (ExtensionsTab::McpServers, 'i') => Some(ButtonAction::McpAuthTrigger),
        (ExtensionsTab::Hooks, 'f') => Some(ButtonAction::CycleFilter),
        (ExtensionsTab::Plugins, 'f') => Some(ButtonAction::CycleFilter),
        (ExtensionsTab::McpServers, 'f') => Some(ButtonAction::CycleFilter),
        _ => None,
    }
}

/// Tab-complete a partial path by listing directory entries. Returns the longest common prefix
/// among matches, or `None` if no matches or the path doesn't exist.
pub fn tab_complete_path(partial: &str) -> Option<String> {
    use std::path::Path;

    if partial.is_empty() {
        return None;
    }

    // Expand ~ to home directory.
    let expanded = if let Some(rest) = partial.strip_prefix('~') {
        let home = xai_dirs::home_dir()?;
        if rest.is_empty() || rest == "/" {
            home.to_string_lossy().to_string() + "/"
        } else {
            home.join(rest.strip_prefix('/').unwrap_or(rest))
                .to_string_lossy()
                .to_string()
        }
    } else {
        partial.to_string()
    };

    let path = Path::new(&expanded);

    // If path is an existing directory (ends with /), list its contents.
    if path.is_dir() && expanded.ends_with('/') {
        let mut entries: Vec<String> = std::fs::read_dir(path)
            .ok()?
            .filter_map(|e| e.ok())
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                let full = path.join(&name);
                if full.is_dir() {
                    format!("{expanded}{name}/")
                } else {
                    format!("{expanded}{name}")
                }
            })
            .collect();
        entries.sort();
        if entries.len() == 1 {
            return Some(entries.into_iter().next().unwrap());
        }
        if entries.len() > 1 {
            return Some(longest_common_prefix(&entries));
        }
        return None;
    }

    // Partial filename: complete in parent directory.
    let parent = path.parent()?;
    let prefix = path.file_name()?.to_string_lossy().to_string();

    if !parent.is_dir() {
        return None;
    }

    let mut matches: Vec<String> = std::fs::read_dir(parent)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.starts_with(&prefix) && !name.starts_with('.')
        })
        .map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let full = parent.join(&name);
            let parent_str = if expanded.contains('/') {
                expanded
                    .rsplit_once('/')
                    .map(|(p, _)| format!("{p}/"))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if full.is_dir() {
                format!("{parent_str}{name}/")
            } else {
                format!("{parent_str}{name}")
            }
        })
        .collect();

    matches.sort();
    if matches.is_empty() {
        return None;
    }
    if matches.len() == 1 {
        return Some(matches.into_iter().next().unwrap());
    }
    Some(longest_common_prefix(&matches))
}

/// Find the longest common prefix among a sorted list of strings.
fn longest_common_prefix(strings: &[String]) -> String {
    if strings.is_empty() {
        return String::new();
    }
    let Some(first) = strings.first() else {
        return String::new();
    };
    let Some(last) = strings.last() else {
        return String::new();
    };
    first
        .chars()
        .zip(last.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a)
        .collect()
}
/// Collect characters from `text` until the accumulated display width reaches `max_w`.
/// Prevents wide characters (CJK, emoji) from overflowing a fixed-width column.
fn take_by_width(text: &str, max_w: usize) -> String {
    let mut w = 0;
    text.chars()
        .take_while(|c| {
            let cw = unicode_width::UnicodeWidthChar::width(*c).unwrap_or(0);
            if w + cw > max_w {
                return false;
            }
            w += cw;
            true
        })
        .collect()
}

/// Build a typed action from a multi-field form submission.
pub fn build_action_from_input(
    command_prefix: &str,
    field_texts: &[String],
) -> Option<ButtonAction> {
    use xai_hooks_plugins_types::{HooksAction, PluginsAction};

    let first = field_texts.first().map(|s| s.trim()).unwrap_or("");

    match command_prefix {
        "plugins_install" => Some(ButtonAction::PluginsAction(PluginsAction::Install {
            source: first.to_string(),
        })),
        "plugins_uninstall" => Some(ButtonAction::PluginsAction(PluginsAction::Uninstall {
            plugin_id: first.to_string(),
            confirmed: false,
        })),
        "hooks_add" => Some(ButtonAction::HooksAction(HooksAction::Add {
            path: first.to_string(),
        })),
        "hooks_remove" => Some(ButtonAction::HooksAction(HooksAction::Remove {
            path: first.to_string(),
        })),
        "marketplace_add_source" => Some(ButtonAction::MarketplaceAction(
            xai_hooks_plugins_types::MarketplaceAction::AddSource {
                url: first.to_string(),
            },
        )),
        "mcp_add" => {
            // Field order: [URL / Command, Name]. URL is required.
            let url_or_cmd = first.to_string();
            let name = field_texts
                .get(1)
                .map(|s| s.trim())
                .unwrap_or_default()
                .to_string();
            if url_or_cmd.is_empty() {
                return None;
            }
            parse_mcp_add_fields(&name, &url_or_cmd)
        }
        _ => None,
    }
}

/// Derive a server name from a URL by extracting a meaningful hostname segment.
///
/// `https://mcp.linear.app/mcp` becomes `linear`, and `https://example.com/mcp` becomes `example`.
fn derive_name_from_url(url: &str) -> String {
    url.split("://")
        .nth(1)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or("server")
        .split('.')
        .find(|seg| !seg.is_empty() && *seg != "mcp" && *seg != "www")
        .unwrap_or("server")
        .to_string()
}

/// Parse MCP add from separate name and url/command fields. If `name` is empty, derives a name from
/// the URL hostname. The `url_or_cmd` field is split on whitespace to extract the command and any
/// trailing args for stdio transport.
fn parse_mcp_add_fields(name: &str, url_or_cmd: &str) -> Option<ButtonAction> {
    use xai_grok_shell::util::config::{McpServerConfig, McpServerTransportConfig};

    let mut parts = url_or_cmd.split_whitespace();
    let command_or_url = parts.next()?;
    let rest: Vec<String> = parts.map(String::from).collect();

    let is_url = command_or_url.starts_with("http://") || command_or_url.starts_with("https://");

    let name = if name.is_empty() {
        if is_url {
            derive_name_from_url(command_or_url)
        } else {
            command_or_url.to_string()
        }
    } else {
        name.to_string()
    };

    let transport = if is_url {
        McpServerTransportConfig::StreamableHttp {
            url: command_or_url.to_string(),
            transport_type: None,
            bearer_token_env_var: None,
            bearer_token_file: None,
            headers: None,
            oauth_client_id: None,
            oauth_client_secret_env_var: None,
            oauth_scopes: None,
        }
    } else {
        McpServerTransportConfig::Stdio {
            command: command_or_url.to_string(),
            args: rest,
            env: None,
            cwd: None,
        }
    };

    Some(ButtonAction::AddMcpServer {
        name,
        config: Box::new(McpServerConfig {
            transport,
            enabled: true,
            oauth: None,
            setup: None,
            startup_timeout_sec: None,
            tool_timeout_sec: None,
            tool_timeouts: None,
            expose_image_base64: None,
        }),
    })
}

/// Per-tab data fetch state.
#[derive(Debug)]
pub enum TabDataState<T> {
    /// Fetch in progress (or not yet started).
    Loading,
    /// Data loaded successfully.
    Loaded(T),
    /// Fetch failed.
    Error(String),
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct WorkflowInfo {
    pub name: String,
    pub description: String,
    pub when_to_use: Option<String>,
    pub source: String,
    pub path: Option<String>,
}

/// State for the hooks/plugins modal popup.
pub struct ExtensionsModalState {
    /// Shared modal window chrome state (close button, tabs, footer shortcuts, popup area).
    pub window: ModalWindowState,
    /// Currently active tab (source of truth). `window.active_tab` (a `usize` index) is derived from
    /// this in the render path via `ExtensionsTab::ALL.position()`. Only this field should be mutated
    /// by input handlers; the window's copy is a rendering hint synced each frame.
    pub active_tab: ExtensionsTab,
    /// Session team principal for managed-connectors deep links in section copy.
    pub session_team_id: Option<String>,
    /// Wait overlay after opening grok.com/connectors. Cleared on MCP list refresh.
    pub managed_connectors_wait:
        Option<crate::views::managed_connectors_wait::ManagedConnectorsWaitState>,
    /// Hooks list data (fetched from shell).
    pub hooks_data: TabDataState<xai_hooks_plugins_types::HooksListResponse>,
    /// Plugins list data (fetched from shell).
    pub plugins_data: TabDataState<xai_hooks_plugins_types::PluginsListResponse>,
    /// Cached button hit areas from last render (for mouse click).
    pub button_areas: Vec<ButtonArea>,
    /// Active inline input (when the user is typing an argument for a command).
    /// `None` means normal button mode, `Some` means input mode.
    pub input: Option<ModalInput>,
    pub mcp_setup: Option<McpSetupFormState>,
    /// Modal message state (error, confirmation prompt, etc.).
    pub modal_message: Option<ModalMessage>,
    /// Description of an in-flight action (blocks buttons while set).
    pub pending_action: Option<String>,
    /// Picker entry index with an in-flight action (shown as inline badge).
    /// Not invalidated on entry-list changes (filter/refresh/tab-switch).
    /// Out-of-range is skipped at render time, but a stale-but-in-range index can decorate the wrong row.
    pub pending_entry_index: Option<usize>,
    /// Transient result feedback shown after an action succeeds: a right-aligned badge on `entry_index`'s row, or a tab-wide footer line when `None`.
    pub result_notice: Option<ActionResultNotice>,
    /// Last dispatched plugins action (for confirmation replay).
    pub last_plugins_action: Option<xai_hooks_plugins_types::PluginsAction>,
    /// Selected item index per tab (for j/k navigation).
    /// Maps visible row offset (relative to content top) to hook index.
    /// Rebuilt every render; used to resolve a mouse click to a hook selection.
    pub hooks_visible_map: Vec<Option<usize>>,
    pub hooks_selected: usize,
    pub plugins_selected: usize,
    /// Scroll offset per tab.
    pub hooks_scroll: usize,
    pub plugins_scroll: usize,
    /// Marketplace tab state.
    pub marketplace_data: TabDataState<xai_hooks_plugins_types::MarketplaceListResponse>,
    /// A marketplace list fetch is in flight.
    /// Overlapping list calls serialize on the shell's per-source cache lock and each re-scans every git source.
    /// Duplicates therefore multiply the slowest source's latency.
    pub marketplace_fetch_inflight: bool,
    /// A refetch arrived while one was in flight; it runs when the current fetch lands so post-action results stay fresh.
    pub marketplace_refetch_queued: bool,
    pub marketplace_selected: usize,
    pub marketplace_scroll: usize,
    /// Skills tab state.
    pub skills_data: TabDataState<SkillsListResponse>,
    /// The skills fetch whose answer the tab shows; see [`Self::next_skills_fetch`].
    pub skills_fetch: u64,
    pub skills_selected: usize,
    pub skills_scroll: usize,
    pub workflows_data: TabDataState<Vec<WorkflowInfo>>,
    /// MCP servers tab state.
    pub mcps_data: TabDataState<Vec<crate::views::mcps_modal::McpServerInfo>>,
    /// Last selection that triggered auto-scroll.
    /// Prevents mouse scroll from being overridden by auto-scroll on every render.
    pub mcps_scroll_pinned_selection: Option<usize>,
    pub mcps_scroll: usize,
    /// Expanded MCP server tool lists (by raw catalog `si`, not picker row index).
    pub mcps_tools_expanded: std::collections::HashSet<usize>,
    /// Collapsed MCP section headers (`mcp-section:*` keys). A key in the set means collapsed.
    pub mcps_collapsed_sections: std::collections::HashSet<String>,
    /// Whether plugin section collapse defaults have been applied after first load.
    pub mcps_section_collapse_initialized: bool,
    /// Maps visible row offset to skill index (for mouse click).
    pub skills_visible_map: Vec<Option<usize>>,
    pub hooks_collapsed_groups: std::collections::HashSet<String>,
    /// See [`Self::seed_hook_groups_once`].
    pub hooks_groups_seeded: bool,
    /// Collapsed plugin source groups (by [`PluginGroup`] key).
    pub plugins_collapsed_groups: std::collections::HashSet<String>,
    /// See [`Self::seed_plugin_groups_once`].
    pub plugins_groups_seeded: bool,
    /// Collapsed marketplace sources (by source index). Default collapsed.
    pub marketplace_collapsed_sources: std::collections::HashSet<usize>,
    /// Collapsed skill source groups (by [`SkillGroup::label`]).
    pub skills_collapsed_groups: std::collections::HashSet<String>,
    /// See [`Self::seed_skills_groups_once`].
    pub skills_groups_seeded: bool,
    /// Expanded skill entries (by skill index). Skills start collapsed.
    pub skills_expanded: std::collections::HashSet<usize>,
    /// Status filter for the plugins tab.
    pub plugins_filter: StatusFilter,
    /// Status filter for the MCP servers tab.
    pub mcps_filter: StatusFilter,
    /// Status filter for the hooks tab.
    pub hooks_filter: StatusFilter,
    /// Status filter for the skills tab.
    pub skills_filter: StatusFilter,
    /// Unified picker state for tabs managed by `render_picker_content`.
    /// Search query and search_active live here.
    pub picker_state: picker::PickerState,
    /// Maps picker entry index to original data index (for action dispatch).
    /// Rebuilt every render. `None` for headers or error entries.
    pub entry_data_indices: Vec<Option<usize>>,
    /// Cached entry labels from last render (for group header identification in input handler).
    pub entry_labels_cache: Vec<String>,
    /// Maps picker entry index to group key for collapse/expand.
    /// For hooks: the source_dir string. For plugins: the [`PluginGroup`] key. For marketplace: source index as string.
    /// `None` for non-group entries.
    pub entry_group_keys: Vec<Option<String>>,
    /// Per-entry keyboard/mouse selectability (rebuilt each render).
    pub entry_non_selectable: Vec<bool>,
    /// MCP section labels: not selectable, but clickable to fold/unfold.
    pub entry_non_selectable_clickable: Vec<bool>,
}

impl Default for ExtensionsModalState {
    fn default() -> Self {
        Self::new(ExtensionsTab::Hooks)
    }
}

impl ExtensionsModalState {
    pub fn new(tab: ExtensionsTab) -> Self {
        Self {
            window: ModalWindowState::with_tabs(ExtensionsTab::ALL.len()),
            active_tab: tab,
            session_team_id: None,
            managed_connectors_wait: None,
            hooks_data: TabDataState::Loading,
            plugins_data: TabDataState::Loading,
            button_areas: Vec::new(),
            input: None,
            mcp_setup: None,
            modal_message: None,
            pending_action: None,
            pending_entry_index: None,
            result_notice: None,
            last_plugins_action: None,
            hooks_visible_map: Vec::new(),
            hooks_selected: 0,
            plugins_selected: 0,
            hooks_scroll: 0,
            plugins_scroll: 0,
            marketplace_data: TabDataState::Loading,
            marketplace_fetch_inflight: false,
            marketplace_refetch_queued: false,
            marketplace_selected: 0,
            marketplace_scroll: 0,
            skills_data: TabDataState::Loading,
            skills_fetch: 0,
            skills_selected: 0,
            skills_scroll: 0,
            workflows_data: TabDataState::Loading,
            mcps_data: TabDataState::Loading,
            mcps_scroll_pinned_selection: None,
            mcps_scroll: 0,
            mcps_tools_expanded: std::collections::HashSet::new(),
            // Plugin sections are seeded collapsed on first MCP load (Local stays expanded by default for a less noisy initial view)
            // Section headers are keyboard-selectable so j/k lands on them and Enter / l / Right re-expands a collapsed section
            mcps_collapsed_sections: std::collections::HashSet::new(),
            mcps_section_collapse_initialized: false,
            skills_visible_map: Vec::new(),
            skills_expanded: std::collections::HashSet::new(),
            skills_collapsed_groups: std::collections::HashSet::new(),
            skills_groups_seeded: false,
            hooks_collapsed_groups: std::collections::HashSet::new(),
            hooks_groups_seeded: false,
            plugins_collapsed_groups: std::collections::HashSet::new(),
            plugins_groups_seeded: false,
            marketplace_collapsed_sources: std::collections::HashSet::new(),
            plugins_filter: StatusFilter::default(),
            mcps_filter: StatusFilter::default(),
            hooks_filter: StatusFilter::default(),
            skills_filter: StatusFilter::default(),
            // PickerState mode is vestigial; ModalWindow handles framing
            picker_state: picker::PickerState::default(),
            entry_data_indices: Vec::new(),
            entry_labels_cache: Vec::new(),
            entry_group_keys: Vec::new(),
            entry_non_selectable: Vec::new(),
            entry_non_selectable_clickable: Vec::new(),
        }
    }

    /// Advance the result-notice countdown by one animation tick.
    /// Returns `true` if it just expired (a redraw is needed to erase it).
    pub fn tick_result_notice(&mut self) -> bool {
        if let Some(ref mut n) = self.result_notice {
            if n.ticks_remaining == 0 {
                self.result_notice = None;
                return true;
            }
            n.ticks_remaining = n.ticks_remaining.saturating_sub(1);
        }
        false
    }

    /// True when the managed-connectors wait overlay should own input and paint.
    pub fn is_managed_connectors_wait(&self) -> bool {
        self.active_managed_connectors_wait().is_some()
    }

    /// The wait state, only while the overlay owns input and paint. A wait that is set but
    /// covered by a message, a pending action, or another tab is not active.
    pub fn active_managed_connectors_wait(
        &self,
    ) -> Option<&crate::views::managed_connectors_wait::ManagedConnectorsWaitState> {
        if self.is_wait_uncovered() {
            self.managed_connectors_wait.as_ref()
        } else {
            None
        }
    }

    pub fn active_managed_connectors_wait_mut(
        &mut self,
    ) -> Option<&mut crate::views::managed_connectors_wait::ManagedConnectorsWaitState> {
        if self.is_wait_uncovered() {
            self.managed_connectors_wait.as_mut()
        } else {
            None
        }
    }

    fn is_wait_uncovered(&self) -> bool {
        self.active_tab == ExtensionsTab::McpServers
            && self.modal_message.is_none()
            && self.pending_action.is_none()
    }

    /// Reopening the URL while the overlay is already up keeps its state (the copied badge stays).
    pub fn begin_managed_connectors_wait(&mut self) {
        let team_id = self.session_team_id.as_deref();
        self.managed_connectors_wait.get_or_insert_with(|| {
            crate::views::managed_connectors_wait::ManagedConnectorsWaitState::new(team_id)
        });
    }

    pub fn clear_managed_connectors_wait(&mut self) {
        self.managed_connectors_wait = None;
    }

    pub fn active_tab_is_loading(&self) -> bool {
        match self.active_tab {
            ExtensionsTab::Hooks => matches!(self.hooks_data, TabDataState::Loading),
            ExtensionsTab::Plugins => matches!(self.plugins_data, TabDataState::Loading),
            ExtensionsTab::Marketplace => matches!(self.marketplace_data, TabDataState::Loading),
            ExtensionsTab::Skills => matches!(self.skills_data, TabDataState::Loading),
            ExtensionsTab::Workflows => matches!(self.workflows_data, TabDataState::Loading),
            ExtensionsTab::McpServers => matches!(self.mcps_data, TabDataState::Loading),
        }
    }

    pub fn has_tab_wide_pending_overlay(&self) -> bool {
        self.pending_action.is_some() && self.pending_entry_index.is_none()
    }

    /// A spinner that renders without demanding ticks parks on its first frame.
    pub fn needs_spinner_tick(&self) -> bool {
        self.active_tab_is_loading() || self.has_tab_wide_pending_overlay()
    }

    /// Switch to a different tab and reset the per-tab transient UI state. The user's search query
    /// (`picker_state.query()`) is intentionally preserved across tabs, matching the rest of the modal.
    pub fn switch_tab(&mut self, tab: ExtensionsTab) {
        self.active_tab = tab;
        // Clear modal flow state from the previous tab.
        self.input = None;
        self.mcp_setup = None;
        self.modal_message = None;
        self.pending_action = None;
        self.pending_entry_index = None;
        self.result_notice = None;
        self.clear_managed_connectors_wait();
        // Reset picker selection/scroll/expansion for the new tab.
        // tabs_focused is *not* cleared here: it is orthogonal focus state for the tab bar itself
        // L/R-driven tab switches want to keep the bar focused so the user can continue cycling with arrows
        self.picker_state.selected = 0;
        self.picker_state.scroll_offset = None;
        self.picker_state.expanded.clear();
        self.mcps_tools_expanded.clear();
        self.picker_state.hovered = None;
        // The window paints the tab-bar highlight from its own copy of the flag
        self.window.tabs_focused = self.picker_state.tabs_focused;
    }

    /// [`switch_tab`](Self::switch_tab) for a mouse-driven switch: the click lands in the new tab's list
    /// (row 0 selected), so the tab bar drops focus rather than adding a second focus indicator.
    pub fn switch_tab_focus_list(&mut self, tab: ExtensionsTab) {
        self.picker_state.tabs_focused = false;
        self.switch_tab(tab);
    }

    /// Seed the all-collapsed default for hook source groups once, on the first non-empty delivery.
    /// Called from both hook-data delivery channels (list fetch and the `HooksChanged` push).
    pub fn seed_hook_groups_once(&mut self, hooks: &[xai_hooks_plugins_types::HookInfo]) {
        seed_groups_once(
            &mut self.hooks_groups_seeded,
            &mut self.hooks_collapsed_groups,
            hooks,
            |h| h.source_dir.clone(),
        );
    }

    /// Seed the all-collapsed default for plugin source groups once, on the first non-empty delivery.
    /// Called from both plugin-data delivery channels (list fetch and the `PluginsChanged` push).
    pub fn seed_plugin_groups_once(&mut self, plugins: &[xai_hooks_plugins_types::PluginInfo]) {
        seed_groups_once(
            &mut self.plugins_groups_seeded,
            &mut self.plugins_collapsed_groups,
            plugins,
            |p| plugin_group(p).key,
        );
    }

    /// Seed default-collapsed skill source groups once, on the first non-empty
    /// delivery, keyed by [`SkillGroup::label`].
    pub fn seed_skills_groups_once(&mut self, skills: &[SkillInfo]) {
        seed_groups_once(
            &mut self.skills_groups_seeded,
            &mut self.skills_collapsed_groups,
            skills,
            |s| skill_group(s).label,
        );
    }

    /// Whether a group header at picker index `sel` with the given `group_key` is currently expanded (children visible).
    pub fn is_group_expanded(&self, sel: usize, group_key: &str) -> bool {
        let searching = !self.picker_state.query().is_empty();

        match self.active_tab {
            // During active search we force all hook groups open so matches inside previously-collapsed groups are visible
            ExtensionsTab::Hooks => searching || !self.hooks_collapsed_groups.contains(group_key),
            ExtensionsTab::Plugins => {
                searching || !self.plugins_collapsed_groups.contains(group_key)
            }
            ExtensionsTab::Skills => searching || !self.skills_collapsed_groups.contains(group_key),
            // Workflows tab is a flat list without collapsible groups.
            ExtensionsTab::Workflows => false,
            ExtensionsTab::Marketplace => {
                let source_has_error = group_key
                    .parse::<usize>()
                    .ok()
                    .and_then(|si| {
                        if let TabDataState::Loaded(ref data) = self.marketplace_data {
                            data.sources.get(si).and_then(|s| s.error.as_ref())
                        } else {
                            None
                        }
                    })
                    .is_some();
                if source_has_error {
                    // Error sources use the shared picker_state.expanded (already handled by the general search-expand logic)
                    self.picker_state.expanded.contains(&sel)
                } else {
                    // Normal marketplace sources: force open while searching.
                    searching
                        || group_key
                            .parse::<usize>()
                            .ok()
                            .is_none_or(|si| !self.marketplace_collapsed_sources.contains(&si))
                }
            }
            ExtensionsTab::McpServers => {
                if group_key.starts_with("mcp-section:") {
                    searching || !self.mcps_collapsed_sections.contains(group_key)
                } else if let Some(si) = parse_mcp_tools_server_index(group_key) {
                    self.mcps_tools_expanded.contains(&si)
                } else {
                    false
                }
            }
        }
    }

    /// Apply pasted text to the focused input field or the search query.
    ///
    /// Strips `\n` and `\r`. Returns `true` if any state was modified.
    pub fn apply_paste(&mut self, text: &str) -> bool {
        if let Some(ref mut input) = self.input {
            input.insert_paste(text)
        } else if self.picker_state.search_active {
            matches!(
                self.picker_state.paste_query(text),
                crate::input::line_editor::LineEditOutcome::TextChanged
            )
        } else {
            false
        }
    }

    /// Resolve the current picker selection to the original data index.
    /// Returns `None` if the selection is on a header or out of range.
    pub fn selected_data_index(&self) -> Option<usize> {
        data_index_at(&self.entry_data_indices, self.picker_state.selected)
    }

    /// Guidance for a row-scoped key pressed where the selection has no target: a group/source header,
    /// or a plugin row for a source verb. The key stays bound even when the footer hides it. Callers
    /// return before this on non-Loaded tab states, so the error placeholder never reaches it.
    pub fn post_select_row_hint(&mut self, noun: &str, verb: ActionVerb) {
        if self.entry_data_indices.is_empty() {
            return;
        }
        let sel = self.picker_state.selected;
        let collapsed_header = self
            .entry_group_keys
            .get(sel)
            .and_then(|key| key.as_deref())
            .is_some_and(|key| !self.is_group_expanded(sel, key));
        let verb = verb.label();
        self.modal_message = Some(ModalMessage::Info(if collapsed_header {
            format!("Expand this row (Enter), then select a {noun} row to {verb}.")
        } else {
            format!("Select a {noun} row to {verb}.")
        }));
    }

    pub fn selected_item_enabled(&self) -> Option<bool> {
        selected_item_enabled_at(
            self,
            &self.entry_data_indices,
            &self.entry_group_keys,
            self.picker_state.selected,
        )
    }

    /// Resolve the picker selection to `(server_index, tool_index)` when the cursor is on an MCP tool row.
    /// Returns `None` on server rows, error/loading entries, or out-of-range.
    /// Caller must be on the McpServers tab; the helper relies on no other tab using `"mcp-tools:"` as a group-key prefix.
    pub fn selected_mcp_tool(&self) -> Option<(usize, usize)> {
        selected_mcp_tool_at(
            &self.entry_data_indices,
            &self.entry_group_keys,
            self.picker_state.selected,
        )
    }

    /// For the Marketplace tab, resolve the currently selected picker entry to the source and (optionally) the plugin within that source.
    /// Returns `(source_index, Option<plugin_index_within_source>)`. Uses the published entry maps (input handling, unit tests).
    pub fn resolve_marketplace_selection(
        &self,
        sources: &[xai_hooks_plugins_types::MarketplaceScanResult],
    ) -> Option<(usize, Option<usize>)> {
        resolve_marketplace_selection_at(
            sources,
            &self.entry_labels_cache,
            &self.entry_data_indices,
            &self.entry_group_keys,
            self.picker_state.selected,
        )
    }

    /// True when the user is expanding an auth-required server's tool list (OAuth should run instead of fold).
    /// False when collapsing or when tools are already expanded.
    pub fn mcp_auth_intercept_on_expand(&self) -> bool {
        if self.active_tab != ExtensionsTab::McpServers {
            return false;
        }
        let Some(group_key) = self
            .entry_group_keys
            .get(self.picker_state.selected)
            .and_then(|k| k.as_ref())
        else {
            return false;
        };
        let Some(si) = parse_mcp_tools_server_index(group_key) else {
            return false;
        };
        if self.mcps_tools_expanded.contains(&si) {
            return false;
        }
        matches!(
            &self.mcps_data,
            TabDataState::Loaded(servers) if {
                servers.get(si).is_some_and(|srv| srv.auth_required)
            }
        )
    }
}

/// Parse raw server index from an `mcp-tools:{si}` group key.
pub(crate) fn parse_mcp_tools_server_index(group_key: &str) -> Option<usize> {
    group_key.strip_prefix("mcp-tools:")?.parse().ok()
}

/// Build the picker non-selectable mask (static headers). MCP section labels (`mcp-section:*`) are
/// keyboard-selectable so j/k can land on them and Enter / l / Right toggles their collapsed state.
/// That toggle is the only way to expand a section once it has been collapsed.
pub fn build_entry_non_selectable(
    entry_is_header: &[bool],
    _entry_group_keys: &[Option<String>],
) -> Vec<bool> {
    entry_is_header.to_vec()
}

/// MCP section labels are now keyboard-selectable, so no rows need the "non-selectable but clickable" treatment.
/// Kept as a function so callers can continue to pass a slice to the picker without per-call allocation changes; the returned mask is all `false`.
pub fn build_entry_non_selectable_clickable(entry_group_keys: &[Option<String>]) -> Vec<bool> {
    vec![false; entry_group_keys.len()]
}

/// Picker rows built for the MCP servers tab (labels and mapping only).
#[derive(Debug, Default)]
pub(crate) struct McpServersPickerRows {
    pub(crate) labels: Vec<String>,
    pub(crate) group_keys: Vec<Option<String>>,
    pub(crate) data_indices: Vec<Option<usize>>,
}

/// Build MCP picker rows (section headers, servers, optional tool children).
pub(crate) fn build_mcp_servers_picker_rows(
    servers: &[crate::views::mcps_modal::McpServerInfo],
    query: &str,
    filter: StatusFilter,
    collapsed_sections: &std::collections::HashSet<String>,
    tools_expanded: &std::collections::HashSet<usize>,
) -> McpServersPickerRows {
    use crate::views::mcps_modal::{McpSectionId, section_for, section_key, section_label};

    let searching = !query.is_empty();
    let mut sections: std::collections::BTreeMap<
        McpSectionId,
        Vec<(usize, &crate::views::mcps_modal::McpServerInfo)>,
    > = std::collections::BTreeMap::new();
    for (si, server) in servers.iter().enumerate() {
        let display_name = server.display_name.as_deref().unwrap_or(&server.name);
        if !fuzzy_matches(display_name, query) {
            continue;
        }
        if !filter.matches(server.enabled) {
            continue;
        }
        sections
            .entry(section_for(server))
            .or_default()
            .push((si, server));
    }

    let mut out = McpServersPickerRows::default();
    for (section_id, section_servers) in &sections {
        let sec_key = section_key(section_id);
        let section_collapsed =
            mcp_section_children_hidden(collapsed_sections, &sec_key, searching);
        out.labels
            .push(section_label(section_id, section_servers.len()));
        out.data_indices.push(None);
        out.group_keys.push(Some(sec_key));
        if section_collapsed {
            continue;
        }
        for &(si, server) in section_servers {
            out.labels.push(
                server
                    .display_name
                    .as_deref()
                    .unwrap_or(&server.name)
                    .to_string(),
            );
            out.data_indices.push(Some(si));
            out.group_keys.push(Some(format!("mcp-tools:{si}")));
            if tools_expanded.contains(&si) {
                for t in &server.tools {
                    out.labels
                        .push(t.display_name.clone().unwrap_or_else(|| t.name.clone()));
                    out.data_indices.push(Some(si));
                    out.group_keys.push(None);
                }
            }
        }
    }
    out
}

/// Shared rule for the hook/plugin/skill group-collapse seeds: collapse every group once, on the
/// first non-empty delivery. An empty list must not finish seeding (groups arriving later would.
fn seed_groups_once<T>(
    seeded: &mut bool,
    collapsed_groups: &mut std::collections::HashSet<String>,
    items: &[T],
    group_key: impl Fn(&T) -> String,
) {
    if *seeded || items.is_empty() {
        return;
    }
    collapsed_groups.extend(items.iter().map(group_key));
    *seeded = true;
}

/// On first MCP list load, collapse each distinct plugin section by default.
pub(crate) fn init_mcps_section_collapse_on_first_load(
    collapsed_sections: &mut std::collections::HashSet<String>,
    initialized: &mut bool,
    servers: &[crate::views::mcps_modal::McpServerInfo],
) {
    if *initialized {
        return;
    }
    use crate::views::mcps_modal::{McpSectionId, section_for, section_key};
    for server in servers {
        if let McpSectionId::Plugin(ref name) = section_for(server) {
            collapsed_sections.insert(section_key(&McpSectionId::Plugin(name.clone())));
        }
    }
    *initialized = true;
}

/// Seed the MCP section collapse map after a CTA install: collapse Managed, Local, and every plugin section EXCEPT `target_plugin`.
/// Marks the map initialized so the default first-load seeder no-ops.
/// Only the just-installed plugin's section stays expanded, ready for the auth step.
pub(crate) fn seed_mcps_section_collapse_for_cta(
    collapsed_sections: &mut std::collections::HashSet<String>,
    initialized: &mut bool,
    servers: &[crate::views::mcps_modal::McpServerInfo],
    target_plugin: &str,
) {
    use crate::views::mcps_modal::{McpSectionId, section_for, section_key};
    let target = section_key(&McpSectionId::Plugin(target_plugin.to_string()));
    collapsed_sections.insert(section_key(&McpSectionId::Managed));
    collapsed_sections.insert(section_key(&McpSectionId::Local));
    for server in servers {
        let key = section_key(&section_for(server));
        if key != target {
            collapsed_sections.insert(key);
        }
    }
    collapsed_sections.remove(&target);
    *initialized = true;
}

/// Whether an MCP section's child servers are hidden (mirrors render logic).
pub(crate) fn mcp_section_children_hidden(
    collapsed_sections: &std::collections::HashSet<String>,
    section_key: &str,
    searching: bool,
) -> bool {
    !searching && collapsed_sections.contains(section_key)
}

/// Derive a display label and whether the source is a custom (removable) path.
///
/// Returns `(label, is_custom)` where `is_custom` means the source was added via hooks-paths and can be removed.
pub fn derive_source_label(source_dir: &str) -> (String, bool) {
    let meta = classify_hook_source(source_dir);
    let is_custom = meta.is_custom();
    (meta.label, is_custom)
}

/// Classify a hooks `source_dir` into a display label and stable kind rank.
fn classify_hook_source(source_dir: &str) -> HookSourceMeta {
    let grok = xai_grok_config::grok_home();
    let source_path = std::path::Path::new(source_dir);
    // Plugin / installed-plugin dirs, under the user grok home (GROK_HOME-aware) or a project-scoped `{cwd}/.grok/<subdir>/`
    // Returns the first path component after the subdir (the plugin's install directory name)
    let plugin_name = |subdir: &str| -> Option<String> {
        let first_comp = |p: &std::path::Path| {
            p.components()
                .next()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
        };
        // User grok home (GROK_HOME-aware).
        if let Ok(rest) = source_path.strip_prefix(grok.join(subdir))
            && let Some(name) = first_comp(rest)
        {
            return Some(name);
        }
        // Project-scoped `.grok/<subdir>/<name>` anywhere in the path.
        // Component-based so it works regardless of path separator.
        let comps: Vec<_> = source_path
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        comps.windows(3).find_map(|w| {
            let [a, b, c] = w else {
                return None;
            };
            (a == ".grok" && b == subdir && !c.is_empty()).then(|| c.clone())
        })
    };
    if let Some(name) = plugin_name("plugins").or_else(|| plugin_name("installed-plugins")) {
        return HookSourceMeta {
            label: format!("Plugin: {name}"),
            kind: HookSourceKind::Plugin,
        };
    }
    // Global hooks under $GROK_HOME/hooks
    let global_hooks = grok.join("hooks");
    let global_str = global_hooks.display().to_string();
    if source_dir == global_str || source_dir.starts_with(&format!("{global_str}/")) {
        return HookSourceMeta {
            label: "Global hooks".into(),
            kind: HookSourceKind::Global,
        };
    }
    // Settings under .claude/
    if source_dir.contains("/.claude/") {
        return HookSourceMeta {
            label: "Claude settings".into(),
            kind: HookSourceKind::Claude,
        };
    }
    // Project hooks
    if source_dir.ends_with("/.grok/hooks") || source_dir.contains("/.grok/hooks/") {
        return HookSourceMeta {
            label: "Project hooks".into(),
            kind: HookSourceKind::Project,
        };
    }
    // Custom directory (removable)
    let display = {
        if let Ok(rest) = source_path.strip_prefix(&grok) {
            let prefix = crate::util::display_grok_home_prefix();
            let rest_str = rest.to_string_lossy();
            let rest_trimmed = rest_str.strip_prefix('/').unwrap_or(&rest_str);
            format!("Custom: {prefix}/{rest_trimmed}")
        } else if let Some(home) = xai_dirs::home_dir() {
            // Path::strip_prefix, not a string prefix: USERPROFILE `C:\Users\foo` must not collapse `C:\Users\foobar`
            if !home.as_os_str().is_empty()
                && let Ok(rest) = source_path.strip_prefix(&home)
            {
                if rest.as_os_str().is_empty() {
                    "Custom: ~".into()
                } else {
                    format!("Custom: ~/{}", rest.display())
                }
            } else {
                format!("Custom: {source_dir}")
            }
        } else {
            format!("Custom: {source_dir}")
        }
    };
    HookSourceMeta {
        label: display,
        kind: HookSourceKind::Custom,
    }
}

/// One skill row after the filter and the group-then-A–Z sort.
#[derive(Debug, Clone)]
struct SkillMatch {
    skill_index: usize,
    /// True when the query hit name/label/author (not description-only).
    name_hit: bool,
    group_rank: u8,
    group_label: String,
}

/// Ordered skill matches for the Skills tab (group labels included).
struct SkillsEntryData {
    matches: Vec<SkillMatch>,
}

fn filter_and_sort_skills(
    skills: &[SkillInfo],
    query: &str,
    filter: StatusFilter,
) -> SkillsEntryData {
    let mut matches: Vec<SkillMatch> = Vec::new();
    let query_lower = query.to_lowercase();
    for (si, skill) in skills.iter().enumerate() {
        if !filter.matches(skill.enabled) {
            continue;
        }
        let group = skill_group(skill);
        if query.is_empty() {
            matches.push(SkillMatch {
                skill_index: si,
                name_hit: true,
                group_rank: group.rank,
                group_label: group.label,
            });
            continue;
        }
        let desc_text = skill
            .short_description
            .as_deref()
            .unwrap_or(&skill.description);
        let desc_lower = desc_text.to_lowercase();
        let author_lower = skill.author.as_deref().unwrap_or("").to_lowercase();
        // Plugin skills differ in label (shown) vs name (slash id); match either.
        let name_hit = skill.label().to_lowercase().contains(&query_lower)
            || skill.name.to_lowercase().contains(&query_lower);
        let desc_hit = desc_lower.contains(&query_lower);
        let author_hit = !author_lower.is_empty() && author_lower.contains(&query_lower);
        if name_hit || author_hit {
            matches.push(SkillMatch {
                skill_index: si,
                name_hit: true,
                group_rank: group.rank,
                group_label: group.label,
            });
        } else if desc_hit {
            matches.push(SkillMatch {
                skill_index: si,
                name_hit: false,
                group_rank: group.rank,
                group_label: group.label,
            });
        }
    }
    // Sort key: rank, then case-insensitive group, then exact label (stable when case differs), then name hits before desc-only, then A–Z label
    // Renderer keys headers on exact `group_label`, so case-differing names stay separate groups
    matches.sort_by_cached_key(|m| {
        (
            m.group_rank,
            m.group_label.to_lowercase(),
            m.group_label.clone(),
            !m.name_hit,
            skills
                .get(m.skill_index)
                .map(|s| s.label().to_lowercase())
                .unwrap_or_default(),
            m.skill_index,
        )
    });
    SkillsEntryData { matches }
}

fn skill_source_str(skill: &SkillInfo) -> String {
    if let Some(ref cs) = skill.config_source {
        match cs {
            xai_grok_tools::types::config_source::ConfigSource::User { path } => {
                if crate::util::is_under_user_grok_home(path) {
                    crate::util::display_user_grok_path("skills")
                } else if path.display().to_string().contains("/.claude/") {
                    "~/.claude/skills".into()
                } else {
                    "user".into()
                }
            }
            xai_grok_tools::types::config_source::ConfigSource::Project { path } => {
                let s = path.display().to_string();
                if s.contains("/.grok/") {
                    ".grok/skills".into()
                } else if s.contains("/.claude/") {
                    ".claude/skills".into()
                } else {
                    "project".into()
                }
            }
            xai_grok_tools::types::config_source::ConfigSource::Plugin { plugin_name, .. } => {
                format!("plugin: {}", plugin_name)
            }
            _ => format!("{:?}", skill.scope).to_lowercase(),
        }
    } else {
        format!("{:?}", skill.scope).to_lowercase()
    }
}

/// Build picker fields for an expanded plugin.
fn build_plugin_fields(plugin: &xai_hooks_plugins_types::PluginInfo) -> Vec<String> {
    use xai_hooks_plugins_types::McpStatus;
    let mut components = Vec::new();
    if !plugin.skill_names.is_empty() {
        components.push(format!("skills: {}", plugin.skill_names.join(", ")));
    } else if plugin.skill_count > 0 {
        components.push(format!("{} skills", plugin.skill_count));
    }
    if !plugin.agent_names.is_empty() {
        components.push(format!("agents: {}", plugin.agent_names.join(", ")));
    } else if plugin.agent_count > 0 {
        components.push(format!("{} agents", plugin.agent_count));
    }
    if plugin.hook_count > 0 {
        components.push(format!("{} hooks", plugin.hook_count));
    }
    match plugin.mcp_status {
        McpStatus::Active | McpStatus::ActiveInline => {
            components.push(format!("{} MCP servers", plugin.mcp_server_count));
        }
        McpStatus::Blocked => {
            components.push(format!("{} MCP: blocked", plugin.mcp_server_count));
        }
        McpStatus::None => {}
    }
    components
}

/// Names shown per component category before "+N more".
const COMPONENT_ITEMS_CAP: usize = 8;

/// Copy for a catalog entry verified to provide nothing detectable.
const NO_DETECTABLE_COMPONENTS: &str = "no detectable components";

fn component_categories(
    components: &xai_hooks_plugins_types::PluginComponents,
) -> [(&'static str, &[xai_hooks_plugins_types::ComponentItem]); 6] {
    use xai_hooks_plugins_types::ComponentCategory;
    components.categories().map(|(category, items)| {
        let label = match category {
            ComponentCategory::Skills => "skills",
            ComponentCategory::Commands => "commands",
            ComponentCategory::Agents => "agents",
            ComponentCategory::McpServers => "mcp servers",
            ComponentCategory::Hooks => "hooks",
            ComponentCategory::LspServers => "lsp servers",
        };
        (label, items)
    })
}

/// Per-category names-only fields for an expanded marketplace entry: comma-joined component names, capped per category with "+N more".
pub(crate) fn render_components_fields(
    components: &xai_hooks_plugins_types::PluginComponents,
) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    for (label, items) in component_categories(components) {
        if items.is_empty() {
            continue;
        }
        let names: Vec<&str> = items
            .iter()
            .take(COMPONENT_ITEMS_CAP)
            .map(|item| item.name.as_str())
            .collect();
        let mut value = names.join(", ");
        if items.len() > COMPONENT_ITEMS_CAP {
            value.push_str(&format!(" +{} more", items.len() - COMPONENT_ITEMS_CAP));
        }
        fields.push((label.to_string(), value));
    }
    fields
}

/// Collapsed-row summary from catalog components; `None` without catalog data.
pub(crate) fn marketplace_components_summary(
    plugin: &xai_hooks_plugins_types::MarketplacePluginEntry,
) -> Option<String> {
    plugin
        .components
        .as_ref()
        .and_then(|components| components.summary_line())
}

/// Render the hooks/plugins modal popup as a centered overlay.
const SPINNER_DIVISOR: u64 = 4;

pub fn render_extensions_modal(
    buf: &mut Buffer,
    full_area: Rect,
    state: &mut ExtensionsModalState,
    _shortcuts_area: Option<Rect>,
    compact: bool,
    tick: u64,
) {
    let theme = Theme::current();

    // Drop the wait overlay's hit rects before any early return below. A frame that cannot paint
    // must not leave last-frame coordinates live for mouse input or OSC8 links.
    if let Some(ref mut wait) = state.managed_connectors_wait {
        wait.clear_hit_rects();
    }

    // Guard: if terminal is too small, bail.
    if full_area.width < 40 || full_area.height < 12 {
        state.button_areas.clear();
        return;
    }

    // When switching into (or rendering) a tab while a search query is active, force-expand all items of that tab
    // Search then shows every match, even inside groups that were collapsed before the user switched tabs
    if !state.picker_state.query().is_empty() {
        state.picker_state.expand_all_for_search(8192);
    }

    // Tab labels and active index.
    let labels: Vec<&str> = ExtensionsTab::ALL.iter().map(|t| t.label()).collect();
    let active_idx = ExtensionsTab::ALL
        .iter()
        .position(|t| *t == state.active_tab)
        .unwrap_or(0);
    state.window.active_tab = active_idx;
    state.window.tabs_focused = state.picker_state.tabs_focused;

    // Determine filter for current tab.
    let has_filter = matches!(
        state.active_tab,
        ExtensionsTab::Hooks
            | ExtensionsTab::Plugins
            | ExtensionsTab::McpServers
            | ExtensionsTab::Skills
    );
    let filter = match state.active_tab {
        ExtensionsTab::Hooks => state.hooks_filter,
        ExtensionsTab::Plugins => state.plugins_filter,
        ExtensionsTab::McpServers => state.mcps_filter,
        ExtensionsTab::Skills => state.skills_filter,
        _ => StatusFilter::All,
    };

    let loading = state.active_tab_is_loading();

    // Input mode hides the entry list (form overlay owns the content area).
    let in_input_mode = state.input.is_some() || state.mcp_setup.is_some();

    // Rebuild the entry list before footer action labels so Space enable/disable can use this frame's
    // mapping, not last frame's filter/tab/query.
    let mut entry_labels: Vec<String> = Vec::new();
    let mut entry_right_labels: Vec<String> = Vec::new();
    let mut entry_desc_lines: Vec<Vec<String>> = Vec::new();
    let mut entry_summary_lines: Vec<Vec<String>> = Vec::new();
    let mut entry_fields: Vec<Vec<(String, String)>> = Vec::new();
    let mut entry_is_header: Vec<bool> = Vec::new();
    let mut entry_dimmed: Vec<bool> = Vec::new();
    let mut entry_indent: Vec<u8> = Vec::new();
    let mut entry_group_keys: Vec<Option<String>> = Vec::new();
    let mut entry_badge_text: Vec<String> = Vec::new();
    let mut entry_badge_color: Vec<Option<ratatui::style::Color>> = Vec::new();
    // Maps picker entry index to original data index (for action dispatch)
    let mut entry_data_indices: Vec<Option<usize>> = Vec::new();

    // Skip building entries when in input mode (render_input_form handles that).
    if !in_input_mode && !loading {
        match state.active_tab {
            ExtensionsTab::Skills => {
                if let TabDataState::Loaded(SkillsListResponse {
                    ref skills,
                    ref scan_errors,
                }) = state.skills_data
                {
                    let filtered =
                        filter_and_sort_skills(skills, state.picker_state.query(), filter);
                    let searching = !state.picker_state.query().is_empty();
                    // Bucket matches by group while preserving filter order.
                    let mut group_order: Vec<String> = Vec::new();
                    let mut by_group: std::collections::HashMap<String, Vec<&SkillMatch>> =
                        std::collections::HashMap::new();
                    for m in &filtered.matches {
                        if !by_group.contains_key(&m.group_label) {
                            group_order.push(m.group_label.clone());
                        }
                        by_group.entry(m.group_label.clone()).or_default().push(m);
                    }
                    for group_label in &group_order {
                        let members = by_group
                            .get(group_label)
                            .map(|v| v.as_slice())
                            .unwrap_or(&[]);
                        let collapsed =
                            !searching && state.skills_collapsed_groups.contains(group_label);
                        let count = members.len();
                        entry_labels.push(if count == 1 {
                            format!("{group_label} (1 skill)")
                        } else {
                            format!("{group_label} ({count} skills)")
                        });
                        entry_right_labels.push(String::new());
                        entry_desc_lines.push(vec![]);
                        entry_summary_lines.push(vec![]);
                        entry_fields.push(vec![]);
                        // Selectable collapsible header (same as MCP / plugins).
                        entry_is_header.push(false);
                        entry_dimmed.push(false);
                        entry_indent.push(0);
                        entry_data_indices.push(None);
                        entry_group_keys.push(Some(group_label.clone()));
                        entry_badge_text.push(String::new());
                        entry_badge_color.push(None);
                        if collapsed {
                            continue;
                        }
                        for m in members {
                            let si = m.skill_index;
                            let Some(skill) = skills.get(si) else {
                                continue;
                            };
                            let source = skill_source_str(skill);
                            entry_labels.push(skill.label().to_string());
                            let right = match &skill.author {
                                Some(a) if !a.is_empty() => format!("({} · {})", source, a),
                                _ => format!("({})", source),
                            };
                            entry_right_labels.push(right);
                            let desc = skill
                                .short_description
                                .as_deref()
                                .unwrap_or(&skill.description);
                            if desc.is_empty() {
                                entry_desc_lines.push(vec![]);
                            } else {
                                entry_desc_lines.push(vec![desc.to_string()]);
                            }
                            entry_summary_lines.push(vec![]);
                            let mut fields = vec![("path".to_string(), skill.path.clone())];
                            if let Some(ref a) = skill.author
                                && !a.is_empty()
                            {
                                fields.push(("author".to_string(), a.clone()));
                            }
                            if let Some(ref tools) = skill.allowed_tools
                                && !tools.is_empty()
                            {
                                fields.push(("tools".to_string(), tools.join(", ")));
                            }
                            entry_fields.push(fields);
                            entry_is_header.push(false);
                            entry_dimmed.push(!skill.enabled);
                            entry_indent.push(1);
                            entry_data_indices.push(Some(si));
                            entry_group_keys.push(None);
                            if !skill.enabled {
                                entry_badge_text.push("[disabled]".into());
                                entry_badge_color.push(Some(theme.accent_error));
                            } else {
                                entry_badge_text.push(String::new());
                                entry_badge_color.push(None);
                            }
                        }
                    }
                    for label in
                        skills_tab::scan_error_rows(scan_errors, state.picker_state.query())
                    {
                        entry_labels.push(label);
                        entry_right_labels.push(String::new());
                        entry_desc_lines.push(vec![]);
                        entry_summary_lines.push(vec![]);
                        entry_fields.push(vec![]);
                        entry_is_header.push(true);
                        entry_dimmed.push(false);
                        entry_indent.push(0);
                        entry_data_indices.push(None);
                        entry_group_keys.push(None);
                        entry_badge_text.push(String::new());
                        entry_badge_color.push(None);
                    }
                } else if let TabDataState::Error(ref msg) = state.skills_data {
                    entry_labels.push(format!("Error: {}", msg));
                    entry_right_labels.push(String::new());
                    entry_desc_lines.push(vec![]);
                    entry_summary_lines.push(vec![]);
                    entry_fields.push(vec![]);
                    entry_is_header.push(false);
                    entry_dimmed.push(false);
                    entry_indent.push(0);
                    entry_data_indices.push(None);
                    entry_group_keys.push(None);
                    entry_badge_text.push(String::new());
                    entry_badge_color.push(None);
                }
            }
            ExtensionsTab::Workflows => {
                // The builder owns all data states (loaded/empty/error).
                for row in
                    build_workflows_picker_rows(&state.workflows_data, state.picker_state.query())
                {
                    entry_labels.push(row.label);
                    entry_right_labels.push(row.right_label);
                    entry_desc_lines.push(row.desc_lines);
                    entry_summary_lines.push(vec![]);
                    entry_fields.push(row.fields);
                    entry_is_header.push(false);
                    entry_dimmed.push(row.dimmed);
                    entry_indent.push(0);
                    // Browse-only rows: no data indices, no group keys.
                    entry_data_indices.push(None);
                    entry_group_keys.push(None);
                    entry_badge_text.push(String::new());
                    entry_badge_color.push(None);
                }
            }
            ExtensionsTab::Plugins => {
                if let TabDataState::Loaded(ref response) = state.plugins_data {
                    let mut groups = GroupedPlugins::new();
                    for (pi, plugin) in response.plugins.iter().enumerate() {
                        if !fuzzy_matches(&plugin.name, state.picker_state.query()) {
                            continue;
                        }
                        if !filter.matches(plugin.enabled) {
                            continue;
                        }
                        let group = plugin_group(plugin);
                        groups
                            .entry(group.into_sort_key())
                            .or_default()
                            .push((pi, plugin));
                    }
                    for plugins in groups.values_mut() {
                        plugins.sort_by(|a, b| {
                            cmp_str_ci(&a.1.name, &b.1.name).then_with(|| a.0.cmp(&b.0))
                        });
                    }
                    for (group_key, plugins) in &groups {
                        let label = &group_key.label;
                        let group_key = &group_key.key;
                        // While searching we ignore previous collapse state so every plugin inside the group can be seen and matched
                        let searching = !state.picker_state.query().is_empty();
                        let collapsed =
                            !searching && state.plugins_collapsed_groups.contains(group_key);
                        entry_labels.push(format!(
                            "{} ({})",
                            label,
                            plugin_count_label(plugins.len())
                        ));
                        entry_right_labels.push(String::new());
                        entry_desc_lines.push(vec![]);
                        entry_summary_lines.push(vec![]);
                        entry_fields.push(vec![]);
                        entry_is_header.push(false); // group header, but selectable
                        entry_dimmed.push(false);
                        entry_indent.push(0);
                        entry_data_indices.push(None);
                        entry_group_keys.push(Some(group_key.clone()));
                        entry_badge_text.push(String::new());
                        entry_badge_color.push(None);
                        if collapsed {
                            continue;
                        }
                        for &(pi, plugin) in plugins {
                            let version_str = plugin
                                .version
                                .as_ref()
                                .map(|v| format!(" v{v}"))
                                .unwrap_or_default();
                            entry_labels.push(format!("{}{}", plugin.name, version_str));
                            entry_right_labels.push(String::new());
                            // Build description lines from components.
                            let components = build_plugin_fields(plugin);
                            if components.is_empty() {
                                entry_desc_lines.push(vec![]);
                            } else {
                                entry_desc_lines.push(vec![components.join("  ")]);
                            }
                            entry_summary_lines.push(vec![]);
                            // Fields for expanded view.
                            let mut fields = Vec::new();
                            if let Some(ref desc) = plugin.description
                                && !desc.is_empty()
                            {
                                fields.push(("description".to_string(), desc.clone()));
                            }
                            fields.push(("path".to_string(), plugin.root.clone()));
                            entry_fields.push(fields);
                            entry_is_header.push(false);
                            entry_dimmed.push(!plugin.enabled);
                            entry_indent.push(1);
                            entry_data_indices.push(Some(pi));
                            entry_group_keys.push(None);
                            entry_badge_text.push(if !plugin.enabled {
                                "[disabled]".into()
                            } else {
                                String::new()
                            });
                            entry_badge_color.push(if !plugin.enabled {
                                Some(theme.accent_error)
                            } else {
                                None
                            });
                        }
                    }
                } else if let TabDataState::Error(ref msg) = state.plugins_data {
                    entry_labels.push(format!("Error: {}", msg));
                    entry_right_labels.push(String::new());
                    entry_desc_lines.push(vec![]);
                    entry_summary_lines.push(vec![]);
                    entry_fields.push(vec![]);
                    entry_is_header.push(false);
                    entry_dimmed.push(false);
                    entry_indent.push(0);
                    entry_data_indices.push(None);
                    entry_group_keys.push(None);
                    entry_badge_text.push(String::new());
                    entry_badge_color.push(None);
                }
            }
            ExtensionsTab::Hooks => {
                if let TabDataState::Loaded(ref data) = state.hooks_data {
                    let groups = build_hook_groups(
                        &data.hooks,
                        state.hooks_filter,
                        state.picker_state.query(),
                    );
                    for group in &groups {
                        let source_dir = group.source_dir;
                        let label = &group.label;
                        let indices = &group.indices;
                        // While searching we ignore previous collapse state so every hook inside the group can be seen and matched
                        let searching = !state.picker_state.query().is_empty();
                        let collapsed =
                            !searching && state.hooks_collapsed_groups.contains(source_dir);
                        let count = indices.len();
                        let noun = if count == 1 { "hook" } else { "hooks" };
                        entry_labels.push(format!("{label} ({count} {noun})"));
                        entry_right_labels.push(String::new());
                        entry_desc_lines.push(vec![]);
                        entry_summary_lines.push(vec![]);
                        entry_fields.push(vec![]);
                        entry_is_header.push(false); // group header, but selectable
                        entry_dimmed.push(false); // headers
                        entry_indent.push(0);
                        entry_data_indices.push(None);
                        entry_group_keys.push(Some(source_dir.to_string()));
                        entry_badge_text.push(String::new());
                        entry_badge_color.push(None);
                        if collapsed {
                            continue;
                        }
                        for &hi in indices {
                            let Some(hook) = data.hooks.get(hi) else {
                                continue;
                            };
                            entry_labels.push(hook_row_label(hook));
                            let cmd = hook
                                .command
                                .as_deref()
                                .unwrap_or(hook.url.as_deref().unwrap_or("(no command)"));
                            entry_right_labels.push(String::new());
                            entry_desc_lines.push(vec![format!("\u{2192} {}", cmd)]);
                            entry_summary_lines.push(vec![]);
                            entry_fields.push(vec![]);
                            entry_is_header.push(false);
                            entry_dimmed.push(hook.disabled);
                            entry_indent.push(1);
                            entry_data_indices.push(Some(hi));
                            entry_group_keys.push(None);
                            // Pinned (managed-policy) hooks show their state up front, so a refused Disable isn't the first signal
                            // A pinned hook never shows [disabled]
                            entry_badge_text.push(if hook.pinned {
                                "[policy]".into()
                            } else if hook.disabled {
                                "[disabled]".into()
                            } else {
                                String::new()
                            });
                            entry_badge_color.push(if hook.pinned {
                                Some(theme.warning)
                            } else if hook.disabled {
                                Some(theme.accent_error)
                            } else {
                                None
                            });
                        }
                    }
                } else if let TabDataState::Error(ref msg) = state.hooks_data {
                    entry_labels.push(format!("Error: {}", msg));
                    entry_right_labels.push(String::new());
                    entry_desc_lines.push(vec![]);
                    entry_summary_lines.push(vec![]);
                    entry_fields.push(vec![]);
                    entry_is_header.push(false);
                    entry_dimmed.push(false);
                    entry_indent.push(0);
                    entry_data_indices.push(None);
                    entry_group_keys.push(None);
                    entry_badge_text.push(String::new());
                    entry_badge_color.push(None);
                }
            }
            ExtensionsTab::Marketplace => {
                if let TabDataState::Loaded(ref data) = state.marketplace_data {
                    for view in ordered_marketplace_view(&data.sources) {
                        let si = view.source_index;
                        let plugin_order = &view.plugin_indices;
                        let Some(source) = data.sources.get(si) else {
                            continue;
                        };
                        // Force all marketplace sources open while searching so their plugins are considered for matching and displayed
                        let searching = !state.picker_state.query().is_empty();
                        let collapsed =
                            !searching && state.marketplace_collapsed_sources.contains(&si);
                        entry_labels.push(format!(
                            "{} ({})",
                            source.source_name,
                            plugin_count_label(source.plugins.len())
                        ));
                        entry_right_labels.push(String::new());
                        entry_desc_lines.push(vec![]);
                        entry_summary_lines.push(vec![]);
                        if let Some(ref err) = source.error {
                            entry_fields.push(vec![("error".to_string(), err.clone())]);
                        } else {
                            entry_fields.push(vec![]);
                        }
                        entry_is_header.push(false); // source header, but selectable
                        entry_dimmed.push(source.error.is_some());
                        entry_indent.push(0);
                        entry_data_indices.push(None);
                        entry_group_keys.push(Some(si.to_string()));
                        if source.error.is_some() {
                            entry_badge_text.push("[error]".into());
                            entry_badge_color.push(Some(theme.accent_error));
                        } else {
                            entry_badge_text.push(String::new());
                            entry_badge_color.push(None);
                        }
                        if collapsed {
                            continue;
                        }
                        for &pi in plugin_order {
                            let Some(plugin) = source.plugins.get(pi) else {
                                continue;
                            };
                            if !fuzzy_matches(&plugin.name, state.picker_state.query()) {
                                continue;
                            }
                            let status_label = match plugin.install_status.as_str() {
                                "installed" => "[installed]",
                                "update_available" => "[update available]",
                                _ => "",
                            };
                            entry_labels.push(plugin.name.clone());
                            let right = match (plugin.version.as_deref(), plugin.author.as_deref())
                            {
                                (Some(v), Some(a)) => format!("v{v} by {a}"),
                                (Some(v), None) => format!("v{v}"),
                                (None, Some(a)) => format!("by {a}"),
                                (None, None) => String::new(),
                            };
                            entry_right_labels.push(right);
                            let desc = plugin.description.as_deref().unwrap_or("");
                            if desc.is_empty() {
                                entry_desc_lines.push(vec![]);
                            } else {
                                entry_desc_lines.push(vec![desc.to_string()]);
                            }
                            match marketplace_components_summary(plugin) {
                                Some(summary) => entry_summary_lines.push(vec![summary]),
                                None => entry_summary_lines.push(vec![]),
                            }
                            // Fields for expanded view.
                            let mut fields = Vec::new();
                            if let Some(ref version) = plugin.version {
                                fields.push(("version".to_string(), version.clone()));
                            }
                            if let Some(ref author) = plugin.author {
                                fields.push(("author".to_string(), author.clone()));
                            }
                            if let Some(ref category) = plugin.category {
                                fields.push(("category".to_string(), category.clone()));
                            }
                            if !plugin.tags.is_empty() {
                                fields.push(("tags".to_string(), plugin.tags.join(", ")));
                            }
                            match &plugin.components {
                                Some(components) if !components.is_empty() => {
                                    fields.extend(render_components_fields(components));
                                }
                                Some(_) => {
                                    fields.push((
                                        "provides".to_string(),
                                        NO_DETECTABLE_COMPONENTS.to_string(),
                                    ));
                                }
                                None => {
                                    if plugin.remote_url.is_some() {
                                        fields.push((
                                            "provides".to_string(),
                                            "contents shown after install".to_string(),
                                        ));
                                    }
                                }
                            }
                            if plugin.install_status != "not_installed" {
                                fields.push(("status".to_string(), plugin.install_status.clone()));
                                if let Some(ref iv) = plugin.installed_version {
                                    fields.push(("installed".to_string(), iv.clone()));
                                }
                            }
                            entry_fields.push(fields);
                            entry_is_header.push(false);
                            entry_dimmed.push(false); // marketplace items aren't disabled
                            entry_indent.push(1);
                            entry_data_indices.push(Some(si));
                            entry_group_keys.push(None);
                            entry_badge_text.push(status_label.to_string());
                            entry_badge_color.push(match plugin.install_status.as_str() {
                                "installed" => Some(theme.accent_success),
                                "update_available" => Some(theme.warning),
                                _ => None,
                            });
                        }
                    }
                } else if let TabDataState::Error(ref msg) = state.marketplace_data {
                    entry_labels.push(format!("Error: {}", msg));
                    entry_right_labels.push(String::new());
                    entry_desc_lines.push(vec![]);
                    entry_summary_lines.push(vec![]);
                    entry_fields.push(vec![]);
                    entry_is_header.push(false);
                    entry_dimmed.push(false);
                    entry_indent.push(0);
                    entry_data_indices.push(None);
                    entry_group_keys.push(None);
                    entry_badge_text.push(String::new());
                    entry_badge_color.push(None);
                }
            }
            ExtensionsTab::McpServers => {
                if let TabDataState::Loaded(ref servers) = state.mcps_data {
                    use crate::views::mcps_modal::{
                        McpSectionId, McpServerDisplayStatus, section_description_lines,
                        section_for, section_key, section_label,
                    };

                    init_mcps_section_collapse_on_first_load(
                        &mut state.mcps_collapsed_sections,
                        &mut state.mcps_section_collapse_initialized,
                        servers,
                    );

                    let searching = !state.picker_state.query().is_empty();
                    let mut sections: std::collections::BTreeMap<
                        McpSectionId,
                        Vec<(usize, &crate::views::mcps_modal::McpServerInfo)>,
                    > = std::collections::BTreeMap::new();
                    for (si, server) in servers.iter().enumerate() {
                        let display_name = server.display_name.as_deref().unwrap_or(&server.name);
                        if !fuzzy_matches(display_name, state.picker_state.query()) {
                            continue;
                        }
                        if !state.mcps_filter.matches(server.enabled) {
                            continue;
                        }
                        sections
                            .entry(section_for(server))
                            .or_default()
                            .push((si, server));
                    }

                    for (section_id, section_servers) in &sections {
                        let sec_key = section_key(section_id);
                        let section_collapsed = mcp_section_children_hidden(
                            &state.mcps_collapsed_sections,
                            &sec_key,
                            searching,
                        );
                        entry_labels.push(section_label(section_id, section_servers.len()));
                        entry_right_labels.push(String::new());
                        entry_desc_lines.push(section_description_lines(
                            section_id,
                            state.session_team_id.as_deref(),
                        ));
                        entry_summary_lines.push(vec![]);
                        entry_fields.push(vec![]);
                        entry_is_header.push(false);
                        entry_dimmed.push(false);
                        entry_indent.push(0);
                        entry_data_indices.push(None);
                        entry_group_keys.push(Some(sec_key));
                        entry_badge_text.push(String::new());
                        entry_badge_color.push(None);
                        if section_collapsed {
                            continue;
                        }
                        for &(si, server) in section_servers {
                            entry_labels.push(
                                server
                                    .display_name
                                    .clone()
                                    .unwrap_or_else(|| server.name.clone()),
                            );
                            entry_right_labels.push(format!("({})", server.source));
                            // Summary line: name the actual cause of an empty tool list instead of guessing at connection state.
                            if server.tools.is_empty() {
                                let line =
                                    if server.status == McpServerDisplayStatus::BlockedByPolicy {
                                        // The reason already carries its source in parentheses.
                                        match server.blocked_reason.as_deref() {
                                            Some(reason) => format!("blocked by policy — {reason}"),
                                            None => "blocked by policy".to_string(),
                                        }
                                    } else if !server.enabled {
                                        "no tools — server is disabled".to_string()
                                    } else if matches!(
                                        server.status,
                                        McpServerDisplayStatus::SetupRequired
                                            | McpServerDisplayStatus::NeedsAuth
                                    ) {
                                        format!("no tools — {}", server.status.label())
                                    } else {
                                        "no tools (server may not be connected)".to_string()
                                    };
                                entry_desc_lines.push(vec![line]);
                            } else {
                                let enabled_count =
                                    server.tools.iter().filter(|t| t.enabled).count();
                                if enabled_count == server.tools.len() {
                                    entry_desc_lines
                                        .push(vec![format!("{} tools", server.tools.len())]);
                                } else {
                                    entry_desc_lines.push(vec![format!(
                                        "{} tools ({} enabled)",
                                        server.tools.len(),
                                        enabled_count
                                    )]);
                                }
                            }
                            entry_summary_lines.push(vec![]);
                            entry_fields.push(vec![]);
                            let tools_group_key = format!("mcp-tools:{si}");
                            entry_is_header.push(false);
                            entry_dimmed.push(!server.enabled);
                            entry_indent.push(1);
                            entry_data_indices.push(Some(si));
                            entry_group_keys.push(Some(tools_group_key));
                            let (badge_text, badge_col) = mcp_row_badge(server, &theme);
                            entry_badge_text.push(badge_text);
                            entry_badge_color.push(badge_col);
                            if state.mcps_tools_expanded.contains(&si) {
                                for t in &server.tools {
                                    entry_labels.push(
                                        t.display_name.clone().unwrap_or_else(|| t.name.clone()),
                                    );
                                    entry_right_labels.push(String::new());
                                    let desc = t.description.as_deref().unwrap_or("");
                                    if desc.is_empty() {
                                        entry_desc_lines.push(vec![]);
                                    } else {
                                        entry_desc_lines.push(vec![desc.to_string()]);
                                    }
                                    entry_summary_lines.push(vec![]);
                                    entry_fields.push(vec![]);
                                    entry_is_header.push(false);
                                    entry_dimmed.push(!t.enabled);
                                    entry_indent.push(2);
                                    entry_data_indices.push(Some(si));
                                    entry_group_keys.push(None);
                                    let tool_badge = if !t.enabled {
                                        ("[disabled]".to_string(), Some(theme.accent_error))
                                    } else {
                                        (String::new(), None)
                                    };
                                    entry_badge_text.push(tool_badge.0);
                                    entry_badge_color.push(tool_badge.1);
                                }
                            }
                        }
                    }
                } else if let TabDataState::Error(ref msg) = state.mcps_data {
                    entry_labels.push(format!("Error: {}", msg));
                    entry_right_labels.push(String::new());
                    entry_desc_lines.push(vec![]);
                    entry_summary_lines.push(vec![]);
                    entry_fields.push(vec![]);
                    entry_is_header.push(false);
                    entry_dimmed.push(false);
                    entry_indent.push(0);
                    entry_data_indices.push(None);
                    entry_group_keys.push(None);
                    entry_badge_text.push(String::new());
                    entry_badge_color.push(None);
                }
            }
        }
    }

    // Override badge for the entry with an in-flight action.
    if let Some(pending_idx) = state.pending_entry_index
        && let Some(ref pending_text) = state.pending_action
    {
        if let Some(badge) = entry_badge_text.get_mut(pending_idx) {
            *badge = format!("[{}]", pending_text.trim_end_matches("..."));
        }
        if let Some(color) = entry_badge_color.get_mut(pending_idx) {
            *color = Some(theme.warning);
        }
    }
    // A completed action marks its row with an auto-expiring checkmark
    // A state badge from the refreshed list (e.g. `[disabled]`) is the feedback and takes precedence; the checkmark only fills badge-less rows.
    if let Some(ref n) = state.result_notice
        && let Some(row) = n.entry_index
        && let Some(badge) = entry_badge_text.get_mut(row)
        && badge.is_empty()
    {
        *badge = "✓".to_string();
        if let Some(color) = entry_badge_color.get_mut(row) {
            *color = Some(theme.accent_success);
        }
    }
    // Build the PickerField slices from owned data.
    let field_slices: Vec<Vec<picker::PickerField<'_>>> = entry_fields
        .iter()
        .map(|fields| {
            fields
                .iter()
                .map(|(l, v)| picker::PickerField {
                    label: l.as_str(),
                    value: v.as_str(),
                })
                .collect()
        })
        .collect();
    let desc_line_refs: Vec<Vec<&str>> = entry_desc_lines
        .iter()
        .map(|lines| lines.iter().map(|s| s.as_str()).collect())
        .collect();
    let summary_line_refs: Vec<Vec<&str>> = entry_summary_lines
        .iter()
        .map(|lines| lines.iter().map(|s| s.as_str()).collect())
        .collect();

    // Build non_selectable mask (MCP section labels are not focusable rows).
    let non_selectable = build_entry_non_selectable(&entry_is_header, &entry_group_keys);
    let non_selectable_clickable = build_entry_non_selectable_clickable(&entry_group_keys);

    // Min-clamp and skip rows marked non-selectable for this frame's footer and highlight
    // Do not write to `state` until after `render_modal_window` succeeds
    // An early return would desync `selected` from entry maps published only post-paint
    let entry_count = entry_labels.len();
    let selected =
        picker::first_selectable_index(state.picker_state.selected, entry_count, &non_selectable);

    // Build per-tab action keys for the footer shortcuts.
    // Space enable/disable uses the freshly built entry-mapping locals (not `state.entry_*`, which are published once after paint below)
    let action_keys = extensions_action_keys(state.active_tab);
    let marketplace_row = marketplace_selected_row(
        state,
        &entry_labels,
        &entry_data_indices,
        &entry_group_keys,
        selected,
    );

    // Build owned labels for dynamic action-key shortcuts so we can borrow from them without leaking memory
    // Each entry is `(original_index, label)` so the shortcut `id` stays aligned with `action_keys` even when some keys have no display string
    let action_labels: Vec<(usize, String)> = action_keys
        .iter()
        .enumerate()
        .filter_map(|(i, &(ch, desc))| {
            let key_str = action_key_display(ch);
            if key_str.is_empty() {
                return None;
            }
            // Don't advertise actions the selection will refuse; the keys still answer with the refusal if pressed
            let suppressed = match ch {
                ' ' => {
                    selected_hook_policy_enforced_at(
                        state,
                        &entry_data_indices,
                        &entry_group_keys,
                        selected,
                    ) || selected_mcp_policy_blocked_at(state, &entry_data_indices, selected)
                }
                'x' => !selected_hook_source_removable_at(
                    state,
                    &entry_data_indices,
                    &entry_group_keys,
                    selected,
                ),
                _ => false,
            } || marketplace_row
                .as_ref()
                .is_some_and(|row| marketplace_key_suppressed(ch, row));
            if suppressed {
                return None;
            }
            let verb = action_key_footer_desc_for_mapping(
                ch,
                desc,
                state,
                &entry_data_indices,
                &entry_group_keys,
                selected,
            );
            Some((i, format!("{key_str} {verb}")))
        })
        .collect();

    // Custom render is used because the dismissal keys ("any key") are multi-word and would not split
    // correctly in the default Shortcut renderer. Connectors wait uses real clickable Shortcuts so
    // hover/click match the rest of the modal chrome (`esc back` dismisses the overlay only).
    let modal_msg_kind = match &state.modal_message {
        Some(ModalMessage::Error(_) | ModalMessage::Info(_)) => Some(ModalMsgKind::Error),
        Some(ModalMessage::Confirmation { .. }) => Some(ModalMsgKind::Confirm),
        None if state.is_managed_connectors_wait() => Some(ModalMsgKind::ConnectorsWait),
        None => None,
    };
    let mut shortcuts: Vec<Shortcut<'_>> = Vec::new();
    if matches!(modal_msg_kind, Some(ModalMsgKind::ConnectorsWait)) {
        // Same label and id as the list footer's refresh entry, so the binding cannot drift.
        if let Some(&(i, ref label)) = action_labels.iter().find(|&&(i, _)| {
            action_keys
                .get(i)
                .is_some_and(|k| k.0 == MCP_SERVERS_REFRESH_KEY)
        }) {
            shortcuts.push(Shortcut {
                label,
                clickable: true,
                id: 100 + i,
            });
        }
        // Same non-clickable hint as the list footer; the painted URL is the mouse target.
        shortcuts.push(Shortcut {
            label: MCP_SERVERS_OPEN_CONNECTORS_FOOTER,
            clickable: false,
            id: 0,
        });
        shortcuts.push(Shortcut {
            label: "esc back",
            clickable: true,
            id: WAIT_BACK_SHORTCUT_ID,
        });
    } else if modal_msg_kind.is_some() {
        // Modal message overlay (error/confirmation) is rendered with its own dismissal hint in the footer below
        // Leave the standard shortcuts list empty
    } else if state.picker_state.search_active && state.input.is_none() && state.mcp_setup.is_none()
    {
        // Search bar has focus: hide the shortcuts footer entirely so it doesn't compete visually with the typing cursor
        // Hiding also stops typed letters appearing to map to advertised actions (they go into the query, not shortcuts)
        // Input-mode is handled below; it owns its own footer.
    } else if state.mcp_setup.is_some() {
        shortcuts.push(Shortcut {
            label: "Enter save and authenticate",
            clickable: false,
            id: 0,
        });
        shortcuts.push(Shortcut {
            label: "↑/↓ select",
            clickable: false,
            id: 0,
        });
        shortcuts.push(Shortcut {
            label: "Esc cancel",
            clickable: false,
            id: 0,
        });
    } else if let Some(ref input) = state.input {
        // "Add"/input mode: show the keys the input form actually handles
        // Tab is either path completion (single-field) or field navigation (multi-field)
        shortcuts.push(Shortcut {
            label: "Enter submit",
            clickable: false,
            id: 0,
        });
        shortcuts.push(Shortcut {
            label: if input.is_multi_field() {
                "Tab/Shift+Tab field"
            } else {
                "Tab complete"
            },
            clickable: false,
            id: 0,
        });
        shortcuts.push(Shortcut {
            label: "Esc cancel",
            clickable: false,
            id: 0,
        });
    } else {
        // Tab/Shift+Tab cycles tabs (handled in picker.rs). Click on the hint cycles to the next tab only
        // (sentinel id 98, dispatched in `handle_extensions_modal_mouse`).
        shortcuts.push(Shortcut {
            label: "Tab tabs",
            clickable: true,
            id: 98,
        });
        for &(orig_idx, ref label) in &action_labels {
            shortcuts.push(Shortcut {
                label: label.as_str(),
                clickable: true,
                id: 100 + orig_idx,
            });
        }
        if state.active_tab == ExtensionsTab::McpServers {
            shortcuts.push(Shortcut {
                label: MCP_SERVERS_OPEN_CONNECTORS_FOOTER,
                clickable: false,
                id: 0,
            });
        }
        // `e` / Shift+e / Enter still expands and collapses (handled by the picker's built-in expandable branch)
        // The hint is omitted from the footer to save space; the cheatsheet still lists it
        // ID 99 is the close action, handled in the mouse handler
        shortcuts.push(Shortcut {
            label: "Esc close",
            clickable: true,
            id: 99,
        });
        // Show `i search` in the footer when vim nav mode is active. On those tabs `i` never opens search,
        // so the hint would mislabel the key.
        let i_is_action_key = extensions_action_keys(state.active_tab)
            .iter()
            .any(|&(ch, _)| ch == 'i');
        if !i_is_action_key {
            modal_window::push_vim_nav_search_hint(
                &mut shortcuts,
                state.picker_state.search_active,
            );
        }
    }

    // Render modal window chrome.
    let modal_config = ModalWindowConfig {
        // Empty title; the tab bar identifies the modal contents
        title: "",
        tabs: Some(&labels),
        shortcuts: &shortcuts,
        sizing: ModalSizing {
            width_pct: 0.65,
            max_width: 160,
            min_width: 40,
            v_margin: 3,
            h_pad: 2,
            v_pad: 2,
            footer_lines: 2,
        }
        .with_compact(compact),
        fold_info: None,
    };
    let Some(ModalContentArea {
        content: content_area,
        footer: footer_area,
        inner_x,
        inner_width,
    }) =
        modal_window::render_modal_window(buf, full_area, &mut state.window, &modal_config, &theme)
    else {
        // Too small to paint: leave the selection and entry caches unchanged together (see clamp comment above)
        return;
    };

    // Commit the clamped selection now that paint will continue and entry maps will be published later this frame
    state.picker_state.selected = selected;

    // In input ("Add") mode the search bar, filter indicator, and divider are hidden so the bordered input form can own the full content area
    // The search controls are irrelevant while the user is typing into a form, and the divider would float above the form awkwardly

    let search_width = content_area.width;
    if !in_input_mode {
        // Search bar at top of content area.
        let search_active_render = state.picker_state.search_active;
        picker::render_picker_search_bar(
            buf,
            content_area.x,
            content_area.y,
            search_width,
            &theme,
            &state.picker_state,
            search_active_render,
            true, // show_search_hint
            Some(theme.bg_base),
        );
    }

    // Filter indicator (optional, right-aligned on search row).
    if has_filter && !in_input_mode {
        let rect = picker::render_filter_indicator(
            buf,
            content_area.x,
            content_area.y,
            search_width,
            &theme,
            filter.label(),
            "f",
            filter != StatusFilter::All,
            state.picker_state.filter_hovered,
        );
        state.picker_state.filter_area = Some(rect);
    } else {
        state.picker_state.filter_area = None;
    }

    // Divider below search; spans full inner width (border to border)
    // Suppressed in input mode (no search bar above to divide from).
    let sep_y = content_area.y + 1;
    if !in_input_mode && sep_y < content_area.y + content_area.height {
        picker::render_divider(
            buf,
            inner_x,
            sep_y,
            inner_width,
            &theme,
            Some(theme.bg_base),
        );
    }

    // In input mode the form takes the full content area (no search/divider chrome above)
    // Otherwise entries start one row below the divider
    let entries_start_y = if in_input_mode {
        content_area.y
    } else {
        sep_y + 1
    };
    // Search-bar hit area: zero-rect in input mode so a click in that (now empty) row doesn't accidentally activate search underneath
    let search_bar_rect = if in_input_mode {
        Rect::default()
    } else {
        Rect::new(content_area.x, content_area.y, content_area.width, 1)
    };

    // Underline the Managed section's last description line (the connectors URL) so it reads as a link
    let managed_section_key =
        crate::views::mcps_modal::section_key(&crate::views::mcps_modal::McpSectionId::Managed);
    // `underline_last_desc` and the recorded click band both assume the URL is the LAST Managed description line
    // The debug_assert trips if that ever stops holding
    debug_assert!(
        crate::views::mcps_modal::section_description_lines(
            &crate::views::mcps_modal::McpSectionId::Managed,
            state.session_team_id.as_deref(),
        )
        .last()
        .is_some_and(|l| l.starts_with('[') && l.ends_with(']')),
        "Managed section's last description line must be the bracketed connectors URL",
    );
    let picker_entries: Vec<picker::PickerEntry<'_>> = entry_labels
        .iter()
        .enumerate()
        .map(|(i, label)| {
            if entry_is_header.get(i).copied().unwrap_or(false) {
                picker::PickerEntry::Header {
                    label: label.as_str(),
                }
            } else {
                let group_key = entry_group_keys.get(i).and_then(|k| k.as_ref());
                let is_collapsible = group_key.is_some();
                // For collapsible group headers, `expanded` reflects whether the group's children are visible (not in the collapsed set)
                // For regular items, it reflects the picker's per-row detail expansion
                let is_expanded = if is_collapsible {
                    state.is_group_expanded(i, group_key.unwrap())
                } else {
                    state.picker_state.expanded.contains(&i)
                };
                picker::PickerEntry::Row(picker::PickerRow {
                    label: label.as_str(),
                    right_label: entry_right_labels.get(i).map(|s| s.as_str()).unwrap_or(""),
                    // Stays painted while the tab bar holds focus: row-scoped action keys still act on this row there
                    selected: !state.picker_state.search_active && i == state.picker_state.selected,
                    expanded: is_expanded,
                    fields: field_slices.get(i).map(|s| s.as_slice()).unwrap_or(&[]),
                    description_lines: desc_line_refs.get(i).map(|s| s.as_slice()).unwrap_or(&[]),
                    summary_lines: summary_line_refs
                        .get(i)
                        .map(|s| s.as_slice())
                        .unwrap_or(&[]),
                    dimmed: entry_dimmed.get(i).copied().unwrap_or(false),
                    indent: entry_indent.get(i).copied().unwrap_or(0),
                    badge: entry_badge_text.get(i).map(|s| s.as_str()).unwrap_or(""),
                    badge_color: entry_badge_color.get(i).copied().flatten(),
                    collapsible: is_collapsible,
                    underline_last_desc: state.modal_message.is_none()
                        && group_key.is_some_and(|k| *k == managed_section_key),
                })
            }
        })
        .collect();

    // Render entries into the area below the divider.
    let entries_area = Rect {
        x: content_area.x,
        y: entries_start_y,
        width: content_area.width,
        height: content_area
            .height
            .saturating_sub(entries_start_y.saturating_sub(content_area.y)),
    };
    // In input mode the entry list is intentionally empty (we skip the entry-builder loop above). That
    // message would mislead: there are no entries because we're showing a form, not because nothing
    // matched.
    let (item_rects, entry_indices) = if in_input_mode {
        // No picker render in input mode: clear any stale recorded link band.
        state.picker_state.link_band = None;
        (Vec::new(), Vec::new())
    } else {
        let content_hit = picker::render_picker_content_with_scrollbar_x(
            buf,
            entries_area,
            &theme,
            &mut state.picker_state,
            &picker_entries,
            &non_selectable,
            &non_selectable_clickable,
            Some(theme.bg_base),
            loading,
            tick,
            inner_x + inner_width - 1,
        );
        (content_hit.item_rects, content_hit.entry_indices)
    };

    // Store hit areas for mouse handling
    // Build a PickerHitAreas so handle_picker_input (used for content-level events) works
    let filter_rect = state.picker_state.filter_area;
    state.picker_state.hit_areas = Some(picker::PickerHitAreas {
        close_button: Rect::default(), // handled by ModalWindow
        search_bar: search_bar_rect,
        item_rects,
        entry_indices,
        tab_rects: vec![], // handled by ModalWindow
        filter_rect,
    });
    state.entry_data_indices = entry_data_indices;
    state.entry_labels_cache = entry_labels;
    state.entry_group_keys = entry_group_keys;
    state.entry_non_selectable = non_selectable;
    state.entry_non_selectable_clickable = non_selectable_clickable;

    // Render input form overlay (when in input mode).
    if let Some(ref setup) = state.mcp_setup {
        let form_y = entries_start_y;
        let form_height = entries_area.height;
        if form_height > 0 {
            let form_area = Rect::new(content_area.x, form_y, content_area.width, form_height);
            render_mcp_setup_form(buf, form_area, setup, &theme);
        }
    } else if let Some(ref input) = state.input {
        let form_y = entries_start_y;
        let form_height = entries_area.height;
        if form_height > 0 {
            let form_area = Rect::new(content_area.x, form_y, content_area.width, form_height);
            render_input_form(buf, form_area, input, &theme);
        }
    }

    // Render the full-screen pending overlay when no specific entry is targeted
    // AddSource is one: the new row doesn't exist yet, so there's no entry badge to show
    // Covers the picker content with a centered spinner and message
    if state.has_tab_wide_pending_overlay()
        && let Some(popup_rect) = state.window.popup_area
        && let Some(msg_area) = overlay_content_rect(
            popup_rect,
            popup_rect.y + popup_rect.height.saturating_sub(1),
        )
    {
        let label = state.pending_action.as_deref().unwrap_or("Processing...");
        let frames = crate::glyphs::braille_spinner_frames();
        let frame_idx = (tick / SPINNER_DIVISOR) as usize % frames.len();
        let display = format!("{} {label}", frames.get(frame_idx).copied().unwrap_or(""));
        fill_overlay_content(buf, msg_area, &theme);
        let text_style = Style::reset().fg(theme.accent_tool).bg(theme.bg_base);
        let msg_y = msg_area.y + msg_area.height / 2;
        let msg_x = msg_area.x + msg_area.width.saturating_sub(display.width() as u16) / 2;
        buf.set_string(msg_x, msg_y, &display, text_style);
    }

    if let Some(popup_rect) = state.window.popup_area
        && let Some(msg_area) = overlay_content_rect(popup_rect, footer_area.y)
        && let Some(wait) = state.active_managed_connectors_wait_mut()
    {
        crate::views::managed_connectors_wait::render_managed_connectors_wait(
            buf, msg_area, wait, &theme,
        );
    }
    // Stop the overlay above the footer so the dismissal hint we render into the footer below
    // stays visible. Applies to errors, info, and confirmations.
    let overlay_text: Option<(&str, ratatui::style::Color)> = match &state.modal_message {
        Some(ModalMessage::Error(e)) => Some((e.as_str(), theme.accent_error)),
        Some(ModalMessage::Info(m)) => Some((m.as_str(), theme.text_secondary)),
        Some(ModalMessage::Confirmation { message, .. }) => {
            Some((message.as_str(), theme.accent_tool))
        }
        None => None,
    };
    if let Some((text, fg)) = overlay_text
        && let Some(popup_rect) = state.window.popup_area
        && let Some(msg_area) = overlay_content_rect(popup_rect, footer_area.y)
    {
        fill_overlay_content(buf, msg_area, &theme);
        let text_style = Style::reset().fg(fg).bg(theme.bg_base);
        let pad = 2u16;
        let max_w = msg_area.width.saturating_sub(pad * 2) as usize;
        let wrapped_lines: Vec<&str> = word_wrap(text, max_w);
        let msg_height = wrapped_lines.len().min(msg_area.height as usize);
        let msg_y = msg_area.y + (msg_area.height.saturating_sub(msg_height as u16)) / 2;
        // Centered: left-aligned overlay text reads poorly.
        for (i, wline) in wrapped_lines.iter().enumerate().take(msg_height) {
            let line_w = UnicodeWidthStr::width(*wline) as u16;
            let x = msg_area.x + pad + max_w.saturating_sub(line_w as usize) as u16 / 2;
            buf.set_string(x, msg_y + i as u16, wline, text_style);
        }
    }

    // Custom render (not via Shortcut) is needed because dismissal keys ("any key") are multi-word.
    if let Some(kind) = modal_msg_kind {
        let segments: &[(&str, &str)] = match kind {
            ModalMsgKind::Error => &[("any key", " back")],
            ModalMsgKind::Confirm => &[("y", " confirm"), ("any other key", " cancel")],
            ModalMsgKind::ConnectorsWait => &[],
        };
        if !segments.is_empty() {
            render_footer_hint_segments(buf, footer_area, segments, &theme);
        }
    } else if let Some(ref n) = state.result_notice
        && footer_area.height > 0
    {
        // Result status line (per-row and tab-wide): a non-covering success line in the footer so the list stays visible above it
        // Auto-expires; the per-row case also gets a "✓" on its row
        let text = n.message.lines().next().unwrap_or(n.message.as_str());
        let avail = footer_area.width.saturating_sub(2) as usize;
        let shown: String = if UnicodeWidthStr::width(text) > avail {
            // Truncate by display width (file convention) so wide chars can't overflow the footer, then add an ellipsis
            let mut s = String::new();
            let mut w = 0usize;
            for ch in text.chars() {
                let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                if w + cw > avail.saturating_sub(1) {
                    break;
                }
                w += cw;
                s.push(ch);
            }
            s.push('…');
            s
        } else {
            text.to_string()
        };
        let y = footer_area.y + footer_area.height.saturating_sub(1);
        // The shortcuts bar renders underneath this row and its keys are BOLD
        // `set_string` only *merges* style, so `Style::default()` would leave that bold on any cell the message overwrites (partial-bold bleed)
        // `Style::reset()` clears all existing modifiers first.
        let clear_style = Style::reset().bg(theme.bg_base);
        let text_style = Style::reset().fg(theme.accent_success).bg(theme.bg_base);
        // Centered like the footer hint segments and the covering overlay.
        let shown_x = footer_area.x
            + footer_area
                .width
                .saturating_sub(UnicodeWidthStr::width(shown.as_str()) as u16)
                / 2;
        buf.set_string(
            footer_area.x,
            y,
            " ".repeat(footer_area.width as usize),
            clear_style,
        );
        buf.set_string(shown_x, y, &shown, text_style);
    }
}

fn render_mcp_setup_form(buf: &mut Buffer, area: Rect, setup: &McpSetupFormState, theme: &Theme) {
    if area.height < 6 || area.width < 20 {
        return;
    }
    let h_inset: u16 = 2;
    let x = area.x + h_inset;
    let w = area.width.saturating_sub(h_inset * 2);
    let rows = (setup.field.options.len() as u16).saturating_add(4);
    let top = area.y + area.height.saturating_sub(rows) / 2;
    let title = format!("{} · {}", setup.server_name, setup.field.label);
    buf.set_string(
        x,
        top,
        take_by_width(&title, w as usize),
        Style::default()
            .fg(theme.accent_user)
            .bg(theme.bg_base)
            .add_modifier(Modifier::BOLD),
    );
    let hint = "Save and authenticate";
    buf.set_string(
        x,
        top.saturating_add(1),
        hint,
        Style::default().fg(theme.gray).bg(theme.bg_base),
    );
    for (idx, option) in setup.field.options.iter().enumerate() {
        let y = top.saturating_add(3).saturating_add(idx as u16);
        if y >= area.y + area.height {
            break;
        }
        let selected = idx == setup.selected;
        let marker = if selected { "❯" } else { " " };
        let label = format!("{marker} {}", option.label);
        let style = if selected {
            Style::default()
                .fg(theme.text_primary)
                .bg(theme.bg_highlight)
        } else {
            Style::default().fg(theme.text_primary).bg(theme.bg_base)
        };
        buf.set_string(x, y, " ".repeat(w as usize), style);
        buf.set_string(x, y, take_by_width(&label, w as usize), style);
    }
    if let Some(ref err) = setup.error {
        let y = area.y + area.height.saturating_sub(1);
        buf.set_string(
            x,
            y,
            take_by_width(err, w as usize),
            Style::default().fg(theme.accent_error).bg(theme.bg_base),
        );
    }
}

/// Which full-window overlay owns the footer: a message (error/info/confirm) with its dismissal
/// hint, or the connectors wait with its own shortcuts. Either one also suppresses the result notice.
#[derive(Debug, Clone, Copy)]
enum ModalMsgKind {
    Error,
    Confirm,
    ConnectorsWait,
}

/// Render a centered list of (key, label) hint segments into the bottom row of `footer_area`, joined by `  |  ` separators.
/// Mirrors the styling used by `modal_window::render_modal_shortcuts` so custom dismissal hints look the same as standard footer shortcuts.
fn render_footer_hint_segments(
    buf: &mut Buffer,
    footer_area: Rect,
    segments: &[(&str, &str)],
    theme: &Theme,
) {
    if footer_area.width == 0 || footer_area.height == 0 || segments.is_empty() {
        return;
    }
    let separator = "  |  ";
    let sep_w = separator.width() as u16;

    let mut total_w: u16 = 0;
    for (i, (key, label)) in segments.iter().enumerate() {
        if i > 0 {
            total_w = total_w.saturating_add(sep_w);
        }
        total_w = total_w.saturating_add(key.width() as u16);
        total_w = total_w.saturating_add(label.width() as u16);
    }
    if total_w == 0 || total_w > footer_area.width {
        return;
    }

    let key_style = Style::default()
        .fg(theme.text_secondary)
        .bg(theme.bg_base)
        .add_modifier(ratatui::style::Modifier::BOLD);
    let label_style = Style::default().fg(theme.gray).bg(theme.bg_base);
    let sep_style = Style::default().fg(theme.gray_dim).bg(theme.bg_base);

    let mut x = footer_area.x + footer_area.width.saturating_sub(total_w) / 2;
    let y = footer_area.y + footer_area.height.saturating_sub(1);
    for (i, (key, label)) in segments.iter().enumerate() {
        if i > 0 {
            buf.set_string(x, y, separator, sep_style);
            x += sep_w;
        }
        let kw = key.width() as u16;
        buf.set_string(x, y, *key, key_style);
        x += kw;
        if !label.is_empty() {
            buf.set_string(x, y, *label, label_style);
            x += label.width() as u16;
        }
    }
}

/// Render an inline input form for commands that need arguments. Each field gets its own rounded
/// border around the input row, mirroring the prompt input chrome. Labels sit above the bordered
/// row so they remain visible. Layout (stacked, one field shown).
fn render_input_form(buf: &mut Buffer, area: Rect, input: &ModalInput, theme: &Theme) {
    if area.height < 4 || area.width < 20 {
        return;
    }

    // Per field: 1 label row + 3 rows for the bordered input (top border + content + bottom border)
    let field_count = input.fields().len() as u16;
    const ROWS_PER_FIELD: u16 = 4;
    let separators = field_count.saturating_sub(1); // 1 blank row between fields
    let form_rows = field_count * ROWS_PER_FIELD + separators;
    // Reserve room for an inline error row when present (1 spacer + 1 line).
    let error_rows: u16 = if input.error.is_some() { 2 } else { 0 };
    let total_rows = form_rows + error_rows;

    // Center vertically within the available area.
    let form_top = area.y + area.height.saturating_sub(total_rows) / 2;
    // Horizontal inset so the bordered box doesn't sit flush against the outer modal border
    let h_inset: u16 = 2;
    let box_x = area.x + h_inset;
    let box_w = area.width.saturating_sub(h_inset * 2);
    if box_w < 10 {
        return;
    }
    let label_x = box_x;

    let label_style = Style::default()
        .fg(theme.accent_user)
        .bg(theme.bg_base)
        .add_modifier(Modifier::BOLD);
    let label_dim_style = Style::default()
        .fg(theme.gray_dim)
        .bg(theme.bg_base)
        .add_modifier(Modifier::BOLD);
    let text_style = Style::default().fg(theme.text_primary).bg(theme.bg_base);
    let placeholder_style = Style::default().fg(theme.gray).bg(theme.bg_base);
    let prompt_style = Style::default().fg(theme.gray).bg(theme.bg_base);
    let prompt_prefix = crate::glyphs::prompt_arrow();
    let prompt_w = prompt_prefix.width() as u16;

    let mut cur_y = form_top;
    for (fi, field) in input.fields().iter().enumerate() {
        if cur_y >= area.y + area.height {
            break;
        }

        let is_focused = fi == input.focused_index();

        // Row 1: Label (sits above the bordered input, not inside).
        let ls = if is_focused {
            label_style
        } else {
            label_dim_style
        };
        buf.set_string(label_x, cur_y, field.label(), ls);
        cur_y += 1;

        // Rows 2-4: Rounded border around the single-line input.
        // Need at least 3 rows to fit top/content/bottom borders.
        let remaining = (area.y + area.height).saturating_sub(cur_y);
        if remaining < 3 {
            break;
        }
        let box_rect = Rect::new(box_x, cur_y, box_w, 3);
        let border_color = if is_focused {
            theme.prompt_border_active
        } else {
            theme.prompt_border
        };
        let border_style = Style::default().fg(border_color).bg(theme.bg_base);
        let block = ratatui::widgets::Block::default()
            .borders(ratatui::widgets::Borders::ALL)
            .border_type(ratatui::widgets::BorderType::Rounded)
            .border_style(border_style)
            .style(Style::default().bg(theme.bg_base));
        let inner = block.inner(box_rect);
        ratatui::widgets::Widget::render(block, box_rect, buf);

        // Content row: the prompt prefix, then the input text or placeholder
        // Pad 1 cell from the left side of the bordered inner area.
        let content_x = inner.x + 1;
        let content_y = inner.y;
        // Available text width = inner width - left pad - prompt prefix - 1 right margin.
        let max_text_w = inner.width.saturating_sub(1 + prompt_w + 1).max(1) as usize;

        buf.set_string(content_x, content_y, prompt_prefix, prompt_style);
        let text_x = content_x + prompt_w;

        if field.text().is_empty() {
            // Placeholder only renders when the field is NOT focused
            // This matches the prompt widget convention so the cursor isn't overlapping placeholder text on the active row
            if !is_focused && let Some(ph) = field.placeholder() {
                let display: String = take_by_width(ph, max_text_w);
                buf.set_string(text_x, content_y, &display, placeholder_style);
            }
            if is_focused && let Some(cell) = buf.cell_mut((text_x, content_y)) {
                cell.set_style(theme.block_cursor_over(theme.bg_base));
            }
        } else {
            let viewport = field.viewport(max_text_w);
            let visible = field
                .text()
                .get(viewport.visible_byte_range.clone())
                .unwrap_or("");
            buf.set_string(text_x, content_y, visible, text_style);

            if is_focused {
                let cx = text_x + viewport.cursor_display_column as u16;
                if cx < inner.x + inner.width
                    && let Some(cell) = buf.cell_mut((cx, content_y))
                {
                    cell.set_style(theme.block_cursor_over(theme.bg_base));
                }
            }
        }

        cur_y += 3; // top border + content + bottom border

        // Blank separator between fields (skip after last field).
        if fi + 1 < input.fields().len() {
            cur_y += 1;
        }
    }

    // Inline error message below the form (outside the field borders).
    if let Some(ref err) = input.error {
        cur_y += 1;
        if cur_y < area.y + area.height {
            let error_style = Style::default().fg(theme.accent_error).bg(theme.bg_base);
            let display = take_by_width(err, box_w.saturating_sub(2) as usize);
            buf.set_string(label_x, cur_y, &display, error_style);
        }
    }
}

