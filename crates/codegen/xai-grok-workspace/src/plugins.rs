//! Disabled session plugin config stub (third-party plugins removed).

#![allow(dead_code, unused_variables)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use xai_grok_agent::plugins::discovery::DiscoveryConfig;
use xai_grok_agent::plugins::{PluginRegistry, SharedPluginRegistryHandle};
use xai_grok_hooks::discovery::ClaudeImport;
use xai_grok_hooks::trust::Trust;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PluginsConfig {
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub disabled: Vec<String>,
    #[serde(default)]
    pub enabled: Vec<String>,
    #[serde(skip)]
    pub cli_plugin_dirs: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy)]
pub struct PluginConfigInputs<'a> {
    pub effective_config: Option<&'a toml::Value>,
    pub home: Option<&'a Path>,
    pub grok_home: Option<&'a Path>,
    pub cwd: &'a Path,
    pub trust: Trust,
    pub claude_import: ClaudeImport,
}

pub fn resolve_effective_plugins_config(_inputs: PluginConfigInputs<'_>) -> DiscoveryConfig {
    DiscoveryConfig::default()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionPluginDirs {
    dirs: Vec<PathBuf>,
}

impl SessionPluginDirs {
    pub fn parse(_entries: &[serde_json::Value]) -> Self {
        Self::default()
    }

    pub fn as_paths(&self) -> &[PathBuf] {
        &self.dirs
    }
}

pub fn session_plugin_registry(
    _handle: &SharedPluginRegistryHandle,
    _plugin_dirs: &SessionPluginDirs,
    _inputs: PluginConfigInputs<'_>,
) -> Option<Arc<PluginRegistry>> {
    None
}
