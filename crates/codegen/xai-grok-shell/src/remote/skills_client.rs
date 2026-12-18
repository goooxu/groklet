//! Disabled cloud grok.com skills client stub (pure local agent build).

#![allow(dead_code)]

use std::sync::Arc;
use serde::Deserialize;
use xai_grok_login::AuthManager;
use xai_grok_tools::implementations::skills::types::SkillInfo;

pub const CHAT_PRODUCT_META_VALUE: &str = "chat";
pub const CHAT_PRODUCT_META_KEY: &str = "product";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BundledSkill {
    #[serde(default)]
    pub index: i32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub display_name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListBundledSkillsResponse {
    #[serde(default)]
    pub skills: Vec<BundledSkill>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSkill {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub skill_md_content: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListUserSkillsResponse {
    #[serde(default)]
    pub skills: Vec<UserSkill>,
}

#[derive(Debug, Clone, Default)]
pub struct ProductSkillsCatalog {
    pub bundled: Vec<BundledSkill>,
    pub user: Vec<UserSkill>,
    pub user_list_failed: bool,
}

impl ProductSkillsCatalog {
    pub(crate) fn to_skill_infos(&self) -> Vec<SkillInfo> {
        Vec::new()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SkillsError {
    #[error("Cloud skills client is disabled in this pure-local build")]
    Disabled,
}

#[derive(Clone, Default)]
pub struct SkillsClient;

impl SkillsClient {
    pub fn new(_auth: Arc<AuthManager>) -> Self {
        Self
    }

    pub async fn list_catalog(&self, _locale: &str) -> ProductSkillsCatalog {
        ProductSkillsCatalog::default()
    }

    pub async fn try_list_catalog(&self, _locale: &str) -> Result<(ProductSkillsCatalog, bool), SkillsError> {
        Ok((ProductSkillsCatalog::default(), false))
    }
}
