#![allow(
    unused_imports,
    unused_variables,
    unused_mut,
    unreachable_code,
    dead_code
)]
//! Core workspace library: FS, VCS, permissions, tool config, and subsystem wiring.
#![deny(clippy::indexing_slicing)]
pub(crate) mod prom_stub;
pub mod activity;
pub mod capability;
pub mod channel;
pub mod config;
pub mod discovery;
pub mod envrc;
pub mod error;
pub mod export_github;
pub mod file_system;
pub mod folder_trust;
pub mod fs_notify;
pub(crate) use xai_grok_permission_rules::git_content_filters;
pub(crate) mod git_odb;
pub mod handle;
pub mod hook_inputs;
pub mod host_kind;
pub mod hub;
pub mod hub_auth;
pub mod hub_channel;
pub mod hub_ids;
pub mod hub_server;
pub mod image_capabilities;
pub mod mcp;
pub(crate) mod mcp_claim;
pub(crate) mod path_virtualization;
pub mod permission;
pub mod plugins;
pub use xai_grok_permission_rules::project_config;
pub mod publish;
pub mod recovery;
mod restore_fetch;
pub mod scheduler_liveness;
pub use restore_fetch::{EnsureCommitsOutcome, ensure_commits_reachable};
pub use session::git::git_object_exists;
pub(crate) mod bind_env;
pub mod rpc_envelope;
pub mod sandbox;
pub mod sandbox_mode;
pub mod session;
pub mod status_config;
pub(crate) mod telemetry;
pub use status_config::{ProactiveRefreshConfig, StatusConfig};
pub mod trust;
pub(crate) mod upload;
pub mod util;
pub mod workspace_ops;
pub mod worktree;
pub use capability::CapabilityMode;
pub use channel::{TransportCallResult, TransportContext, TransportError, TransportNotification};
pub use config::{
    AgentSessionConfig, BindMcpConfig, DEFAULT_EVENT_BUFFER_CAPACITY, HookSourceConfig,
    IsolationMode, MemoryConfig, SessionContextFactory, SessionTerminalBackend, WorkspaceConfig,
};
pub use error::{WorkspaceError, WorkspaceResult};
pub use file_system::*;
pub use handle::{
    DrainOutcome, DrainReason, LocalWorkspaceConnectOptions, WorkspaceHandle,
    connect_local_workspace, resolve_workspace_home, termination_grace_from_env,
};
pub use host_kind::WorkspaceHostKind;
pub use hub::HubConfig;
pub use path_virtualization::{
    ARTIFACTS_ALIAS, BindLifecycleCtx, BindMountError, BindMountHook, PathVirtualization,
    VISIBLE_ROOT,
};
pub use permission::*;
pub use session::{McpServerOutcome, WorkspaceSession, WorkspaceShared};
pub use session::{file_state, git, jj};
pub use upload::environment::{WorkspaceEnvironment, WorkspaceIdentity};
pub use workspace_ops::{WorkspaceOp, WorkspaceOps};
pub use xai_grok_workspace_client::WorkspaceClient;
pub use xai_grok_workspace_types::WorkspaceEvent;
pub use xai_hunk_tracker::HunkTrackerHandle;
/// Zero-init every workspace metric family so idle panels render a `0` baseline instead of "No data".
/// Idempotent; call once at workspace-server startup.
pub fn init_metrics() {
    handle::init_metrics();
    recovery::init_metrics();
    session::swap_policy::init_metrics();
    upload::init_metrics();
    permission::init_metrics();
    sandbox::metrics::init_metrics();
    hub_server::init_metrics();
    hub_auth::init_metrics();
}
