//! Disabled third-party plugin marketplace stub.

#![allow(dead_code, unused_variables)]

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ResolvedMarketplace {
    pub name: String,
    pub path: PathBuf,
    pub plugin_dirs: Vec<PathBuf>,
}

pub fn resolve(_git_root: &Path) -> Vec<ResolvedMarketplace> {
    Vec::new()
}

pub fn parse_enabled_disabled_plugins(_json: &serde_json::Value) -> (Vec<String>, Vec<String>) {
    (Vec::new(), Vec::new())
}

pub fn load_enabled_disabled_plugins(_path: &Path) -> (Vec<String>, Vec<String>) {
    (Vec::new(), Vec::new())
}

pub fn resolve_known_marketplaces() -> Vec<ResolvedMarketplace> {
    Vec::new()
}

pub fn resolve_known_marketplaces_in(_claude_dir: &Path) -> Vec<ResolvedMarketplace> {
    Vec::new()
}
