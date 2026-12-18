//! Disabled workspace MCP bridge stub (`xai-computer-hub-mcp-adapter` removed).

#![allow(dead_code, unused_variables)]

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use xai_computer_hub_sdk::{ClientError, ToolServer, ToolServerHandler};
use xai_grok_session_events::EventWriter;
use xai_tool_protocol::{SessionId, ToolId};

use crate::config::BindMcpConfig;
use crate::error::WorkspaceResult;
use crate::session::WorkspaceSession;

pub(crate) trait HubToolRegistry: Send + Sync {
    fn register_tool_dynamic(
        &self,
        handler: Arc<dyn ToolServerHandler>,
        sessions: Vec<SessionId>,
        life: u64,
    ) -> impl Future<Output = Result<(), ClientError>> + Send;

    fn unregister_tool_dynamic(
        &self,
        tool_id: &ToolId,
        session_id: &SessionId,
        life: u64,
    ) -> impl Future<Output = Result<(), ClientError>> + Send;
}

impl HubToolRegistry for ToolServer {
    async fn register_tool_dynamic(
        &self,
        _handler: Arc<dyn ToolServerHandler>,
        _sessions: Vec<SessionId>,
        _life: u64,
    ) -> Result<(), ClientError> {
        Ok(())
    }

    async fn unregister_tool_dynamic(
        &self,
        _tool_id: &ToolId,
        _session_id: &SessionId,
        _life: u64,
    ) -> Result<(), ClientError> {
        Ok(())
    }
}

#[async_trait::async_trait]
pub trait McpCallGate: Send + Sync {
    async fn authorize(
        &self,
        server_name: &str,
        tool_name: &str,
        arguments: &Value,
    ) -> Result<(), String>;
}

pub type McpCallGates = HashMap<String, Arc<dyn McpCallGate>>;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpStartResult {
    pub started: Vec<String>,
    pub failed: Vec<McpStartFailure>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpStartFailure {
    pub name: String,
    pub error: String,
}

pub(crate) struct StartedMcpServer {
    pub(crate) name: String,
    pub(crate) bridge: (),
}

pub(crate) struct StartedMcp {
    pub(crate) servers: Vec<StartedMcpServer>,
    pub(crate) failed: Vec<McpStartFailure>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Restart {
    OnReconfigured,
    OnNextBind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionMcpDelta {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub failed: Vec<McpStartFailure>,
}

impl SessionMcpDelta {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.failed.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpReclaim {
    Always,
    IfChanged,
}

pub(crate) fn dedupe_servers_last_wins(_servers: &mut Vec<agent_client_protocol::McpServer>) {}

pub(crate) fn cap_servers(_servers: &mut Vec<agent_client_protocol::McpServer>) {}

pub(crate) async fn stop_servers(
    _session: &WorkspaceSession,
    _sid: &SessionId,
    _tool_server: Option<&impl HubToolRegistry>,
    _names: &[String],
    _restart: Restart,
) -> Vec<String> {
    Vec::new()
}

pub(crate) async fn connect_servers(
    _session: &WorkspaceSession,
    _session_id: &str,
    _configs: Vec<agent_client_protocol::McpServer>,
    _timeout: Duration,
    _skip: &HashSet<String>,
    _event_writer: EventWriter,
) -> WorkspaceResult<(StartedMcp, u64)> {
    Ok((
        StartedMcp {
            servers: Vec::new(),
            failed: Vec::new(),
        },
        0,
    ))
}

pub(crate) async fn install_and_advertise_qualified(
    _session: &WorkspaceSession,
    _sid: &SessionId,
    _tool_server: &impl HubToolRegistry,
    _servers: Vec<StartedMcpServer>,
    _life: u64,
) -> WorkspaceResult<()> {
    Ok(())
}

pub(crate) async fn converge_session(
    _session: &WorkspaceSession,
    _session_id: &str,
    _config: &BindMcpConfig,
    _tool_server: &impl HubToolRegistry,
    _reclaim: McpReclaim,
    _event_writer: EventWriter,
) -> WorkspaceResult<SessionMcpDelta> {
    Ok(SessionMcpDelta::default())
}
