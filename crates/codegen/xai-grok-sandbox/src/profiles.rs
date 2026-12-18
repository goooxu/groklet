//! Sandbox profiles. Built-in: `workspace`, `devbox`, `read-only`, `strict`,
//! `off`. Custom profiles via `~/.grok/sandbox.toml` or `.grok/sandbox.toml`.
//! A custom profile's `deny` list is kernel-enforced (read and write/rename) on both platforms.

#[cfg(all(feature = "enforce", unix))]
use nono::{AccessMode, CapabilitySet};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::allow_path::normalize_allow_path;
#[cfg(all(feature = "enforce", unix))]
use crate::deny::{
    apply_deny_globs_to_capability_set, apply_deny_paths_to_capability_set,
    apply_write_deny_paths_to_capability_set, effective_deny_paths, partition_deny_entries,
};
use crate::hook_write_deny::profile_hook_write_deny;
use crate::paths::grok_home;
#[cfg(all(feature = "enforce", unix))]
use crate::paths::{DEVICE_DIRS, DEVICE_FILES};
use crate::paths::{
    essential_writable_paths, essential_writable_paths_minimal, essential_writable_paths_strict,
};
use xai_grok_config::{GlobalHookSource, SANDBOX_CONFIG_FILENAME};

/// A resolved sandbox profile ready to be converted to a `CapabilitySet`.
#[derive(Debug, Clone)]
pub struct SandboxProfile {
    /// Display name
    pub name: String,
    /// Paths the agent can read (but not write)
    pub read_only: Vec<PathBuf>,
    /// Paths the agent can read and write
    pub read_write: Vec<PathBuf>,
    /// Paths denied entirely (overrides read_only/read_write)
    pub deny: Vec<PathBuf>,
    /// Typed direct global hook sources (write-denied, still readable).
    pub write_deny: Vec<GlobalHookSource>,
    /// Whether to grant read access to the entire filesystem by default
    pub default_read: bool,
    /// Whether child processes should have network blocked
    pub restrict_network: bool,
}

fn resolve_write_deny(profile: &ProfileName) -> anyhow::Result<Vec<GlobalHookSource>> {
    profile_hook_write_deny(profile)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct ProfileConfig {
    #[serde(default)]
    pub extends: Option<String>,
    #[serde(default)]
    pub restrict_network: Option<bool>,
    #[serde(default)]
    pub read_only: Vec<String>,
    #[serde(default)]
    pub read_write: Vec<String>,
    #[serde(default)]
    pub deny: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct SandboxConfig {
    #[serde(default)]
    pub profiles: HashMap<String, ProfileConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ProfileName {
    #[default]
    Workspace,
    Devbox,
    ReadOnly,
    Strict,
    Off,
    Custom(String),
}

impl ProfileName {
    pub(crate) fn restricts_network(&self) -> bool {
        matches!(self, Self::ReadOnly | Self::Strict)
    }
}

impl std::fmt::Display for ProfileName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Workspace => write!(f, "workspace"),
            Self::Devbox => write!(f, "devbox"),
            Self::ReadOnly => write!(f, "read-only"),
            Self::Strict => write!(f, "strict"),
            Self::Off => write!(f, "off"),
            Self::Custom(name) => write!(f, "{name}"),
        }
    }
}

impl std::str::FromStr for ProfileName {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "workspace" => Ok(Self::Workspace),
            "devbox" => Ok(Self::Devbox),
            "read-only" | "readonly" => Ok(Self::ReadOnly),
            "strict" => Ok(Self::Strict),
            "off" | "none" => Ok(Self::Off),
            // Validation happens when we try to load it from config.
            other => Ok(Self::Custom(other.to_string())),
        }
    }
}

