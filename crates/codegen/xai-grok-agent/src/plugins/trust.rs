//! Disabled third-party plugin trust store stub.

#![allow(dead_code, unused_variables)]

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct TrustStore;

#[derive(Debug)]
pub enum TrustError {
    Io(std::io::Error),
    Disabled,
}

impl std::fmt::Display for TrustError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::Disabled => write!(f, "Third-party plugins are disabled"),
        }
    }
}

impl std::error::Error for TrustError {}

impl TrustStore {
    pub fn load() -> Self {
        Self
    }

    pub fn load_from(_file_path: PathBuf) -> Self {
        Self
    }

    pub fn is_trusted(&self, _plugin_root: &Path) -> bool {
        false
    }

    pub fn grant_trust(&mut self, _plugin_root: &Path) -> Result<(), TrustError> {
        Err(TrustError::Disabled)
    }

    pub fn revoke_trust(&mut self, _plugin_root: &Path) -> Result<(), TrustError> {
        Err(TrustError::Disabled)
    }

    pub fn is_config_path_auto_trusted(_plugin_root: &Path) -> bool {
        false
    }
}
