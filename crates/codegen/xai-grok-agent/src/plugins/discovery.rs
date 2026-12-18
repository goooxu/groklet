//! Disabled third-party plugin discovery stub.
//! Direct local `~/.grok/{skills,agents,hooks}` and `.grok/{skills,agents,hooks}` remain active.

#![allow(dead_code, unused_variables)]

use std::path::{Path, PathBuf};

use super::manifest::PluginManifest;
use super::trust::TrustStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PluginScope {
    CliOverride = 0,
    Project = 1,
    User = 2,
    ConfigPath = 3,
}

impl PluginScope {
    pub fn id_label(&self) -> &'static str {
        match self {
            Self::CliOverride => "cli",
            Self::Project => "project",
            Self::User => "user",
            Self::ConfigPath => "config",
        }
    }
}

impl From<PluginScope> for xai_grok_config::mcp_servers::McpServerScope {
    fn from(scope: PluginScope) -> xai_grok_config::mcp_servers::McpServerScope {
        use xai_grok_config::mcp_servers::McpServerScope;
        match scope {
            PluginScope::Project | PluginScope::ConfigPath => McpServerScope::Project,
            PluginScope::User | PluginScope::CliOverride => McpServerScope::User,
        }
    }
}

impl std::fmt::Display for PluginScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id_label())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginOrigin {
    CliOverride,
    ProjectGrok,
    ProjectClaude,
    UserGrok,
    UserClaude,
    ClaudeMarketplace { marketplace: String },
    ClaudeInstalled { marketplace: Option<String> },
    MarketplaceInstall {
        source_name: Option<String>,
        git_url: Option<String>,
    },
    ConfigPath,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PluginId(pub String);

impl PluginId {
    pub fn new(scope: PluginScope, _canonical_root: &Path, name: &str) -> Self {
        Self(format!("{}/00000000/{name}", scope.id_label()))
    }
}

#[derive(Debug, Clone)]
pub struct DiscoveredPlugin {
    pub manifest: PluginManifest,
    pub id: PluginId,
    pub root: PathBuf,
    pub canonical_root: PathBuf,
    pub scope: PluginScope,
    pub origin: PluginOrigin,
    pub trusted: bool,
    pub skill_dirs: Vec<PathBuf>,
    pub command_dirs: Vec<PathBuf>,
    pub agent_dirs: Vec<PathBuf>,
    pub hooks_path: Option<PathBuf>,
    pub mcp_config_path: Option<PathBuf>,
    pub lsp_config_path: Option<PathBuf>,
    pub conflict: Option<String>,
}

impl DiscoveredPlugin {
    pub fn plugin_name(&self) -> &str {
        &self.manifest.name
    }
}

#[derive(Debug, Clone, Default)]
pub struct DiscoveryConfig {
    pub cli_plugin_dirs: Vec<PathBuf>,
    pub config_paths: Vec<PathBuf>,
    pub disabled: Vec<String>,
    pub enabled: Vec<String>,
}

impl DiscoveryConfig {
    pub fn populate_plugin_lists(&mut self, _discovered: &[DiscoveredPlugin]) {}
}

pub fn project_plugin_dirs(_cwd: Option<&Path>) -> (Vec<PathBuf>, Option<PathBuf>) {
    (Vec::new(), None)
}

pub fn project_plugin_dirs_in(_chain_dirs: &[PathBuf]) -> Vec<PathBuf> {
    Vec::new()
}

pub fn discover_plugins(
    _cwd: Option<&Path>,
    _config: &DiscoveryConfig,
    _trust_store: &TrustStore,
    _project_trusted: bool,
) -> Vec<DiscoveredPlugin> {
    Vec::new()
}
