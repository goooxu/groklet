//! Disabled auto-update stub (stripped non-core feature).

pub use auto_update::UpdateStatus;
pub use version::{UpdateConfig, channel_label, channel_name, write_version_cache};

pub fn enforce_version_policy_or_exit() {}

pub mod version {
    use xai_grok_env::GrokBuildEnvironment;

    pub const GH_RELEASE_REPO: &str = "";

    #[derive(Debug, Clone, Default)]
    pub struct UpdateConfig {
        pub proxy_base_url: String,
        pub auth_scope: String,
        pub deployment_key: Option<String>,
        pub alpha_test_key: Option<String>,
        pub channel: String,
        pub npm_registry: Option<String>,
    }

    impl UpdateConfig {
        pub fn from_environment(_env: &GrokBuildEnvironment) -> Self {
            Self {
                channel: "local".to_string(),
                ..Self::default()
            }
        }
    }

    pub fn channel_name() -> Option<&'static str> {
        None
    }

    pub fn channel_label() -> &'static str {
        ""
    }

    pub fn write_version_cache(_version: &str) -> anyhow::Result<()> {
        Ok(())
    }
}

pub mod auto_update {
    use anyhow::Result;
    use serde::Serialize;

    use crate::version::UpdateConfig;
    pub use xai_grok_telemetry::events::CliUpdateTrigger;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum UpdateRunMode {
        Blocking,
        NonBlocking,
    }

    #[derive(Debug, Clone, Default, Serialize)]
    pub struct UpdateStatus {
        pub current_version: String,
        pub latest_version: Option<String>,
        pub update_available: bool,
    }

    #[derive(Debug, Clone)]
    pub struct UpdateAvailable {
        pub latest_version: String,
    }

    #[derive(Debug, Default)]
    pub struct EnsureLatestOutcome {
        pub installed: Option<String>,
        pub relaunch_needed: bool,
    }

    pub struct BackgroundUpdateCheck {
        pub update: Option<UpdateAvailable>,
        pub download: Option<tokio::process::Child>,
    }

    pub async fn check_update_background(_update_config: &UpdateConfig) -> BackgroundUpdateCheck {
        BackgroundUpdateCheck {
            update: None,
            download: None,
        }
    }

    pub async fn ensure_latest_on_disk(_update_config: &UpdateConfig) -> Result<EnsureLatestOutcome> {
        Ok(EnsureLatestOutcome::default())
    }

    pub async fn run_update_if_available(
        _run_mode: UpdateRunMode,
        _force: bool,
        _trigger: CliUpdateTrigger,
        _update_config: &UpdateConfig,
    ) -> Result<()> {
        Ok(())
    }

    pub async fn apply_channel_switch(_channel: Option<&str>, _update_config: &mut UpdateConfig) {}

    pub async fn check_update_status(_update_config: &UpdateConfig) -> UpdateStatus {
        UpdateStatus {
            current_version: xai_grok_version::VERSION.to_string(),
            latest_version: None,
            update_available: false,
        }
    }

    pub fn print_update_status(status: &UpdateStatus, json: bool) -> Result<()> {
        if json {
            println!("{}", serde_json::to_string_pretty(status)?);
        } else {
            println!(
                "v{} (auto-update is disabled in this lightweight build)",
                status.current_version
            );
        }
        Ok(())
    }

    pub async fn run_update(
        _force_reinstall: bool,
        _version: Option<&str>,
        _channel_switch: Option<&str>,
        _update_config: &mut UpdateConfig,
        _trigger: CliUpdateTrigger,
    ) -> Result<Option<String>> {
        eprintln!("Auto-update is disabled in this lightweight build.");
        Ok(None)
    }
}
