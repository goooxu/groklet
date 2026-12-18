//! Disabled settings cache stub (cloud settings stripped).

use std::path::Path;
use xai_grok_config::RemoteSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsCacheMode {
    #[default]
    Bypass,
    ReadWrite,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsCacheAccount {
    pub origin: String,
    pub identity: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsCacheScope {
    pub account: SettingsCacheAccount,
    pub client: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Freshness {
    Fresh,
    Stale,
}

#[derive(Debug, Clone, Default)]
pub struct SettingsCacheManager;

impl SettingsCacheManager {
    pub fn new(_dir: &Path, _mode: SettingsCacheMode) -> Self {
        Self
    }

    pub fn load_for_any_client(
        &self,
        _resolve_account: impl Fn(&RemoteSettings) -> Option<SettingsCacheAccount>,
    ) -> Option<(RemoteSettings, Freshness)> {
        None
    }
}
