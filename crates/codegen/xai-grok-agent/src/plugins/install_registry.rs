//! Disabled third-party plugin install registry stub.

#![allow(dead_code, unused_variables)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug)]
pub enum InstallError {
    InstallFailed { detail: String },
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InstallFailed { detail } => f.write_str(detail),
        }
    }
}

impl std::error::Error for InstallError {}

#[derive(Debug, Clone, Default)]
pub struct MarketplaceProvenance {
    pub source_name: String,
    pub source_url: String,
    pub plugin_name: String,
}

#[derive(Debug, Clone, Default)]
pub struct InstalledRepo {
    pub path: PathBuf,
    pub plugins: BTreeMap<String, ()>,
}

pub fn acquire_file_lock(_lock_path: &Path, _timeout: Duration) -> Result<(), InstallError> {
    Err(InstallError::InstallFailed {
        detail: "Third-party plugins are disabled in this lightweight local build.".to_string(),
    })
}

#[derive(Debug, Clone, Default)]
pub struct InstallRegistry;

impl InstallRegistry {
    pub fn load() -> Self {
        Self
    }

    pub fn empty(_dir: PathBuf) -> Self {
        Self
    }

    pub fn get_repo(&self, _key: &str) -> Option<&InstalledRepo> {
        None
    }
}
