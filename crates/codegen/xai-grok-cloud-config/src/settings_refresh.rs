//! Disabled mid-session cloud settings refresh stub.

use std::future::Future;
use std::time::Duration;
use xai_grok_login::GrokAuth;

#[derive(Debug, Default)]
pub struct SettingsRefresh;

impl SettingsRefresh {
    pub fn new(_ttl: Duration) -> Self {
        Self
    }

    pub async fn refresh<F, Fut>(
        &self,
        _auth: &GrokAuth,
        _leader: F,
    ) -> Option<crate::SettingsFetch>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = crate::SettingsFetch>,
    {
        None
    }
}
