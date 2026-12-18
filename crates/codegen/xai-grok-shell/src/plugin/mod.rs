//! Disabled third-party plugin installer/updater stub (pure local agent build).

#![allow(dead_code, unused_variables)]

use std::path::Path;

pub struct InstallOutcome {
    pub repo_key: String,
    pub plugin_names: Vec<String>,
    pub warnings: Vec<String>,
    pub is_local: bool,
}

pub(crate) fn install_source_is_local(_source: &str, _cwd: &Path) -> bool {
    false
}

#[derive(Debug)]
pub enum PluginInstallError {
    Blocked { reason: String },
    RegistryLock { detail: String },
    RegistrySave { detail: String },
    Install(String),
}

impl PluginInstallError {
    pub fn category(&self) -> String {
        match self {
            Self::Blocked { .. } => "policy_blocked".to_string(),
            Self::RegistryLock { .. } => "registry_lock".to_string(),
            Self::RegistrySave { .. } => "registry_save".to_string(),
            Self::Install(_) => "disabled".to_string(),
        }
    }
}

impl std::fmt::Display for PluginInstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Blocked { reason } => write!(f, "{reason}"),
            Self::RegistryLock { detail } | Self::RegistrySave { detail } => write!(f, "{detail}"),
            Self::Install(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for PluginInstallError {}

pub fn install_plugin(_source: &str, _cwd: &Path) -> Result<InstallOutcome, PluginInstallError> {
    Err(PluginInstallError::Blocked {
        reason: "Third-party plugins are disabled in this lightweight local build.".to_string(),
    })
}

pub struct UninstallOutcome {
    pub repo_key: String,
    pub removed_plugins: Vec<String>,
}

#[derive(Debug)]
pub enum UninstallError {
    NotFound { name: String },
    NeedsConfirm {
        name: String,
        repo_key: String,
        other_plugins: Vec<String>,
        total: usize,
    },
    RegistryLock { detail: String },
    RegistrySave { detail: String },
}

impl std::fmt::Display for UninstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound { name } => write!(f, "Plugin '{name}' not found (third-party plugins disabled)"),
            Self::NeedsConfirm { name, .. } => write!(f, "Confirmation required for '{name}'"),
            Self::RegistryLock { detail } | Self::RegistrySave { detail } => write!(f, "{detail}"),
        }
    }
}

impl std::error::Error for UninstallError {}

pub fn uninstall_plugin(
    name: &str,
    _confirm: bool,
    _keep_data: bool,
) -> Result<UninstallOutcome, UninstallError> {
    Err(UninstallError::NotFound {
        name: name.to_string(),
    })
}

pub enum RepoUpdateOutcome {
    Updated {
        repo_key: String,
        old_commit: Option<String>,
        new_commit: Option<String>,
    },
    AlreadyUpToDate { repo_key: String },
    Pinned { repo_key: String, ref_name: String },
    LiveLocal { repo_key: String },
    Failed { repo_key: String, error: String },
}

#[derive(Debug)]
pub enum UpdateError {
    NotFound { name: String },
    RegistryLock { detail: String },
    RegistrySave { detail: String },
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound { name } => write!(f, "Plugin '{name}' not found"),
            Self::RegistryLock { detail } | Self::RegistrySave { detail } => write!(f, "{detail}"),
        }
    }
}

impl std::error::Error for UpdateError {}

pub fn repo_update_requires_reload(_outcome: &RepoUpdateOutcome) -> bool {
    false
}

pub fn update_plugins(_name: Option<&str>) -> Result<Vec<RepoUpdateOutcome>, UpdateError> {
    Ok(Vec::new())
}
