use super::RemoteSettings;
use serde::{Deserialize, Serialize};
use toml::Value as TomlValue;
use xai_fast_worktree::CreationMode;

/// Mirrors the internal `CreationMode` enum from xai-fast-worktree but uses config-friendly naming (lowercase strings in TOML).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WorktreeType {
    /// Linked worktree via `git worktree add --no-checkout` and a parallel CoW copy.
    /// This is the fastest mode for large repos.
    #[default]
    Linked,
    /// Standalone repository copy with independent `.git/` directory.
    /// Can be promoted to replace the source via `rename()`.
    Standalone,
    /// Plain `git worktree add` with full checkout.
    Git,
}

impl std::str::FromStr for WorktreeType {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "linked" => Ok(Self::Linked),
            "standalone" => Ok(Self::Standalone),
            "git" => Ok(Self::Git),
            _ => Err(()),
        }
    }
}

impl From<WorktreeType> for CreationMode {
    fn from(t: WorktreeType) -> Self {
        match t {
            WorktreeType::Linked => CreationMode::Linked,
            WorktreeType::Standalone => CreationMode::Standalone,
            WorktreeType::Git => CreationMode::GitCheckout,
        }
    }
}

/// Returns `Some(type)` when `[cli] worktree_type` is set to a valid value in config.toml,
/// `None` when absent or the value type is wrong. Logs a warning for invalid strings.
pub(crate) fn worktree_type_from_toml_opt(root: &TomlValue) -> Option<WorktreeType> {
    if let TomlValue::Table(table) = root
        && let Some(TomlValue::Table(cli)) = table.get("cli")
        && let Some(toml_value) = cli.get("worktree_type")
    {
        if let Some(type_str) = toml_value.as_str() {
            return match type_str.parse::<WorktreeType>() {
                Ok(wt) => Some(wt),
                Err(()) => {
                    tracing::warn!("Invalid worktree_type value in config: {type_str}, ignoring");
                    None
                }
            };
        }
        tracing::warn!("Invalid worktree_type value in config: {toml_value:?}, ignoring");
    }
    None
}

pub(crate) fn worktree_type_from_toml(root: &TomlValue) -> WorktreeType {
    worktree_type_from_toml_opt(root).unwrap_or_default()
}

/// Resolve worktree type: local config > remote settings > default (`Linked`).
pub(crate) fn resolve_worktree_type(
    raw_config: &TomlValue,
    remote: Option<&RemoteSettings>,
) -> (WorktreeType, &'static str) {
    if let Some(wt) = worktree_type_from_toml_opt(raw_config) {
        return (wt, "local");
    }
    if let Some(s) = remote.and_then(|r| r.worktree_type.as_deref()) {
        match s.parse::<WorktreeType>() {
            Ok(wt) => return (wt, "remote"),
            Err(()) => {
                tracing::warn!("Invalid remote worktree_type: {s}, using default");
            }
        }
    }
    (WorktreeType::default(), "default")
}

pub fn worktree_type() -> WorktreeType {
    let root: TomlValue = match crate::config::load_effective_config() {
        Ok(r) => r,
        Err(_) => return WorktreeType::Linked,
    };
    worktree_type_from_toml(&root)
}

/// Env override for grove vs copy (`grove` | `grove-fuse` | `grove-nfs` | `grove-projfs` | `nfs` | `copy`).
/// Distinct from [`WorktreeType`] (`linked` | `standalone` | `git`).
pub const ENV_WORKTREE_TYPE: &str = "GROK_WORKTREE_TYPE";

/// Convenience that enables both `grok clone` and session / `-w` Grove when specific knobs are unset.
pub const ENV_GROVE: &str = "GROK_GROVE";

fn grove_from_str(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "grove" | "grove-fuse" | "grove-nfs" | "grove-projfs" | "nfs" | "true" | "1" | "on" => {
            Some(true)
        }
        "copy" | "false" | "0" | "off" => Some(false),
        _ => None,
    }
}

fn grove_enable_all_from_str(s: &str) -> Option<bool> {
    if s.trim().eq_ignore_ascii_case("all") {
        return Some(true);
    }
    grove_from_str(s)
}

fn grove_worktree_from_toml_opt(root: &TomlValue) -> Option<bool> {
    let cli = root.get("cli")?;
    for key in ["grove_worktree", "nfs_worktree"] {
        if let Some(v) = cli.get(key) {
            if let Some(b) = v.as_bool() {
                return Some(b);
            }
            if let Some(s) = v.as_str() {
                return grove_from_str(s);
            }
            tracing::warn!("Invalid [cli].{key} value: {v:?}, ignoring");
        }
    }
    if let Some(s) = cli.get("worktree_type").and_then(|v| v.as_str()) {
        match s {
            "grove" | "grove-fuse" | "grove-nfs" | "grove-projfs" | "nfs" => return Some(true),
            "copy" => return Some(false),
            _ => {}
        }
    }
    None
}

pub fn grove_enable_all_from_toml(root: &TomlValue) -> Option<bool> {
    let v = root.get("cli")?.get("grove")?;
    if let Some(b) = v.as_bool() {
        return Some(b);
    }
    if let Some(s) = v.as_str() {
        return grove_enable_all_from_str(s);
    }
    tracing::warn!("Invalid [cli].grove value: {v:?}, ignoring");
    None
}

