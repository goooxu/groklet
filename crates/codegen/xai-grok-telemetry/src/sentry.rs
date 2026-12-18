//! Disabled Sentry stub (remote crash reporting stripped).

#[derive(Debug, Clone)]
pub struct Config {
    pub client: &'static str,
    pub client_version: &'static str,
    pub release: &'static str,
    pub disabled: bool,
}

#[derive(Debug, Default)]
pub struct ClientInitGuard;

pub fn init(_config: Config) -> ClientInitGuard {
    ClientInitGuard
}

pub fn flush_on_shutdown() {}
