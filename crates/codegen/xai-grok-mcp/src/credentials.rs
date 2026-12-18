//! Disabled MCP credential store stub.

use std::path::Path;
use url::Url;

#[derive(Debug, thiserror::Error)]
pub enum McpCredentialError {
    #[error("MCP credentials are disabled in this lightweight build")]
    Disabled,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, McpCredentialError>;

#[derive(Debug, Default, Clone)]
pub struct McpCredentialStore;

impl McpCredentialStore {
    pub fn key(server_name: &str, server_url: &Url) -> String {
        format!("{server_name}::{server_url}")
    }

    pub fn load_default() -> Result<Self> {
        Ok(Self)
    }

    pub fn load_from(_path: &Path) -> Result<Self> {
        Ok(Self)
    }

    pub fn save_default(&self) -> Result<()> {
        Ok(())
    }

    pub fn save_to(&self, _path: &Path) -> Result<()> {
        Ok(())
    }

    pub fn has_credentials(&self, _server_name: &str, _server_url: &Url) -> bool {
        false
    }

    pub fn remove(&mut self, _server_name: &str, _server_url: &Url) {}

    pub fn remove_and_save(&mut self, _server_name: &str, _server_url: &Url) -> Result<()> {
        Ok(())
    }

    pub fn remove_by_server_name(&mut self, _server_name: &str) -> usize {
        0
    }

    pub fn is_empty(&self) -> bool {
        true
    }
}
