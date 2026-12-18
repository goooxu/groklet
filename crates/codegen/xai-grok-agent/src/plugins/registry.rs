//! Disabled third-party plugin registry stub (always empty).

#![allow(dead_code, unused_variables)]

use std::path::PathBuf;
use std::sync::Arc;

use super::discovery::{DiscoveredPlugin, DiscoveryConfig, PluginId, PluginOrigin, PluginScope};

#[derive(Debug, Clone)]
pub struct LoadedPlugin {
    pub name: String,
    pub id: PluginId,
    pub root: PathBuf,
    pub canonical_root: PathBuf,
    pub scope: PluginScope,
    pub origin: PluginOrigin,
    pub trusted: bool,
    pub enabled: bool,
    pub version: Option<String>,
    pub description: Option<String>,
    pub skill_dirs: Vec<PathBuf>,
    pub command_dirs: Vec<PathBuf>,
    pub agent_dirs: Vec<PathBuf>,
    pub hooks_path: Option<PathBuf>,
    pub mcp_config_path: Option<PathBuf>,
    pub lsp_config_path: Option<PathBuf>,
    pub skill_count: usize,
    pub agent_count: usize,
    pub skill_names: Vec<String>,
    pub agent_names: Vec<String>,
    pub has_hooks: bool,
    pub hook_count: usize,
    pub has_inline_hooks_only: bool,
    pub mcp_server_count: usize,
    pub has_inline_mcp_only: bool,
    pub lsp_server_count: usize,
    pub has_inline_lsp_only: bool,
    pub inline_hooks: Option<serde_json::Value>,
    pub hook_specs: Vec<xai_grok_hooks::config::HookSpec>,
    pub inline_mcp_servers: Option<serde_json::Value>,
    pub inline_lsp_servers: Option<serde_json::Value>,
    pub conflict: Option<String>,
}

impl LoadedPlugin {
    pub fn data_dir(&self) -> PathBuf {
        xai_grok_config::grok_home()
            .join("plugin-data")
            .join(&self.name)
    }

    pub fn root_str(&self) -> String {
        self.root.display().to_string()
    }

    pub fn data_dir_str(&self) -> String {
        self.data_dir().display().to_string()
    }
}

#[derive(Debug, Clone, Default)]
pub struct PluginRegistry {
    plugins: Vec<LoadedPlugin>,
    session_plugin_dirs: Vec<PathBuf>,
}

impl PluginRegistry {
    pub fn from_discovered(
        _discovered: Vec<DiscoveredPlugin>,
        _disabled: &[String],
        _enabled: &[String],
    ) -> Self {
        Self::empty()
    }

    pub fn empty() -> Self {
        Self::default()
    }

    pub fn with_session_plugin_dirs(self, _dirs: Vec<PathBuf>) -> Self {
        self
    }

    pub fn session_plugin_dirs(&self) -> &[PathBuf] {
        &self.session_plugin_dirs
    }

    pub fn get(&self, _name: &str) -> Option<&LoadedPlugin> {
        None
    }

    pub fn list(&self) -> Vec<&LoadedPlugin> {
        Vec::new()
    }

    pub fn active_plugins(&self) -> Vec<&LoadedPlugin> {
        Vec::new()
    }

    pub fn enabled_plugins(&self) -> Vec<&LoadedPlugin> {
        Vec::new()
    }

    pub fn mcp_server_owner(&self, _server_name: &str) -> Option<&str> {
        None
    }

    pub fn len(&self) -> usize {
        0
    }

    pub fn is_empty(&self) -> bool {
        true
    }
}

#[derive(Debug, Clone, Default)]
pub struct SharedPluginRegistryHandle;

impl SharedPluginRegistryHandle {
    pub fn new(_registry: Option<PluginRegistry>, _cli_plugin_dirs: Vec<PathBuf>) -> Self {
        Self
    }

    pub fn snapshot(&self) -> Option<Arc<PluginRegistry>> {
        None
    }

    pub fn build_for_cwd(
        &self,
        _cwd: &std::path::Path,
        _disk_config: &DiscoveryConfig,
        _session_plugin_dirs: &[PathBuf],
        _project_trusted: bool,
    ) -> Option<Arc<PluginRegistry>> {
        None
    }

    pub fn publish(&self, _registry: Option<Arc<PluginRegistry>>) {}

    pub fn refresh_and_build_for_cwd(
        &self,
        _cwd: &std::path::Path,
        _disk_config: &DiscoveryConfig,
        _session_plugin_dirs: &[PathBuf],
        _project_trusted: bool,
    ) -> Option<Arc<PluginRegistry>> {
        None
    }

    pub fn reload(
        &self,
        _cwd: Option<&std::path::Path>,
        _disk_config: &DiscoveryConfig,
        _project_trusted: bool,
        _force: bool,
    ) -> usize {
        0
    }
}

pub fn skill_md_paths(_skill_dirs: &[PathBuf]) -> Vec<PathBuf> {
    Vec::new()
}
