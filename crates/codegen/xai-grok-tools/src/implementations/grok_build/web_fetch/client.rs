//! Disabled web_fetch client stub (WebFetch removed; htmd/scraper eliminated).

#![allow(dead_code, unused_variables)]

use std::path::Path;

use super::config::WebFetchParams;
use super::error::WebFetchError;
use crate::types::output::WebFetchOutput;

#[derive(Clone)]
pub struct WebFetchClient;

impl WebFetchClient {
    pub fn new(_params: &WebFetchParams) -> Result<Self, WebFetchError> {
        Err(WebFetchError::UnsupportedScheme {
            scheme: "disabled".to_string(),
        })
    }

    pub async fn fetch(
        &self,
        _raw_url: &str,
        _session_folder: Option<&Path>,
        _read_tool_name: Option<&str>,
        _execute_tool_name: Option<&str>,
    ) -> Result<WebFetchOutput, WebFetchError> {
        Err(WebFetchError::UnsupportedScheme {
            scheme: "disabled".to_string(),
        })
    }
}
