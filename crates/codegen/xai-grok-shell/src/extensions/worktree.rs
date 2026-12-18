//! Handler for x.ai/git/worktree/* extension methods.

use agent_client_protocol as acp;
use xai_acp_lib::AcpAgentGatewaySender as GatewaySender;

use crate::extensions::agent_runtime::AgentRuntime;
use crate::extensions::worktree_seed;
use crate::session::ExtMethodResult;
use crate::session::persistence::LocalSessionResolutionKind;
use crate::session::worktree::{
    ApplyWorktreeRequest, CreateWorktreeFromWorktreeRequest, CreateWorktreeRequest,
    CreateWorktreeResponse, RehydrateSessionRequest, RemoveWorktreeRequest,
    ResumeSessionInWorktreeRequest, WorktreeNotificationSender, WorktreeStatus, WorktreeType,
    create_jj_workspace, create_worktree_async, create_worktree_from_worktree_async,
    rehydrate_session_in_worktree, resolve_session_repo_wide, resume_session_in_worktree,
};
use xai_grok_telemetry::instrument_task;
use xai_grok_telemetry::region::Parent;
use xai_grok_telemetry::session_ctx::spawn_local_in_session_ctx;

type ExtResult = Result<acp::ExtResponse, acp::Error>;

pub(super) const WORKTREE_EXT_LOG: &str = "xai_worktree";

/// Wrapper to send worktree progress notifications via gateway.
#[derive(Clone)]
struct GatewayWorktreeNotifier {
    gateway: GatewaySender,
}

#[async_trait::async_trait]
impl WorktreeNotificationSender for GatewayWorktreeNotifier {
    async fn send_worktree_status(&self, progress: WorktreeStatus) {
        let params = match serde_json::value::to_raw_value(&progress) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("Failed to serialize worktree progress: {}", e);
                return;
            }
        };
        let notification = acp::ExtNotification::new("x.ai/git/worktree/status", params.into());
        if let Err(e) = self.gateway.send(notification).await {
            tracing::warn!("Failed to send worktree progress notification: {}", e);
        }
    }
}

fn to_response<T: serde::Serialize>(result: anyhow::Result<T>) -> ExtResult {
    ExtMethodResult::from_result(result)
        .to_ext_response()
        .map_err(|e| acp::Error::internal_error().data(e.to_string()))
}

/// `resolved_source_git_root` is `serde(skip)`; copy it in-process from Creating.
fn extract_creating(resp: &CreateWorktreeResponse) -> Option<(String, Option<String>)> {
    if let CreateWorktreeResponse::Creating {
        worktree_path,
        source_git_root,
        ..
    } = resp
    {
        Some((worktree_path.clone(), source_git_root.clone()))
    } else {
        None
    }
}

// ── ACP request types for worktree management ──────────────────────────────────────────────────

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListWorktreeRequest {
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub r#type: Vec<String>,
    #[serde(default)]
    pub include_all: bool,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShowWorktreeRequest {
    pub id_or_path: String,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GcWorktreeRequest {
    #[serde(default)]
    pub dry_run: bool,
    /// Duration string like "7d", "24h", "30m", "60s".
    #[serde(default)]
    pub max_age: Option<String>,
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeDbPathResponse {
    pub path: String,
}

/// `create_from_worktree_sync` response plus the optional branch step.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SeededForkResponse {
    #[serde(flatten)]
    pub created: xai_grok_workspace::worktree::CreateWorktreeFromWorktreeResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<worktree_seed::BranchOutcome>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResolveLocalForWorktreeResumeRequest {
    pub session_id: String,
    pub cwd: String,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResolveLocalForWorktreeResumeResponse {
    pub found: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution_kind: Option<LocalSessionResolutionKind>,
}
fn parse_duration(s: &str) -> Result<i64, acp::Error> {
    let s = s.trim();
    let (num, mult) = if let Some(n) = s.strip_suffix('d') {
        (n, 86400i64)
    } else if let Some(n) = s.strip_suffix('h') {
        (n, 3600)
    } else if let Some(n) = s.strip_suffix('m') {
        (n, 60)
    } else if let Some(n) = s.strip_suffix('s') {
        (n, 1)
    } else {
        return Err(acp::Error::invalid_params().data(format!(
            "invalid duration: {s} (expected e.g. 7d, 24h, 30m, 60s)"
        )));
    };
    num.parse::<i64>()
        .map(|v| v * mult)
        .map_err(|_| acp::Error::invalid_params().data(format!("invalid number in duration: {s}")))
}

fn log_effective_worktree_type(
    method: &str,
    request_worktree_type: Option<WorktreeType>,
    agent_default_worktree_type: crate::util::config::WorktreeType,
    effective_worktree_type: WorktreeType,
) {
    tracing::info!(
        target: WORKTREE_EXT_LOG,
        method,
        request_worktree_type = ?request_worktree_type,
        agent_default_worktree_type = ?agent_default_worktree_type,
        effective_worktree_type = ?effective_worktree_type,
        "WORKTREE_REQUEST_SHELL: resolved effective worktree type"
    );
}
#[tracing::instrument(name = "ext.worktree", skip_all, fields(method = %args.method))]
pub async fn handle(
    _agent: &dyn AgentRuntime,
    _ops: &xai_grok_workspace::WorkspaceOps,
    args: &acp::ExtRequest,
) -> ExtResult {
    let _ = args;
    Err(acp::Error::invalid_params().data(
        "Git worktree management is disabled in this lightweight local build.",
    ))
}