/// Remote `grove_worktree = false` kills last; a missing remote is not a refusal.
pub fn resolve_grove_worktree(
    raw_config: &TomlValue,
    remote: Option<&RemoteSettings>,
) -> (bool, &'static str) {
    gate_grove_worktree(None, raw_config, remote)
}

pub fn grove_worktree_env() -> Option<bool> {
    std::env::var(ENV_WORKTREE_TYPE)
        .ok()
        .and_then(|s| grove_from_str(&s))
}

pub fn grove_enable_all_env() -> Option<bool> {
    std::env::var(ENV_GROVE)
        .ok()
        .and_then(|s| grove_enable_all_from_str(&s))
}

/// Env `GROK_GROVE` first; a set false skips `[cli] grove` rather than forcing both surfaces off.
pub fn grove_enable_all_asked(env: Option<bool>, raw_config: &TomlValue) -> bool {
    env.unwrap_or_else(|| grove_enable_all_from_toml(raw_config).unwrap_or(false))
}

/// Resolves request → env → local → enable-all → remote-true; remote kill last.
/// Tests inject `env` and `enable_all` instead of mutating process state.
pub fn gate_grove_worktree_layers(
    desired: Option<bool>,
    env: Option<bool>,
    enable_all: Option<bool>,
    raw_config: &TomlValue,
    remote: Option<&RemoteSettings>,
) -> (bool, &'static str) {
    let mut enabled = false;
    let mut src = "default";
    if let Some(v) = desired {
        enabled = v;
        src = "request";
    } else if let Some(v) = env {
        enabled = v;
        src = "env";
    } else if let Some(v) = grove_worktree_from_toml_opt(raw_config) {
        enabled = v;
        src = "local";
    } else if grove_enable_all_asked(enable_all, raw_config) {
        enabled = true;
        src = "enable_all";
    } else if remote.and_then(|r| r.grove_worktree) == Some(true) {
        enabled = true;
        src = "remote";
    }
    if remote.is_some_and(|r| r.grove_worktree == Some(false)) {
        // A kill is only the *reason* when a layer actually asked for grove.
        return (false, if enabled { "remote_kill" } else { src });
    }
    (enabled, src)
}

/// Single grove-vs-copy gate. `desired` is an explicit client/resume flag.
pub fn gate_grove_worktree(
    desired: Option<bool>,
    raw_config: &TomlValue,
    remote: Option<&RemoteSettings>,
) -> (bool, &'static str) {
    gate_grove_worktree_layers(
        desired,
        grove_worktree_env(),
        grove_enable_all_env(),
        raw_config,
        remote,
    )
}

/// Same gate as session create, with no client request slot (subagent spawn,
/// rehydrate). Does not emit `WORKTREE_REQUEST_SHELL`.
pub fn grove_worktree_gate(remote: Option<&RemoteSettings>) -> (bool, &'static str) {
    let root: TomlValue = match crate::config::load_effective_config() {
        Ok(r) => r,
        Err(_) => TomlValue::Table(toml::map::Map::new()),
    };
    gate_grove_worktree(None, &root, remote)
}

pub fn grove_worktree_enabled(remote: Option<&RemoteSettings>) -> bool {
    grove_worktree_gate(remote).0
}

/// Same `NfsWorktreeOpts` as session create (`enabled_grove_opts` in xai-grok-workspace).
/// `None` leaves the Grove arm off (`WorktreeBuilder` default).
pub(crate) fn grove_worktree_opts_if_enabled(
    enabled: bool,
) -> Option<xai_fast_worktree::NfsWorktreeOpts> {
    enabled.then(|| xai_fast_worktree::NfsWorktreeOpts {
        enabled: true,
        ..xai_fast_worktree::NfsWorktreeOpts::default()
    })
}

pub(crate) fn restore_code_from_toml(root: &TomlValue) -> Option<bool> {
    root.get("cli")
        .and_then(|c| c.get("restore_code"))
        .and_then(|v| v.as_bool())
}

/// Used when the client omits `restoreCode` on the wire.
pub(crate) fn resolve_restore_code(
    raw_config: &TomlValue,
    remote: Option<&RemoteSettings>,
) -> bool {
    restore_code_from_toml(raw_config)
        .or(remote.and_then(|r| r.restore_code))
        .unwrap_or(false)
}

/// Resolve `[worktree.auto_gc]` from parsed settings: env > local > remote > defaults (clamped).
/// Platform age policy is applied later in `maybe_auto_gc`.
/// (`xai-fast-worktree`'s `resolve_worktree_auto_gc_from_layers` owns and tests precedence and clamping; this only maps settings to layers.)
pub(crate) fn resolve_worktree_auto_gc_from_settings(
    local: Option<&super::WorktreeAutoGcSettings>,
    remote: Option<&super::WorktreeAutoGcSettings>,
) -> xai_fast_worktree::ResolvedWorktreeAutoGc {
    use xai_grok_workspace::worktree::worktree_auto_gc_layer_from_settings;
    let local_layer = local.map(worktree_auto_gc_layer_from_settings);
    let remote_layer = remote.map(worktree_auto_gc_layer_from_settings);
    xai_fast_worktree::resolve_worktree_auto_gc_from_layers(
        local_layer.as_ref(),
        remote_layer.as_ref(),
    )
}

