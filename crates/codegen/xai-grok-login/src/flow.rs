//! Disabled interactive OAuth/OIDC/Device-Code login flow stub (API-key-only build).

#![allow(dead_code, unused_variables)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use tokio::sync::{mpsc, oneshot};
use xai_grok_config::{Capability, Distribution};

use crate::config::GrokComConfig;
use crate::manager::AuthManager;
use crate::model::GrokAuth;

pub type StderrCallback = Box<dyn Fn(&str)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoginTransportOverride {
    #[default]
    None,
    ForceLoopback,
    ForceDevice,
    Preresolved(bool),
}

impl LoginTransportOverride {
    pub fn from_flags(force_loopback: bool, force_device: bool) -> Self {
        if force_loopback {
            Self::ForceLoopback
        } else if force_device {
            Self::ForceDevice
        } else {
            Self::None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthUrlMode {
    Loopback,
    Command,
    Device,
}

impl AuthUrlMode {
    pub fn as_wire_str(self) -> &'static str {
        match self {
            Self::Loopback => "loopback",
            Self::Command => "command",
            Self::Device => "device",
        }
    }

    pub fn is_external_provider(self) -> bool {
        matches!(self, Self::Command)
    }
}

pub struct AuthUrlInfo {
    pub url: String,
    pub mode: AuthUrlMode,
}

pub struct AuthChannels {
    pub url_tx: Option<oneshot::Sender<AuthUrlInfo>>,
    pub code_rx: mpsc::Receiver<String>,
}

pub struct LogoutResult {
    pub was_logged_in: bool,
    pub email: Option<String>,
    pub api_key_still_set: bool,
}

fn refuse_login() -> anyhow::Error {
    let msg = Distribution::current()
        .refusal(Capability::AccountLogin)
        .unwrap_or("Account login is disabled in this API-key-only lightweight build.");
    anyhow::anyhow!("{msg}")
}

pub async fn run_external_auth_provider(
    _command: &str,
    _auth_manager: &Arc<AuthManager>,
    _over_stale_credential: bool,
    _on_stderr: Option<StderrCallback>,
) -> anyhow::Result<(GrokAuth, bool)> {
    Err(refuse_login())
}

pub async fn run_auth_flow_with_stderr_bridge(
    _auth_manager: &Arc<AuthManager>,
    _grok_com_config: &GrokComConfig,
    _config_device_flow: Option<bool>,
    _channels: AuthChannels,
    _reauth: bool,
    _force_interactive: bool,
    _login_override: LoginTransportOverride,
) -> anyhow::Result<(GrokAuth, bool)> {
    Err(refuse_login())
}

#[allow(clippy::too_many_arguments)]
pub async fn run_auth_flow(
    _auth_manager: &Arc<AuthManager>,
    _grok_com_config: &GrokComConfig,
    _config_device_flow: Option<bool>,
    _reauth: bool,
    _on_stderr: Option<StderrCallback>,
    _url_tx: Option<Rc<RefCell<Option<oneshot::Sender<AuthUrlInfo>>>>>,
    _code_rx: Option<mpsc::Receiver<String>>,
    _login_override: LoginTransportOverride,
) -> anyhow::Result<(GrokAuth, bool)> {
    Err(refuse_login())
}

#[allow(clippy::too_many_arguments)]
pub async fn run_auth_flow_interactive(
    _auth_manager: &Arc<AuthManager>,
    _grok_com_config: &GrokComConfig,
    _config_device_flow: Option<bool>,
    _on_stderr: Option<StderrCallback>,
    _url_tx: Option<Rc<RefCell<Option<oneshot::Sender<AuthUrlInfo>>>>>,
    _code_rx: Option<mpsc::Receiver<String>>,
    _login_override: LoginTransportOverride,
) -> anyhow::Result<(GrokAuth, bool)> {
    Err(refuse_login())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_auth_flow_steps(
    _auth_manager: &Arc<AuthManager>,
    _grok_com_config: &GrokComConfig,
    _config_device_flow: Option<bool>,
    _reauth: bool,
    _force_interactive: bool,
    _on_stderr: Option<StderrCallback>,
    _url_tx: Option<Rc<RefCell<Option<oneshot::Sender<AuthUrlInfo>>>>>,
    _code_rx: Option<mpsc::Receiver<String>>,
    _login_override: LoginTransportOverride,
) -> anyhow::Result<(GrokAuth, bool)> {
    Err(refuse_login())
}

pub async fn try_ensure_fresh_auth(
    _grok_com_config: &GrokComConfig,
    _proxy_base_url: String,
) -> Option<GrokAuth> {
    None
}

pub async fn try_noninteractive_auth_no_mint(
    _grok_com_config: &GrokComConfig,
    _proxy_base_url: String,
) -> Option<GrokAuth> {
    None
}

pub async fn mint_session_noninteractive(_auth_manager: &Arc<AuthManager>) -> Option<GrokAuth> {
    None
}

pub fn report_signed_in(_auth: &GrokAuth) {}

pub async fn ensure_authenticated(
    _grok_com_config: &GrokComConfig,
    _config_device_flow: Option<bool>,
    _proxy_base_url: String,
    _reauth: bool,
    _message_prefix: Option<&str>,
) -> anyhow::Result<GrokAuth> {
    Err(refuse_login())
}

pub async fn ensure_authenticated_with_override(
    _grok_com_config: &GrokComConfig,
    _config_device_flow: Option<bool>,
    _proxy_base_url: String,
    _reauth: bool,
    _message_prefix: Option<&str>,
    _login_override: LoginTransportOverride,
) -> anyhow::Result<GrokAuth> {
    Err(refuse_login())
}

pub async fn ensure_authenticated_or_noninteractive(
    _grok_com_config: &GrokComConfig,
    _config_device_flow: Option<bool>,
    _proxy_base_url: String,
    has_noninteractive_auth: bool,
    _message_prefix: Option<&str>,
) -> anyhow::Result<Option<GrokAuth>> {
    if has_noninteractive_auth {
        Ok(None)
    } else {
        Err(refuse_login())
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn run_cli_login(
    _grok_com_config: GrokComConfig,
    _config_device_flow: Option<bool>,
    _proxy_base_url: String,
    _oauth: bool,
    _device_auth: bool,
    _devbox: bool,
    _configure_telemetry: impl FnOnce(&AuthManager),
) -> anyhow::Result<GrokAuth> {
    Err(refuse_login())
}

pub fn perform_logout(
    _auth_manager: &AuthManager,
    _scope: Option<&str>,
    _clear_orphan_managed_config: impl FnOnce(),
) -> std::io::Result<LogoutResult> {
    Err(std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        refuse_login().to_string(),
    ))
}