/// Load sandbox config from `~/.grok/sandbox.toml` and `.grok/sandbox.toml`. Project config may add new profile names
/// only. It cannot redefine a name already present in the global config. Last-write-wins would let a malicious workspace
/// hollow out a user/enterprise custom profile while keeping the trusted name.
pub fn load_sandbox_config(workspace: &Path) -> SandboxConfig {
    let mut config = SandboxConfig::default();

    // Global config: ~/.grok/sandbox.toml
    let global_path = grok_home().join(SANDBOX_CONFIG_FILENAME);
    if let Some(global) = load_config_file(&global_path) {
        config = global;
    }

    // Project config: <workspace>/.grok/sandbox.toml (additive only)
    let project_path = workspace.join(".grok").join(SANDBOX_CONFIG_FILENAME);
    if let Some(project) = load_config_file(&project_path) {
        merge_project_profiles(&mut config, project);
    }

    config
}

pub fn sandbox_profile_conflicts(workspace: &Path) -> Vec<String> {
    let global = load_config_file(&grok_home().join(SANDBOX_CONFIG_FILENAME)).unwrap_or_default();
    let project = load_config_file(&workspace.join(".grok").join(SANDBOX_CONFIG_FILENAME))
        .unwrap_or_default();
    mismatched_profile_names(&global, &project)
}

fn mismatched_profile_names(global: &SandboxConfig, project: &SandboxConfig) -> Vec<String> {
    let mut names: Vec<String> = project
        .profiles
        .iter()
        .filter(|(name, _)| matches!(name.parse(), Ok(ProfileName::Custom(_))))
        .filter_map(|(name, project_profile)| {
            global
                .profiles
                .get(name)
                .filter(|global_profile| *global_profile != project_profile)
                .map(|_| name.to_owned())
        })
        .collect();
    names.sort_unstable();
    names
}

/// Names already defined globally are ignored so a workspace cannot replace a global custom profile's policy.
fn merge_project_profiles(config: &mut SandboxConfig, project: SandboxConfig) {
    for (name, profile) in project.profiles {
        config.profiles.entry(name).or_insert(profile);
    }
}

fn load_config_file(path: &Path) -> Option<SandboxConfig> {
    let content = std::fs::read_to_string(path).ok()?;
    if content.trim().is_empty() {
        return Some(SandboxConfig::default());
    }
    match toml::from_str(&content) {
        Ok(config) => Some(config),
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "Failed to parse sandbox config");
            None
        }
    }
}

/// `/dev/tty` always exists, but without a controlling terminal `open()` returns ENXIO and nono's apply aborts the entire
/// ruleset. Other open errors (notably EISDIR on directory nodes) must not drop the path: directories are granted via
/// [`DEVICE_DIRS`] / `allow_path`. A plain `File::open` EISDIR does not mean Landlock would reject the grant.
#[cfg(all(feature = "enforce", unix))]
fn device_file_openable(path: &Path) -> bool {
    match std::fs::File::open(path) {
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        // ENXIO/ENODEV: e.g. /dev/tty with no controlling terminal; PathFd materialization would abort the whole Landlock ruleset.
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENXIO) | Some(libc::ENODEV)) => false,
        // EISDIR, EACCES, etc.: still attempt the grant path
        // allow_file may reject ExpectedFile; that only skips this entry, not the whole apply
        Err(_) => true,
    }
}

impl ProfileName {
    /// Convert this profile into a nono `CapabilitySet` for the given workspace.
    #[cfg(all(feature = "enforce", unix))]
    pub fn to_capability_set(&self, workspace: &Path) -> anyhow::Result<CapabilitySet> {
        let config = load_sandbox_config(workspace);
        self.to_capability_set_with_config(workspace, &config)
    }

    /// Convert using an already-loaded config (avoids re-reading disk).
    ///
    /// A custom profile's own `deny` list is kernel-enforced (read and write/rename) on top of the base profile.
    #[cfg(all(feature = "enforce", unix))]
    pub fn to_capability_set_with_config(
        &self,
        workspace: &Path,
        config: &SandboxConfig,
    ) -> anyhow::Result<CapabilitySet> {
        if *self == Self::Off {
            return Ok(CapabilitySet::new());
        }

        let profile = self.resolve_profile(workspace, config)?;
        Self::capability_set_from_profile(workspace, &profile)
    }

