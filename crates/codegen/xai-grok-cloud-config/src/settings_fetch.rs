//! Disabled remote settings fetch stub (cloud config stripped).

use xai_grok_config::RemoteSettings;
use xai_grok_login::GrokAuth;

#[derive(Debug, Clone)]
#[must_use]
pub enum SettingsFetch {
    Fetched(Box<RemoteSettings>),
    Rejected,
    Retry,
}

impl SettingsFetch {
    pub fn into_option(self) -> Option<RemoteSettings> {
        match self {
            SettingsFetch::Fetched(s) => Some(*s),
            SettingsFetch::Rejected | SettingsFetch::Retry => None,
        }
    }
}

pub fn fetch_settings_blocking(
    _cli_chat_proxy_base_url: &str,
    _auth: &GrokAuth,
    _alpha_test_key: Option<&str>,
) -> SettingsFetch {
    SettingsFetch::Retry
}
