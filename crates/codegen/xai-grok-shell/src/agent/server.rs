//! Disabled remote WebSocket agent server stub (pure local agent build).

use std::net::SocketAddr;
use crate::agent::config::Config as AgentConfig;

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub bind_addr: SocketAddr,
    pub secret: String,
}

pub async fn run_agent_server(
    _config: ServerConfig,
    _agent_config: AgentConfig,
) -> anyhow::Result<()> {
    anyhow::bail!("Remote WebSocket agent server (`grok agent serve`) is disabled in this pure-local build")
}