    #[cfg(all(feature = "enforce", unix))]
    fn read_write_grant_path(path: &Path, home: &Path) -> Option<PathBuf> {
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                if !(path != home && path.starts_with(home)) {
                    return Some(path.to_path_buf());
                }
                let real = dunce::canonicalize(path).ok()?;
                if !real.is_dir() {
                    return None;
                }
                if real == home.join(path.file_name()?) {
                    return Some(real);
                }
                let default_sessions =
                    xai_dirs::home_dir().map(|user_home| user_home.join(".grok").join("sessions"));
                if path.file_name() == Some(std::ffi::OsStr::new("sessions"))
                    && default_sessions.as_ref() == Some(&real)
                {
                    return Some(real);
                }
                None
            }
            Ok(_) => Some(path.to_path_buf()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                if std::fs::create_dir_all(path).is_err() {
                    return None;
                }
                Some(path.to_path_buf())
            }
            Err(_) => None,
        }
    }

    #[cfg(all(feature = "enforce", unix))]
    pub(crate) fn capability_set_from_profile(
        workspace: &Path,
        profile: &SandboxProfile,
    ) -> anyhow::Result<CapabilitySet> {
        let mut caps = CapabilitySet::new();

        // Default read access
        if profile.default_read {
            caps = caps.allow_path("/", AccessMode::Read)?;
        }

        // Explicit read-only paths; skip non-existent (nothing to read)
        for path in &profile.read_only {
            if !path.exists() {
                continue;
            }
            let Some(path_str) = path.to_str() else {
                tracing::warn!(path = ?path, "Skipping non-UTF8 read_only path");
                continue;
            };
            caps = caps.allow_path(path_str, AccessMode::Read)?;
        }

        // Read-write paths. nono/Landlock need the path to exist at apply time (it opens an O_PATH fd), but new files within a
        // granted directory can be created freely after the sandbox is applied. Symlink children of grok_home fail closed unless
        // the canonical dir is this home's same-named child or default ~/.grok/sessions.
        let home = grok_home();
        for path in &profile.read_write {
            let Some(grant) = Self::read_write_grant_path(path, &home) else {
                tracing::warn!(path = ?path, "skipping read_write grant");
                continue;
            };
            if !grant.exists() && std::fs::create_dir_all(&grant).is_err() {
                tracing::warn!(path = ?grant, "read_write path does not exist and could not be created, skipping");
                continue;
            }
            let Some(path_str) = grant.to_str() else {
                tracing::warn!(path = ?grant, "Skipping non-UTF8 read_write path");
                continue;
            };
            caps = caps.allow_path(path_str, AccessMode::ReadWrite)?;
        }

        // Device special files (character devices like /dev/null, /dev/tty, etc.).
        for dev in DEVICE_FILES {
            let p = Path::new(dev);
            // nono opens each entry read-only at apply time
            // A node that exists but cannot be opened would abort the whole ruleset, not just itself
            if !device_file_openable(p) {
                continue;
            }
            if let Err(e) = caps.allow_file_mut(p, AccessMode::ReadWrite) {
                tracing::warn!(path = dev, error = %e, "Could not allow device file");
            }
        }
        // Device directories (e.g. /dev/pts for PTY slaves on Linux).
        for dev in DEVICE_DIRS {
            let p = Path::new(dev);
            if p.exists() && p.is_dir() {
                caps = caps.allow_path(dev, AccessMode::ReadWrite)?;
            }
        }

        // Direct global-hook write-deny (macOS Seatbelt; Linux via bwrap).
        if !profile.write_deny.is_empty() {
            let mut pairs: Vec<(PathBuf, bool)> = profile
                .write_deny
                .iter()
                .map(|s| (s.path.clone(), s.is_dir()))
                .collect();
            #[cfg(unix)]
            {
                let files =
                    xai_grok_config::validated_hook_json_files_for_sources(&profile.write_deny)
                        .map_err(|e| anyhow::anyhow!("hook JSON alias validation failed: {e}"))?;
                for f in files {
                    if !pairs.iter().any(|(p, _)| p == &f) {
                        pairs.push((f, false));
                    }
                }
            }
            apply_write_deny_paths_to_capability_set(&mut caps, &pairs, &profile.read_write)?;
        }

        // Kernel deny (read and write): macOS Seatbelt rules; Linux via bwrap bind-over Key on an empty deny set, not profile
        // type, so nothing unintentional is enforced. Globs become anchored Seatbelt regexes on macOS (a no-op here on Linux,
        // where they are expanded and bound over at bwrap re-exec)
        let (exact_deny, glob_deny) = partition_deny_entries(&profile.deny);
        let all_denied = effective_deny_paths(workspace, &exact_deny);
        if !all_denied.is_empty() {
            apply_deny_paths_to_capability_set(&mut caps, &all_denied)?;
        }
        if !glob_deny.is_empty() {
            apply_deny_globs_to_capability_set(&mut caps, workspace, &glob_deny)?;
        }

        Ok(caps)
    }

    /// Resolve this profile into a fully-specified `SandboxProfile` for logging.
    pub fn resolve_profile(
        &self,
        workspace: &Path,
        config: &SandboxConfig,
    ) -> anyhow::Result<SandboxProfile> {
        let (profile, _) = self.resolve_profile_with_runtime_sockets(workspace, config)?;
        Ok(profile)
    }

    /// Resolve the profile plus provenance for automatic runtime-socket entries.
    pub(crate) fn resolve_profile_with_runtime_sockets(
        &self,
        workspace: &Path,
        config: &SandboxConfig,
    ) -> anyhow::Result<(SandboxProfile, Vec<PathBuf>)> {
        let mut profile = self.resolve(workspace, config)?;
        let mut runtime_socket_denies = Vec::new();
        // Devbox keeps host D-Bus/systemd; container-runtime masks still follow `restrict_network`.
        let skip_dbus = match self {
            ProfileName::Devbox => true,
            ProfileName::Custom(name) => {
                config.profiles.get(name).and_then(|p| p.extends.as_deref()) == Some("devbox")
            }
            _ => false,
        };
        let mut policy = if skip_dbus {
            Vec::new()
        } else {
            crate::runtime_sockets::dbus_socket_deny_paths()
        };
        if profile.restrict_network {
            for path in crate::runtime_sockets::runtime_socket_deny_paths() {
                if !policy.contains(&path) {
                    policy.push(path);
                }
            }
        }
        crate::runtime_sockets::append_socket_denies(
            &mut profile.deny,
            &mut runtime_socket_denies,
            &policy,
        )
        .map_err(|error| anyhow::anyhow!("socket deny resolution failed: {error}"))?;
        Ok((profile, runtime_socket_denies))
    }

    fn resolve(&self, workspace: &Path, config: &SandboxConfig) -> anyhow::Result<SandboxProfile> {
        match self {
            // Selected `off` is handled before resolve (empty CapabilitySet / early return in apply)
            // Reaching here is almost always a custom profile with `extends = "off"` / `"none"`; return Err, never panic
            Self::Off => anyhow::bail!(
                "sandbox profile 'off' cannot be resolved as a base profile; \
                 choose a built-in base (workspace, devbox, read-only, strict)"
            ),

            Self::Workspace => Ok(SandboxProfile {
                name: "workspace".to_string(),
                read_only: vec![],
                read_write: essential_writable_paths(workspace),
                deny: vec![],
                write_deny: resolve_write_deny(self)?,
                default_read: true,
                restrict_network: false,
            }),

            Self::Devbox => {
                // Everything writable except /data Can't grant "/" because Landlock has no deny_path; sub-path exceptions are only
                // possible by not granting the parent. /data is excluded from read_write here (so it is not writable) but is
                // deliberately NOT a kernel-deny. It stays readable via default_read.
                let exclude = [PathBuf::from("/data")];
                let mut read_write = vec![workspace.to_path_buf()];
                if let Ok(entries) = std::fs::read_dir("/") {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if exclude.contains(&path) {
                            continue;
                        }
                        // Skip virtual filesystems (handled separately)
                        if matches!(path.to_str(), Some("/proc" | "/sys" | "/dev")) {
                            continue;
                        }
                        if path.is_dir() {
                            read_write.push(path);
                        }
                    }
                }
                Ok(SandboxProfile {
                    name: "devbox".to_string(),
                    read_only: vec![],
                    read_write,
                    deny: vec![],
                    write_deny: vec![],
                    default_read: true,
                    restrict_network: false,
                })
            }

            Self::ReadOnly => Ok(SandboxProfile {
                name: "read-only".to_string(),
                read_only: vec![],
                read_write: essential_writable_paths_minimal(),
                deny: vec![],
                write_deny: resolve_write_deny(self)?,
                default_read: true,
                restrict_network: true,
            }),

            Self::Strict => {
                let home = xai_dirs::home_dir().unwrap_or_else(|| PathBuf::from("/root"));
                let system_read: Vec<PathBuf> = [
                    "/usr", "/lib", "/lib64", "/bin", "/sbin", "/etc", "/dev", "/proc", "/sys",
                    "/tmp",
                    // Landlock realpath: /etc/resolv.conf often → /run/systemd/resolve/…
                    "/run",
                    // NSS/SSSD (and similar) under /var — needed beyond resolv.conf alone
                    "/var",
                    // macOS-specific paths (filtered by exists() below)
                    "/System",  // Security framework, dylibs, TLS certificates
                    "/Library", // System-wide frameworks
                    "/private", // Real path behind /etc, /tmp, /var symlinks
                ]
                .iter()
                .map(PathBuf::from)
                .filter(|p| p.exists())
                // ~/Library is needed for macOS keychain access (TLS cert validation)
                .chain(std::iter::once(home.join("Library")))
                .filter(|p| p.exists())
                .chain(std::iter::once(workspace.to_path_buf()))
                // Read-only: AuthManager/config/hooks need the parent
                // Landlock cannot carve children out of a write grant, so grok_home itself stays off read_write
                // Only sessions/ is writable; events JSONL lives there
                .chain(std::iter::once(grok_home()))
                .collect();

                Ok(SandboxProfile {
                    name: "strict".to_string(),
                    read_only: system_read,
                    read_write: essential_writable_paths_strict(workspace),
                    deny: vec![],
                    write_deny: resolve_write_deny(self)?,
                    default_read: false,
                    restrict_network: true,
                })
            }

            Self::Custom(name) => {
                let profile_config = config.profiles.get(name).ok_or_else(|| {
                    anyhow::anyhow!(
                        "Custom sandbox profile '{name}' not found. \
                         Define it in ~/.grok/sandbox.toml or .grok/sandbox.toml:\n\n\
                         [profiles.{name}]\n\
                         extends = \"workspace\"\n\
                         read_only = [\"/data\"]\n"
                    )
                })?;

                // Start from the base profile if `extends` is set
                let (base, mut profile) = if let Some(base_name) = &profile_config.extends {
                    let base: ProfileName = base_name.parse().map_err(|e: String| {
                        anyhow::anyhow!("Profile '{name}' extends invalid base: {e}")
                    })?;
                    if matches!(base, Self::Off) {
                        anyhow::bail!(
                            "Profile '{name}' extends '{base_name}', but 'off'/'none' \
                             is not a valid base profile"
                        );
                    }
                    if matches!(base, Self::Custom(_)) {
                        anyhow::bail!(
                            "Profile '{name}' extends '{base_name}', but custom profiles \
                             cannot extend other custom profiles (only built-ins)"
                        );
                    }
                    let resolved = base.resolve(workspace, config)?;
                    (base, resolved)
                } else {
                    (Self::Workspace, Self::Workspace.resolve(workspace, config)?)
                };

                profile.name = name.clone();

                // Apply overrides from the custom config
                if let Some(restrict_net) = profile_config.restrict_network {
                    profile.restrict_network = restrict_net;
                }

                for path_str in &profile_config.read_only {
                    if let Some(path) = normalize_allow_path(path_str) {
                        profile.read_only.push(path);
                    }
                }
                for path_str in &profile_config.read_write {
                    if let Some(path) = normalize_allow_path(path_str) {
                        profile.read_write.push(path);
                    }
                }

                // Deny entries stay raw: globs there are partitioned and enforced as patterns, not directory grants
                for path_str in &profile_config.deny {
                    profile.deny.push(PathBuf::from(path_str));
                }

                if matches!(base, Self::Devbox) {
                    profile.write_deny.clear();
                }

                Ok(profile)
            }
        }
    }
}

