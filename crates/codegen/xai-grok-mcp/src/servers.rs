//! Disabled MCP server integration stub (rmcp, reqwest 0.13, and OAuth stripped).

use std::collections::HashMap;
use std::sync::Arc;

use agent_client_protocol as acp;
use tokio::sync::{Mutex, Notify};

use crate::rmcp::{
    model::{CallToolRequestParams, PaginatedRequestParams},
    service::{RunningService, ServiceError},
};
use crate::oauth_config::McpOAuthConfig;
pub use crate::generation::{Generation, Replacement, Superseded};
pub use crate::shared_mcp_state::SharedMcpState;
pub use crate::tool_name::{
    MCP_QUALIFIED_NAME_MAX_CHARS, McpToolAdmissionError, PROVIDER_TOOL_NAME_MAX_CHARS,
    parse_mcp_qualified_name, parse_mcp_tool_name, qualify_mcp_tool_name, validate_tool_name,
};
pub use xai_grok_workspace_types::MCP_TOOL_NAME_DELIMITER;

use xai_grok_tools::types::{
    output::ToolOutput,
    tool::{ToolKind, ToolNamespace},
    tool_metadata::ToolMetadata,
};
use xai_grok_tools::util::ProcessScope;

pub const GROK_AGENT_ID_HEADER: &str = "X-Grok-Agent-ID";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum McpOauthDiscovery {
    #[default]
    Disk,
    Network,
}

pub const MAX_MCP_ICONS_PER_ENTITY: usize = 8;

/// Max bytes for a single icon `src` (including data URIs) at ingest.
pub const MAX_MCP_ICON_SRC_BYTES: usize = 64 * 1024;

/// Max bytes for a single icon `mime_type` string at ingest.
pub const MAX_MCP_ICON_MIME_TYPE_BYTES: usize = 128;

/// Max size tokens kept per icon (`48x48`, `any`, …) at ingest.
pub const MAX_MCP_ICON_SIZES: usize = 8;

/// Max bytes for a single size token at ingest.
pub const MAX_MCP_ICON_SIZE_TOKEN_BYTES: usize = 32;

/// Wire theme for MCP protocol icons.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum McpIconTheme {
    Light,
    Dark,
    #[serde(other)]
    Unknown,
}

/// ACP-facing MCP protocol icon (SEP-973), mirrored from rmcp so clients never depend on the quarantined SDK types.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpIcon {
    pub src: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sizes: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<McpIconTheme>,
}

impl McpIcon {
    /// Convert an rmcp icon with ingest rules: trim `src`, allow only `https://` and `data:image/…`, drop empty/oversized values.
    pub fn from_rmcp(icon: crate::rmcp::model::Icon) -> Option<Self> {
        let src = icon.src.trim();
        if src.is_empty() || src.len() > MAX_MCP_ICON_SRC_BYTES {
            return None;
        }
        if !is_allowed_mcp_icon_src(src) {
            return None;
        }
        let theme = match icon.theme {
            Some(crate::rmcp::model::IconTheme::Light) => Some(McpIconTheme::Light),
            Some(crate::rmcp::model::IconTheme::Dark) => Some(McpIconTheme::Dark),
            _ => None,
        };
        let mime_type = icon.mime_type.and_then(|mime| {
            let mime = mime.trim();
            if mime.is_empty() || mime.len() > MAX_MCP_ICON_MIME_TYPE_BYTES {
                None
            } else {
                Some(mime.to_owned())
            }
        });
        let sizes = icon.sizes.map(|sizes| {
            sizes
                .into_iter()
                .filter_map(|size| {
                    let size = size.trim();
                    if size.is_empty() || size.len() > MAX_MCP_ICON_SIZE_TOKEN_BYTES {
                        None
                    } else {
                        Some(size.to_owned())
                    }
                })
                .take(MAX_MCP_ICON_SIZES)
                .collect::<Vec<_>>()
        });
        let sizes = sizes.filter(|sizes| !sizes.is_empty());
        Some(Self {
            src: src.to_owned(),
            mime_type,
            sizes,
            theme,
        })
    }

    pub fn from_rmcp_list(icons: Option<Vec<crate::rmcp::model::Icon>>) -> Vec<Self> {
        icons
            .unwrap_or_default()
            .into_iter()
            .filter_map(Self::from_rmcp)
            .take(MAX_MCP_ICONS_PER_ENTITY)
            .collect()
    }
}

fn is_allowed_mcp_icon_src(src: &str) -> bool {
    src.starts_with("data:image/") || src.starts_with("https://")
}

/// Sanitize an MCP server or tool name into a single safe path segment (e.g. `"user-Hugging Face"` becomes `user-Hugging_Face`).
/// Shared so the per-server folder advertised in the prompt matches the tool files on disk.
pub fn sanitize_descriptor_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push('_');
    }
    out
}

/// Result of a diff-based MCP config update.
#[derive(Debug)]
pub struct McpConfigDiff {
    /// Server names that are new or had their config changed.
    pub added: Vec<McpServerName>,
    /// Server names that were removed or had their config changed (old instance torn down).
    pub removed: Vec<McpServerName>,
    /// Server names whose config is identical, so their clients stay alive.
    pub retained: Vec<McpServerName>,
}

/// A server-set change together with the claim for the pass that covers it, taken in one critical section.
#[must_use = "dropping the change releases the successor pass's claim"]
pub struct McpConfigChange {
    pub diff: McpConfigDiff,
    pub claim: InitClaimGuard,
}

/// MCP server name used as the key in client/tool maps (e.g. `"github"`, `"grok_com_linear"`).
pub type McpServerName = String;

/// Unqualified MCP tool name (e.g. `"create_issue"`, without the `server__` prefix).
type ToolName = String;

/// Init state. `Starting` precedes `finish_init`, which fires early so the session is not blocked on MCP; `Finished`
/// may still have handshakes draining; `Complete` is set by the pass once its last publication has landed.
#[derive(Debug, Default)]
pub enum InitProgress {
    #[default]
    NotStarted,
    Starting {
        /// Set once `mark_handshaking` has seeded the set.
        seeded: bool,
        handshaking: std::collections::HashSet<McpServerName>,
    },
    Finished {
        handshaking: std::collections::HashSet<McpServerName>,
    },
    Complete,
}

impl InitProgress {
    pub fn is_complete(&self) -> bool {
        matches!(self, Self::Complete)
    }

    /// Init work is outstanding, including the pass's final publication.
    pub fn is_in_progress(&self) -> bool {
        matches!(self, Self::Starting { .. } | Self::Finished { .. })
    }

    /// True iff `finish_init` has fired, regardless of whether background handshakes are still draining.
    /// Used for diagnostic logging that tells the pre-finish window apart from finished with handshakes still draining.
    pub fn has_finished_init(&self) -> bool {
        matches!(self, Self::Finished { .. } | Self::Complete)
    }

    /// True iff the named server is currently handshaking.
    pub fn is_server_handshaking(&self, name: &str) -> bool {
        match self {
            Self::Starting { handshaking, .. } | Self::Finished { handshaking } => {
                handshaking.contains(name)
            }
            Self::NotStarted | Self::Complete => false,
        }
    }

    /// Iterate over server names whose background handshake is still in flight.
    /// Empty when [`Self::NotStarted`] or fully complete.
    pub fn handshaking_servers(&self) -> impl Iterator<Item = &McpServerName> {
        match self {
            Self::Starting { handshaking, .. } | Self::Finished { handshaking } => {
                Some(handshaking.iter())
            }
            Self::NotStarted | Self::Complete => None,
        }
        .into_iter()
        .flatten()
    }

    /// Number of in-flight per-server handshakes.
    pub fn handshaking_count(&self) -> usize {
        match self {
            Self::Starting { handshaking, .. } | Self::Finished { handshaking } => {
                handshaking.len()
            }
            Self::NotStarted | Self::Complete => 0,
        }
    }

    /// Transition `Starting` to `Finished`, preserving the handshaking set.
    /// No-op if already `Finished`; warns and stays put if called from `NotStarted`, which would be a caller bug.
    pub fn finish(&mut self) {
        match self {
            Self::Starting { handshaking, .. } => {
                // Move only the inner set, leaving the outer `&mut self` ready to be reassigned
                // `mem::take(self)` would force a `NotStarted` placeholder and a redundant put-back in the already-Finished arm below
                let handshaking = std::mem::take(handshaking);
                *self = Self::Finished { handshaking };
            }
            // Idempotent: already past the finish boundary
            // Per-server handshakes continue draining via `mark_handshake_complete`
            Self::Finished { .. } | Self::Complete => {}
            Self::NotStarted => {
                tracing::warn!(
                    "InitProgress::finish called from NotStarted; staying in NotStarted"
                );
            }
        }
    }

    pub fn complete(&mut self) {
        *self = Self::Complete;
    }

    /// Transition any state to `NotStarted`, clearing all per-server progress.
    /// Used on generation mismatch (config change racing active init) and on full reset.
    pub fn cancel(&mut self) {
        *self = Self::NotStarted;
    }

    /// Add names to the handshaking set; only meaningful in `Starting` or `Finished`.
    /// Warns if called from `NotStarted`: a handshake starting without `try_start_init` is a caller bug.
    pub fn mark_handshaking(&mut self, names: impl IntoIterator<Item = McpServerName>) {
        match self {
            Self::Starting {
                seeded,
                handshaking,
            } => {
                *seeded = true;
                handshaking.extend(names);
            }
            Self::Finished { handshaking } => {
                handshaking.extend(names);
            }
            Self::NotStarted | Self::Complete => {
                tracing::warn!("InitProgress::mark_handshaking called outside a pass; ignoring");
            }
        }
    }

    /// Remove a server from the handshaking set (on success or failure of its handshake).
    /// No-op if not present or if `NotStarted`.
    pub fn mark_handshake_complete(&mut self, name: &str) {
        match self {
            Self::Starting { handshaking, .. } | Self::Finished { handshaking } => {
                handshaking.remove(name);
            }
            Self::NotStarted | Self::Complete => {}
        }
    }
}

/// One in-process SDK MCP server registration: its tool-namespace name and the SDK-side id echoed back in `x.ai/mcp/sdk_call`.
/// A named struct (rather than a `(String, String)` tuple) so callers can't transpose the two strings.
/// `Deserialize`d from a `_meta["x.ai/mcp/servers"]` entry, so the `serverId` wire field name is declared (and serde-checked) exactly once here.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct AcpServerEntry {
    pub name: McpServerName,
    #[serde(rename = "serverId")]
    pub server_id: String,
}

/// The session's in-process SDK MCP servers (declared via `_meta["x.ai/mcp/servers"]`), bundled with the shared reverse-RPC invoker.
/// The registry survives `update_configs` clears; config reloads only touch `configs`/`owned_clients`.
struct AcpMcpRegistry {
    /// Registered servers (`name -> serverId`).
    servers: Vec<AcpServerEntry>,
    /// Shared reverse-RPC invoker all these servers' tools are called through (emits `x.ai/mcp/sdk_call` over the ACP connection).
    invoker: Arc<dyn crate::acp_transport::AcpReverseInvoker>,
}

/// `Cooling` waits out the backoff; `InFlight` marks a running respawn attempt and carries the token that attempt must present to settle.
/// An in-flight server is never handed to another trigger, and a token invalidated by config teardown makes the stale attempt's results unusable.
#[derive(Debug, Clone, Copy)]
enum UnreachableRetry {
    Cooling {
        retry_at: std::time::Instant,
    },
    InFlight {
        token: u64,
        started_at: std::time::Instant,
    },
}

/// Ownership of init. [`McpState`] keeps only a `Weak` to it, so a dropped pass releases ownership and the next
/// waiter re-owns.
#[must_use = "dropping the guard releases init ownership"]
pub struct InitClaimGuard {
    token: std::sync::Arc<()>,
    signal: std::sync::Arc<tokio::sync::Notify>,
}

impl Drop for InitClaimGuard {
    fn drop(&mut self) {
        self.signal.notify_waiters();
    }
}

/// Admitted server list shared with the session handle.
///
/// `update_configs` and `update_configs_diff` publish into this cell, so a
/// handle that cloned it at spawn sees the current seat, including headers.
/// A fork snapshots that list instead of the spawn-time overlay.
#[derive(Clone)]
pub struct AdmittedMcpServers(Arc<parking_lot::Mutex<Vec<acp::McpServer>>>);

impl AdmittedMcpServers {
    pub fn new(servers: Vec<acp::McpServer>) -> Self {
        Self(Arc::new(parking_lot::Mutex::new(servers)))
    }

    /// Copy the list. Forks keep this copy; later seat switches do not rewrite it.
    pub fn snapshot(&self) -> Vec<acp::McpServer> {
        self.0.lock().clone()
    }

    pub fn replace(&self, servers: Vec<acp::McpServer>) {
        *self.0.lock() = servers;
    }
}

impl Default for AdmittedMcpServers {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

/// Consolidated MCP state behind a single lock.
pub struct McpState {
    pub configs: Vec<acp::McpServer>,
    /// Shared with the session handle. Private so commits go through
    /// [`Self::update_configs`] / [`Self::update_configs_diff`].
    admitted: AdmittedMcpServers,
    pub meta_config_map: McpMetaConfigMap,
    pub owned_clients: crate::owned_clients::OwnedClients,
    /// Clients inherited from parent via `SharedMcpPool`; never cleared by config changes.
    pub shared_clients: HashMap<McpServerName, Arc<McpClient>>,
    /// The session's in-process SDK MCP servers and their shared invoker/overrides; `None` when the session has none. See [`AcpMcpRegistry`].
    /// Kept out of `configs` (the closed `acp::McpServer` enum) so it survives `update_configs` clears.
    acp_mcp: Option<AcpMcpRegistry>,
    /// Init lifecycle behind the [`InitProgress`] state machine, which rules out nonsensical combinations like "initialized AND initializing".
    /// Private on purpose: external callers must go through the typed transition methods, not poke the variant directly.
    init_progress: InitProgress,
    /// Maps qualified tool name to its `_meta` from MCP tools/list. Populated during init.
    pub mcp_tool_meta: HashMap<String, serde_json::Value>,
    /// Maps qualified tool name to its protocol `icons` from MCP tools/list.
    pub mcp_tool_icons: HashMap<String, Vec<McpIcon>>,
    /// HTTP servers that support OAuth but haven't been authenticated yet.
    pub auth_required: std::collections::HashSet<McpServerName>,
    /// Servers whose background init failed (handshake error, `tools/list` error, or overall init timeout) even though a client object exists.
    /// Surfaced as `Unavailable` in status snapshots, so a server that never finished init does not show as `Ready`.
    pub init_failed: std::collections::HashMap<McpServerName, String>,
    /// Servers whose last spawn failed because the endpoint was unreachable (connectivity, not auth; see [`McpError::Unreachable`]).
    /// Its keys are a subset of [`Self::init_failed`]'s; cleared together with it.
    /// Drives `retry_unreachable_servers` so a transient network blip in a handshake does not permanently strip the session of the server's tools.
    unreachable_retry: std::collections::HashMap<McpServerName, UnreachableRetry>,
    /// Monotonic source for [`UnreachableRetry::InFlight`] attempt tokens.
    unreachable_attempt_counter: u64,
    /// Per-server set of unqualified tool names that the user has disabled.
    /// Persisted to `~/.grok/config.toml` under `[mcp_servers.<name>].disabled_tools`.
    pub disabled_tools: HashMap<McpServerName, std::collections::HashSet<ToolName>>,
    /// Stashed registrations for disabled tools so they can be re-enabled without a full MCP re-init (no need to call `list_tools` again).
    pub disabled_tool_registrations: HashMap<String, McpToolRegistration>,
    /// `Weak` to the live [`InitClaimGuard`]; dead once the owning pass drops it.
    init_owner: std::sync::Weak<()>,
    init_signal: std::sync::Arc<tokio::sync::Notify>,
    generation: Generation,
    event_writer: xai_grok_session_events::EventWriter,
    /// Sender wired by the session actor to its `StatusDispatcher` task.
    /// Intentionally `None` in subagent-pool / shared-pool snapshots ([`SharedMcpPool`]), where the **parent** session owns the notification flow.
    /// **Private on purpose.** Callers MUST go through [`Self::set_client_event_tx`], which fans the sender into every `owned_clients` entry.
    client_event_tx: Option<tokio::sync::mpsc::UnboundedSender<McpClientEvent>>,
    elicitation_job_tx: Option<crate::elicitation::ElicitationInbox>,
}

impl McpState {
    pub fn new(configs: Vec<acp::McpServer>) -> Self {
        Self::new_with_meta(configs, McpMetaConfigMap::new())
    }

    pub fn new_with_meta(configs: Vec<acp::McpServer>, meta_config_map: McpMetaConfigMap) -> Self {
        let admitted = AdmittedMcpServers::new(configs.clone());
        Self {
            configs,
            admitted,
            meta_config_map,
            owned_clients: crate::owned_clients::OwnedClients::new(),
            shared_clients: HashMap::new(),
            acp_mcp: None,
            init_progress: InitProgress::default(),
            mcp_tool_meta: HashMap::new(),
            mcp_tool_icons: HashMap::new(),
            auth_required: std::collections::HashSet::new(),
            init_failed: HashMap::new(),
            unreachable_retry: HashMap::new(),
            unreachable_attempt_counter: 0,
            disabled_tools: HashMap::new(),
            disabled_tool_registrations: HashMap::new(),
            init_owner: std::sync::Weak::new(),
            init_signal: std::sync::Arc::new(tokio::sync::Notify::new()),
            generation: Generation::current(),
            event_writer: xai_grok_session_events::EventWriter::noop(),
            client_event_tx: None,
            elicitation_job_tx: None,
        }
    }

    pub fn init_wait_signal(&self) -> std::sync::Arc<tokio::sync::Notify> {
        std::sync::Arc::clone(&self.init_signal)
    }

    pub fn notify_init_waiters(&self) {
        self.init_signal.notify_waiters();
    }

    /// Install (or remove) the [`McpClientEvent`] sender owned by the session-actor `StatusDispatcher`.
    /// New clients added later MUST be wired by the caller via [`McpClient::set_event_tx`].
    /// Do that before `get_tool_registrations` so `ensure_initialized`'s `Ready`/`HandshakeFailed` emit fires with `Some(tx)`.
    pub fn set_client_event_tx(
        &mut self,
        tx: Option<tokio::sync::mpsc::UnboundedSender<McpClientEvent>>,
    ) {
        self.client_event_tx = tx.clone();
        for client in self.owned_clients.values() {
            client.set_event_tx(tx.clone());
        }
        // Shared clients are intentionally NOT wired here
        // See the `client_event_tx` doc-comment for why a subagent must not duplicate the parent's event flow
    }

    /// Returns the sender wired by [`Self::set_client_event_tx`], or `None` if no dispatcher is attached (subagent / shared-pool snapshot).
    /// Exposed as a getter rather than a `pub` field so the fan-out contract on `client_event_tx` cannot be bypassed by a direct assignment.
    pub fn client_event_tx(&self) -> Option<tokio::sync::mpsc::UnboundedSender<McpClientEvent>> {
        self.client_event_tx.clone()
    }

    pub fn set_elicitation_tx(&mut self, tx: Option<crate::elicitation::ElicitationInbox>) {
        for client in self.owned_clients.values() {
            client.set_elicitation_tx(tx.clone());
        }
        self.elicitation_job_tx = tx;
    }

    pub fn elicitation_tx(&self) -> Option<crate::elicitation::ElicitationInbox> {
        self.elicitation_job_tx.clone()
    }

    pub fn set_event_writer(&mut self, writer: xai_grok_session_events::EventWriter) {
        self.event_writer = writer;
    }

    pub fn event_writer(&self) -> &xai_grok_session_events::EventWriter {
        &self.event_writer
    }

    /// Snapshot tool icons for `mcp/list`.
    /// Empty clears any prior entry so a tools/list refresh without icons does not keep a stale set.
    pub fn record_tool_icons(&mut self, qualified_name: String, icons: Vec<McpIcon>) {
        if icons.is_empty() {
            self.mcp_tool_icons.remove(&qualified_name);
        } else {
            self.mcp_tool_icons.insert(qualified_name, icons);
        }
    }

    /// Register the session's in-process SDK MCP servers (`name -> serverId`) plus the reverse-RPC invoker.
    /// Held across `update_configs` clears so each init re-adds them.
    pub fn set_acp_servers(
        &mut self,
        servers: Vec<AcpServerEntry>,
        invoker: Arc<dyn crate::acp_transport::AcpReverseInvoker>,
    ) {
        self.acp_mcp = Some(AcpMcpRegistry { servers, invoker });
    }

    pub fn has_failure_record(&self, name: &str) -> bool {
        self.auth_required.contains(name) || self.init_failed.contains_key(name)
    }

    /// Inherited shared clients count: their tools are part of this session's init, so a shared-only session must not skip the init waits.
    pub fn has_mcp_servers(&self) -> bool {
        !self.configs.is_empty() || self.has_acp_servers() || !self.shared_clients.is_empty()
    }

    /// Whether any in-process SDK MCP servers are registered (so the session knows to run MCP init even with no `configs`).
    pub fn has_acp_servers(&self) -> bool {
        self.acp_mcp
            .as_ref()
            .is_some_and(|acp| !acp.servers.is_empty())
    }

    /// Whether `name` is a registered in-process SDK server. The registry survives config changes, so its namespaces stay claimed across generations.
    pub fn is_acp_server(&self, name: &str) -> bool {
        self.acp_mcp
            .as_ref()
            .is_some_and(|acp| acp.servers.iter().any(|entry| entry.name == name))
    }

    /// Registered SDK servers not yet connected (no owned/shared client): the ones an init pass should build.
    /// Shared by [`build_pending_acp_clients`] and [`pending_acp_server_names`] so the "what to build" filter lives in one place.
    fn pending_acp_entries(&self) -> impl Iterator<Item = &AcpServerEntry> {
        self.acp_mcp.iter().flat_map(|acp| {
            acp.servers.iter().filter(|entry| {
                !self.owned_clients.contains_key(&entry.name)
                    && !self.shared_clients.contains_key(&entry.name)
            })
        })
    }

    /// Names of the SDK servers [`build_pending_acp_clients`] will build; used to mark them initializing before the (async) build.
    pub fn pending_acp_server_names(&self) -> Vec<String> {
        self.pending_acp_entries()
            .map(|entry| entry.name.to_string())
            .collect()
    }

    /// Build [`McpClient`]s for registered ACP servers not already connected.
    /// Kept caller-side so this method stays pure (no file I/O under the `McpState` lock).
    pub fn build_pending_acp_clients(
        &self,
        overrides: &HashMap<String, McpClientTimeoutOverrides>,
    ) -> Vec<McpClient> {
        let Some(acp) = &self.acp_mcp else {
            return Vec::new();
        };
        self.pending_acp_entries()
            .map(|entry| {
                McpClient::new_acp(
                    entry.name.clone(),
                    entry.server_id.clone(),
                    acp.invoker.clone(),
                    overrides.get(&entry.name),
                    self.meta_config_map.get(&entry.name),
                )
            })
            .collect()
    }

    /// Check if a specific tool is disabled for a server (unqualified tool name).
    pub fn is_tool_disabled(&self, server_name: &str, tool_name: &str) -> bool {
        self.disabled_tools
            .get(server_name)
            .is_some_and(|set| set.contains(tool_name))
    }

    /// Update configs and reset initialization state.
    /// Returns true if the configs actually changed, false if they were identical.
    pub fn update_configs(&mut self, new_configs: Vec<acp::McpServer>) -> bool {
        if mcp_servers_equal(&self.configs, &new_configs) {
            tracing::debug!("MCP configs unchanged, skipping update");
            return false;
        }

        // Clear owned clients only; shared (inherited) clients are untouched
        self.owned_clients.clear();
        self.mcp_tool_meta.clear();
        self.mcp_tool_icons.clear();
        self.disabled_tool_registrations.clear();
        self.configs = new_configs;
        self.publish_admitted();
        self.cancel_any_init();
        self.auth_required.clear();
        self.init_failed.clear();
        self.unreachable_retry.clear();
        self.advance_generation(Replacement::ServerSetChange);
        true
    }

    /// Handle clones share this cell. Forks call [`AdmittedMcpServers::snapshot`].
    pub fn admitted_servers(&self) -> AdmittedMcpServers {
        self.admitted.clone()
    }

    fn publish_admitted(&self) {
        self.admitted.replace(self.configs.clone());
    }

    fn advance_generation(&mut self, by: Replacement) {
        self.generation.replace(by);
        self.generation = Generation::current();
        self.init_signal.notify_waiters();
    }

    pub fn current_generation(&self) -> Generation {
        self.generation.clone()
    }

    /// Forgets every piece of per-server state, so a removed or changed server leaves nothing stale behind.
    fn forget_server(&mut self, name: &str) {
        self.owned_clients.remove(name);
        self.auth_required.remove(name);
        self.init_failed.remove(name);
        self.unreachable_retry.remove(name);
        self.init_progress.mark_handshake_complete(name);
        let prefix = format!("{}{}", name, MCP_TOOL_NAME_DELIMITER);
        self.mcp_tool_meta.retain(|k, _| !k.starts_with(&prefix));
        self.mcp_tool_icons.retain(|k, _| !k.starts_with(&prefix));
        self.disabled_tool_registrations
            .retain(|k, _| !k.starts_with(&prefix));
    }

    /// Diff-based config update: only tears down servers whose config changed or were removed, keeps healthy unchanged servers alive.
    ///
    /// Returns `None` if configs are identical (no work needed), or `Some(diff)` describing which servers to add/remove.
    pub fn update_configs_diff(
        &mut self,
        new_configs: Vec<acp::McpServer>,
    ) -> Option<McpConfigDiff> {
        if mcp_servers_equal(&self.configs, &new_configs) {
            tracing::debug!("MCP configs unchanged, skipping update");
            return None;
        }

        let old_by_name: HashMap<&str, String> = self
            .configs
            .iter()
            .filter_map(|c| match serde_json::to_string(c) {
                Ok(json) => Some((mcp_server_name(c), json)),
                Err(e) => {
                    tracing::warn!(server = mcp_server_name(c), error = %e, "Failed to serialize MCP server config for diff");
                    None
                }
            })
            .collect();

        let new_by_name: HashMap<&str, String> = new_configs
            .iter()
            .filter_map(|c| match serde_json::to_string(c) {
                Ok(json) => Some((mcp_server_name(c), json)),
                Err(e) => {
                    tracing::warn!(server = mcp_server_name(c), error = %e, "Failed to serialize MCP server config for diff");
                    None
                }
            })
            .collect();

        let mut removed = Vec::new();
        let mut added = Vec::new();
        let mut retained = Vec::new();

        for (name, old_json) in &old_by_name {
            match new_by_name.get(name) {
                None => removed.push(name.to_string()),
                Some(new_json) if new_json != old_json => {
                    removed.push(name.to_string());
                }
                Some(_) => retained.push(name.to_string()),
            }
        }

        for (name, new_json) in &new_by_name {
            match old_by_name.get(name) {
                None => added.push(name.to_string()),
                Some(old_json) if old_json != new_json => {
                    added.push(name.to_string());
                }
                Some(_) => {}
            }
        }

        for name in &removed {
            self.forget_server(name);
        }

        tracing::info!(
            retained = retained.len(),
            added = added.len(),
            removed = removed.len(),
            "MCP config diff: {} retained, {} added, {} removed",
            retained.len(),
            added.len(),
            removed.len(),
        );

        self.configs = new_configs;
        self.publish_admitted();
        self.cancel_any_init();
        self.advance_generation(Replacement::ServerSetChange);

        Some(McpConfigDiff {
            added,
            removed,
            retained,
        })
    }

    /// [`Self::update_configs_diff`], handing the caller the successor pass's claim before any waiter can take it.
    pub fn change_configs(&mut self, new_configs: Vec<acp::McpServer>) -> Option<McpConfigChange> {
        let diff = self.update_configs_diff(new_configs)?;
        Some(McpConfigChange {
            diff,
            claim: self.start_init(),
        })
    }

    /// The strict per-server check matters because session actors call [`Self::finish_init`] **early**, right after spawning processes.
    /// Otherwise they would race the per-server handshakes and the first tool call would land inside the [`ClientState::Initializing`] window.
    pub fn is_initialized(&self) -> bool {
        self.init_progress.is_complete()
    }

    /// Pairs with [`Self::is_initialized`] across the window between the early [`Self::finish_init`] and the handshaking set draining.
    /// In that window `is_initialized()` is still `false` (per-server work remains) AND `is_initializing()` is `true`.
    /// So wait-loops keep waiting instead of kicking off a second init.
    pub fn is_initializing(&self) -> bool {
        self.init_progress.is_in_progress() && self.init_owner.strong_count() > 0
    }

    /// The pass that owned init is gone with handshakes still marked.
    pub fn is_init_abandoned(&self) -> bool {
        self.init_progress.is_in_progress() && self.init_owner.strong_count() == 0
    }

    /// Returns `true` once `finish_init` has fired, regardless of whether per-server background handshakes are still draining.
    /// Used for diagnostic logging that tells the pre-finish window apart from post-finish with background work still draining.
    pub fn has_finished_init(&self) -> bool {
        self.init_progress.has_finished_init()
    }

    /// Borrow the underlying [`InitProgress`] state machine, primarily for tests that want to assert against the discriminant directly.
    pub fn init_progress(&self) -> &InitProgress {
        &self.init_progress
    }

    /// Try to start initialization.
    /// `None` while a live pass owns init or once init is complete.
    pub fn try_start_init(&mut self) -> Option<InitClaimGuard> {
        if self.is_initializing() || self.init_progress.is_complete() {
            return None;
        }
        Some(self.start_init())
    }

    /// Cancels any pass, starts a new generation, and hands the caller the claim before any waiter can take it.
    pub fn restart_init(&mut self) -> InitClaimGuard {
        self.cancel_any_init();
        self.advance_generation(Replacement::Rebuild);
        self.start_init()
    }

    fn start_init(&mut self) -> InitClaimGuard {
        // A dead pass may have left handshakes marked.
        self.init_progress = InitProgress::Starting {
            seeded: false,
            handshaking: std::collections::HashSet::new(),
        };
        let token = std::sync::Arc::new(());
        self.init_owner = std::sync::Arc::downgrade(&token);
        InitClaimGuard {
            token,
            signal: std::sync::Arc::clone(&self.init_signal),
        }
    }

    /// A generation change releases every claim, so a holder that awaited asks again under the lock.
    pub(crate) fn owns_init(&self, guard: &InitClaimGuard) -> bool {
        self.init_owner
            .upgrade()
            .is_some_and(|live| std::sync::Arc::ptr_eq(&live, &guard.token))
    }

    /// The token is cancelled under this lock, so the check holds for every write in the same critical section.
    pub(crate) fn is_current(&self, generation: &Generation) -> bool {
        !generation.is_cancelled()
    }

    /// Transition [`InitProgress::Starting`] to [`InitProgress::Finished`], preserving the per-server handshaking set; no-op for a stale `generation`.
    /// Called early (before per-server handshakes complete) so the session is unblocked for non-MCP work.
    /// `is_initialized()` still returns `false` until every handshake has reported via [`Self::mark_server_ready`].
    pub fn finish_init(&mut self) {
        self.init_progress.finish();
        self.init_signal.notify_waiters();
    }

    pub fn cancel_any_init(&mut self) {
        self.init_owner = std::sync::Weak::new();
        self.init_progress.cancel();
        self.init_signal.notify_waiters();
    }

    /// Add server names to the handshaking set; call after filtering `configs_to_start`, before spawning per-server tasks; no-op for a stale `generation`.
    /// Only meaningful in [`InitProgress::Starting`] / [`InitProgress::Finished`]; logs a warning otherwise.
    pub fn mark_servers_initializing(&mut self, names: impl IntoIterator<Item = McpServerName>) {
        let names: Vec<McpServerName> = names.into_iter().collect();
        // A fresh attempt clears the prior verdicts (and the unreachable-respawn schedule); a failure re-records them.
        for name in &names {
            self.clear_init_failed(name);
            self.auth_required.remove(name);
        }
        self.init_progress.mark_handshaking(names);
        // Servers outside the set stop being pending here.
        self.init_signal.notify_waiters();
    }

    /// Remove a server from the handshaking set (on success or failure of its handshake). Safe if not present; no-op for a stale `generation`.
    pub fn mark_server_ready(&mut self, name: &str) {
        self.init_progress.mark_handshake_complete(name);
        self.init_signal.notify_waiters();
    }

    /// A live pass may still hand `name` a client.
    pub fn is_server_pending(&self, name: &str) -> bool {
        self.is_initializing()
            && match &self.init_progress {
                InitProgress::Starting { seeded: false, .. } => true,
                progress => progress.is_server_handshaking(name),
            }
    }

    /// Record a per-server background-init failure for status reporting, routing it to the correct set so the two stay disjoint.
    /// Such servers must NOT also land in `init_failed`, or a server that authenticates would stay reported as `Unavailable` with zero tools.
    pub fn record_init_failure(&mut self, name: &str, needs_auth: bool, detail: Option<String>) {
        if needs_auth {
            self.auth_required.insert(name.to_string());
        } else {
            self.init_failed
                .insert(name.to_string(), detail.unwrap_or_default());
        }
    }

    /// Clear a prior init failure for `name` (symmetric with [`Self::record_init_failure`]).
    /// Used by the reactive managed re-auth path so a server that recovers is no longer reported as `Unavailable` with a stale non-auth `detail`.
    pub fn clear_init_failed(&mut self, name: &str) {
        self.init_failed.remove(name);
        self.unreachable_retry.remove(name);
    }

    /// Minimum wait between spawn attempts for an unreachable server.
    /// Retry triggers (tool batches, `x.ai/mcp/list` refreshes) cannot dogpile the OAuth-discovery and probe timeout budget while a server is down.
    pub const UNREACHABLE_RETRY_COOLDOWN: std::time::Duration = std::time::Duration::from_secs(60);

    /// Upper bound on an attempt's exclusivity (see [`UnreachableRetry`]).
    /// Far above any bounded spawn and handshake, so it only fires for attempts whose future was cancelled and can never settle.
    pub const UNREACHABLE_ATTEMPT_LEASE: std::time::Duration = std::time::Duration::from_secs(600);

    /// Record a spawn failure caused by an unreachable endpoint ([`McpError::Unreachable`]); no-op for a stale `generation`.
    /// Never demotes an in-flight attempt: its settle call owns the next transition.
    pub fn record_unreachable_failure(&mut self, name: &str, detail: String) {
        self.record_unreachable_failure_at(
            name,
            detail,
            std::time::Instant::now() + Self::UNREACHABLE_RETRY_COOLDOWN,
        );
    }

    /// Explicit-instant twin of [`Self::record_unreachable_failure`] so tests can place a candidate inside or beyond the cooldown window.
    fn record_unreachable_failure_at(
        &mut self,
        name: &str,
        detail: String,
        retry_at: std::time::Instant,
    ) {
        self.init_failed.insert(name.to_string(), detail);
        if let Some(UnreachableRetry::InFlight { .. }) = self.unreachable_retry.get(name) {
            return;
        }
        self.unreachable_retry
            .insert(name.to_string(), UnreachableRetry::Cooling { retry_at });
    }

    /// Servers due for an unreachable-respawn attempt: cooling finished and the server is still configured.
    /// An in-flight server is not a candidate, so concurrent triggers cannot double-spawn even while an attempt outlives the cooldown.
    pub fn take_unreachable_retry_candidates(&mut self) -> Vec<(McpServerName, u64)> {
        self.take_unreachable_retry_candidates_at(std::time::Instant::now())
    }

    /// Explicit-instant twin of [`Self::take_unreachable_retry_candidates`] so tests can exercise the attempt lease without waiting it out.
    fn take_unreachable_retry_candidates_at(
        &mut self,
        now: std::time::Instant,
    ) -> Vec<(McpServerName, u64)> {
        let configured: std::collections::HashSet<&str> =
            self.configs.iter().map(mcp_server_name).collect();
        let due: Vec<McpServerName> = self
            .unreachable_retry
            .iter()
            .filter(|(name, state)| {
                configured.contains(name.as_str())
                    && match state {
                        UnreachableRetry::Cooling { retry_at } => *retry_at <= now,
                        // A cancelled attempt never settles; reclaim it once its lease expires (the old token no-ops from here)
                        UnreachableRetry::InFlight { started_at, .. } => {
                            now.saturating_duration_since(*started_at)
                                > Self::UNREACHABLE_ATTEMPT_LEASE
                        }
                    }
            })
            .map(|(name, _)| name.clone())
            .collect();
        due.into_iter()
            .map(|name| {
                self.unreachable_attempt_counter += 1;
                let token = self.unreachable_attempt_counter;
                self.unreachable_retry.insert(
                    name.clone(),
                    UnreachableRetry::InFlight {
                        token,
                        started_at: now,
                    },
                );
                (name, token)
            })
            .collect()
    }

    /// True when `name` currently holds an in-flight attempt with `token`.
    fn owns_unreachable_attempt(&self, name: &str, token: u64) -> bool {
        matches!(
            self.unreachable_retry.get(name),
            Some(UnreachableRetry::InFlight { token: t, .. }) if *t == token
        )
    }

    /// Settle an attempt as recovered. Returns whether the attempt still owns the server (token match).
    /// A `false` means a config update tore the server down mid-attempt and the caller must discard its client.
    pub fn finish_unreachable_attempt(&mut self, name: &str, token: u64) -> bool {
        if !self.owns_unreachable_attempt(name, token) {
            return false;
        }
        self.unreachable_retry.remove(name);
        self.init_failed.remove(name);
        true
    }

    /// Settle an attempt as still-unreachable: restarts the cooldown (from now, i.e. when the attempt finished) and refreshes the failure detail.
    /// No-op for a stale token.
    pub fn settle_unreachable_attempt_failed(&mut self, name: &str, token: u64, detail: String) {
        if !self.owns_unreachable_attempt(name, token) {
            return;
        }
        self.init_failed.insert(name.to_string(), detail);
        self.unreachable_retry.insert(
            name.to_string(),
            UnreachableRetry::Cooling {
                retry_at: std::time::Instant::now() + Self::UNREACHABLE_RETRY_COOLDOWN,
            },
        );
    }

    /// Settle an attempt without keeping it retryable (terminal non-connectivity failure, or handoff to the auth-required flow).
    /// Returns whether the attempt still owned the server so the caller knows its follow-up records are legitimate.
    /// The `init_failed` entry is left to the caller.
    pub fn settle_unreachable_attempt_unretryable(&mut self, name: &str, token: u64) -> bool {
        if !self.owns_unreachable_attempt(name, token) {
            return false;
        }
        self.unreachable_retry.remove(name);
        true
    }

    /// Clear the entire handshaking set in one shot; no-op for a stale `generation`.
    /// Used as a defensive sweep after the per-server [`Self::mark_server_ready`] calls; cheap no-op if already empty.
    /// Callers: the proxy-mode "init complete" path and the bg-handshake completion path.
    /// A step the pass takes after its last publication, so a waiter released here searches the complete tool set.
    pub fn complete_init(&mut self) {
        self.init_progress.complete();
        self.init_signal.notify_waiters();
    }

    /// True iff the named server's handshake is still in flight.
    /// Used by status snapshots and tool-dispatch gating that need to know per-server progress without cloning the whole set.
    pub fn is_server_handshaking(&self, name: &str) -> bool {
        self.init_progress.is_server_handshaking(name)
    }

    /// Iterate over server names whose background handshake is still in flight.
    /// Empty when init has not started or has fully completed.
    pub fn handshaking_servers_iter(&self) -> impl Iterator<Item = &McpServerName> {
        self.init_progress.handshaking_servers()
    }

    /// Snapshot of the handshaking set as a cloned `HashSet`.
    /// Used by the status snapshot API where the caller wants an owned copy that survives lock release.
    pub fn handshaking_servers_cloned(&self) -> std::collections::HashSet<McpServerName> {
        self.init_progress.handshaking_servers().cloned().collect()
    }

    /// Number of in-flight per-server handshakes.
    pub fn handshaking_servers_count(&self) -> usize {
        self.init_progress.handshaking_count()
    }

    /// Look up a client by server name.
    /// Owned clients take priority (they can override inherited ones).
    pub fn get_client(&self, name: &str) -> Option<&Arc<McpClient>> {
        self.owned_clients
            .get(name)
            .or_else(|| self.shared_clients.get(name))
    }

    /// Whether `client` is still the one installed under `name`.
    pub fn has_client(&self, name: &str, client: &Arc<McpClient>) -> bool {
        self.get_client(name)
            .is_some_and(|installed| Arc::ptr_eq(installed, client))
    }

    /// Iterate over all clients (owned first, then shared, skipping shared entries whose name is overridden by an owned client).
    pub fn all_clients(&self) -> impl Iterator<Item = (&McpServerName, &Arc<McpClient>)> {
        self.owned_clients.iter().chain(
            self.shared_clients
                .iter()
                .filter(|(name, _)| !self.owned_clients.contains_key(name.as_str())),
        )
    }

    /// Import shared clients from a parent pool snapshot.
    /// Clients whose name collides with an agent-definition-owned server are skipped (the owned server takes priority).
    pub fn import_shared_clients(&mut self, pool: &SharedMcpPool) {
        let config_names: std::collections::HashSet<&str> =
            self.configs.iter().map(mcp_server_name).collect();
        for (name, client) in &pool.clients {
            if !config_names.contains(name.as_str()) {
                self.shared_clients.insert(name.clone(), Arc::clone(client));
            }
        }
    }
}

/// Snapshot of an MCP connection pool, taken at subagent spawn time.
/// This is intentionally snapshot-based, not live-updating.
#[derive(Clone)]
pub struct SharedMcpPool {
    clients: HashMap<McpServerName, Arc<McpClient>>,
    configs: Vec<acp::McpServer>,
    meta_config_map: McpMetaConfigMap,
}

impl SharedMcpPool {
    /// Create a snapshot from an existing `McpState`.
    /// Captures both owned and shared clients (deduped, owned wins).
    pub fn from_state(state: &McpState) -> Self {
        Self {
            clients: state
                .all_clients()
                .map(|(k, v)| (k.clone(), Arc::clone(v)))
                .collect(),
            configs: state.configs.clone(),
            meta_config_map: state.meta_config_map.clone(),
        }
    }

    pub fn get_client(&self, name: &str) -> Option<&Arc<McpClient>> {
        self.clients.get(name)
    }

    pub fn len(&self) -> usize {
        self.clients.len()
    }

    pub fn is_empty(&self) -> bool {
        self.clients.is_empty()
    }

    pub fn server_names(&self) -> impl Iterator<Item = &str> {
        self.clients.keys().map(String::as_str)
    }

    pub fn configs(&self) -> &[acp::McpServer] {
        &self.configs
    }

    pub fn meta_config_map(&self) -> &McpMetaConfigMap {
        &self.meta_config_map
    }

    /// Retain only clients whose name satisfies `predicate`.
    /// Only filters the `clients` map; `configs` and `meta_config_map` are left unchanged.
    /// In the subagent inheritance path this is fine because `import_shared_clients` only iterates `clients`.
    pub fn retain_clients(&mut self, predicate: impl Fn(&str) -> bool) {
        self.clients.retain(|name, _| predicate(name));
    }
}

/// Since `acp::McpServer` may not implement PartialEq, we serialize to JSON and compare.
/// This is only called during config updates, so the overhead is acceptable.
pub(crate) fn mcp_servers_equal(a: &[acp::McpServer], b: &[acp::McpServer]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    match (serde_json::to_string(a), serde_json::to_string(b)) {
        (Ok(a_json), Ok(b_json)) => a_json == b_json,
        _ => false, // If serialization fails, assume not equal
    }
}

/// Default timeout for an MCP server's `initialize` handshake and initial tool listing, used when no override is supplied.
/// 30s is generous enough that cold-start `uvx` / `uv run --with` stdio servers that download deps on first launch aren't killed mid-handshake.
/// The shell resolves env / config / requirements / remote overrides and injects them via `McpClientTimeoutOverrides`.
const DEFAULT_STARTUP_TIMEOUT_SECS: u64 = 30;

/// Default timeout for individual tool calls.
const DEFAULT_TOOL_TIMEOUT_SECS: u64 = 6000;

const HTTP_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// How long a stdio server gets to exit after its transport closes before its process group is killed.
const STDIO_SHUTDOWN_GRACE: std::time::Duration = std::time::Duration::from_secs(3);
/// Bound on writing a dropped call's `notifications/cancelled`, so a child that stopped reading stdin cannot keep the service alive.
const CANCEL_NOTIFY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

const ANONYMOUS_ACCESS_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// Per-MCP-server config overrides from `_meta.mcpConfig` in session/new or session/load.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerMetaConfig {
    /// Init handshake timeout in ms. Overrides config.toml `startup_timeout_sec`.
    #[serde(default)]
    pub startup_timeout_ms: Option<u64>,
    /// Per-tool-call timeout in ms. Overrides config.toml `tool_timeout_sec`.
    #[serde(default)]
    pub tool_timeout_ms: Option<u64>,
    /// Per-tool timeout overrides in ms: `{ "create_issue": 120000, "search": 30000 }`.
    /// Overrides config.toml `tool_timeouts` (and `tool_timeout_sec`) for matching tools.
    #[serde(default)]
    pub tool_timeouts_ms: Option<HashMap<ToolName, u64>>,
    /// Also keep the raw base64 in tool-result text, in addition to the vision-token rendering.
    /// The agent can then decode and forward it via path-based tools like `send_file`.
    /// Costs ~2× tokens per image. Default `false`. See `call_result::format_mcp_image`.
    #[serde(default)]
    pub expose_image_base64: Option<bool>,
}

/// Maps MCP server name to its per-server config overrides from `_meta.mcpConfig`.
pub type McpMetaConfigMap = HashMap<McpServerName, McpServerMetaConfig>;

/// Parse `mcpConfig` from a session request's `_meta`. Empty map if absent/invalid.
pub fn parse_mcp_meta_config(
    meta: Option<&serde_json::Map<String, serde_json::Value>>,
) -> McpMetaConfigMap {
    meta.and_then(|m| m.get("mcpConfig"))
        .and_then(|v| serde_json::from_value::<McpMetaConfigMap>(v.clone()).ok())
        .unwrap_or_default()
}

/// MCP initialization strategy. Defined in `xai-grok-telemetry`; re-exported here so existing call sites continue to work.
pub use xai_grok_telemetry::enums::McpInitStrategy;

#[derive(Debug, thiserror::Error)]
pub enum McpError {
    #[error("MCP client error: {0}")]
    ClientError(String),

    #[error("MCP server '{server}' timed out after {timeout_secs}s")]
    Timeout { server: String, timeout_secs: u64 },

    #[error("Failed to spawn MCP server '{server}': {source}")]
    SpawnFailed {
        server: String,
        source: std::io::Error,
    },

    #[error("MCP server '{server}' handshake failed: {source}")]
    HandshakeFailed {
        server: String,
        source: Box<ServiceError>,
    },

    /// Pre-spawn gate: server needs OAuth but this session cannot complete interactive auth.
    #[error(
        "MCP server '{server}': Auth required (non-interactive session; authenticate in TUI or set Authorization header)"
    )]
    AuthRequired { server: String },

    /// Pre-spawn gate: neither OAuth discovery nor the anonymous-access probe could reach the server.
    /// A connectivity failure, not an auth verdict.
    /// Recorded as a retryable init failure so a transient network blip does not permanently strip the session of this server's tools.
    #[error("MCP server '{server}': unreachable during startup (connection failed; will retry)")]
    Unreachable { server: String },

    #[error("MCP service error: {0}")]
    ServiceError(#[from] ServiceError),
}

impl McpError {
    fn timeout(server: &str, duration: std::time::Duration) -> Self {
        Self::Timeout {
            server: server.to_string(),
            timeout_secs: duration.as_secs(),
        }
    }

    pub fn is_timeout(&self) -> bool {
        matches!(self, Self::Timeout { .. })
    }

    pub fn error_category(&self) -> xai_grok_session_events::McpErrorCategory {
        use xai_grok_session_events::McpErrorCategory;
        match self {
            Self::SpawnFailed { .. } => McpErrorCategory::SpawnFailed,
            Self::Timeout { .. } => McpErrorCategory::Timeout,
            Self::HandshakeFailed { .. } => McpErrorCategory::HandshakeFailed,
            Self::AuthRequired { .. } => McpErrorCategory::AuthRequired,
            // Connectivity failure surfaced at spawn time.
            Self::Unreachable { .. } => McpErrorCategory::SpawnFailed,
            Self::ClientError(_) | Self::ServiceError(_) => McpErrorCategory::ClientError,
        }
    }

    pub fn server_name(&self) -> Option<&str> {
        match self {
            Self::SpawnFailed { server, .. }
            | Self::Timeout { server, .. }
            | Self::HandshakeFailed { server, .. }
            | Self::AuthRequired { server }
            | Self::Unreachable { server } => Some(server),
            Self::ClientError(_) | Self::ServiceError(_) => None,
        }
    }

    /// True if this error indicates the server rejected us for auth reasons (a credential re-fetch could help).
    /// Timeout/spawn failures can't be cured by re-fetching credentials, so they're never auth.
    pub fn is_auth_rejection(&self) -> bool {
        match self {
            Self::AuthRequired { .. } => true,
            Self::HandshakeFailed { source, .. } => is_auth_rejection_message(&source.to_string()),
            Self::ServiceError(e) => is_auth_rejection_message(&e.to_string()),
            Self::ClientError(s) => is_auth_rejection_message(s),
            Self::Timeout { .. } | Self::SpawnFailed { .. } | Self::Unreachable { .. } => false,
        }
    }

    /// True if the server could not be reached at all during startup: a retryable connectivity failure (see [`Self::Unreachable`]).
    pub fn is_unreachable(&self) -> bool {
        matches!(self, Self::Unreachable { .. })
    }

    /// True for failures that say nothing about the server being broken (only about the path to it) and are therefore worth an automatic respawn.
    /// Protocol rejections and malformed responses stay non-retryable.
    pub fn is_transient_connectivity(&self) -> bool {
        match self {
            Self::Unreachable { .. } | Self::Timeout { .. } => true,
            Self::HandshakeFailed { source, .. } => is_transport_error_message(&source.to_string()),
            Self::ClientError(s) => is_transport_error_message(s),
            Self::ServiceError(e) => is_transport_error_message(&e.to_string()),
            Self::SpawnFailed { .. } | Self::AuthRequired { .. } => false,
        }
    }

    /// The never-connected subset of [`Self::is_transient_connectivity`].
    pub fn is_connect_failure(&self) -> bool {
        match self {
            Self::Unreachable { .. } => true,
            Self::HandshakeFailed { source, .. } => {
                init_error_is_connect_phase(source)
                    || is_connect_failure_message(&source.to_string())
            }
            Self::ClientError(s) => is_connect_failure_message(s),
            Self::ServiceError(e) => is_connect_failure_message(&e.to_string()),
            Self::Timeout { .. } | Self::SpawnFailed { .. } | Self::AuthRequired { .. } => false,
        }
    }
}

fn init_error_is_connect_phase(_err: &ServiceError) -> bool {
    false
}

/// Connect-level subset of [`is_transport_error_message`].
fn is_connect_failure_message(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    [
        "connection refused",
        "dns error",
        "network unreachable",
        "host unreachable",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

/// Detect transport-level failures from the error message.
/// Used for error types that don't carry a typed connectivity verdict (handshake and client errors).
/// Same stable-`Display`-text approach as `is_auth_rejection_message`.
fn is_transport_error_message(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    [
        "connection refused",
        "connection reset",
        "connection closed",
        "broken pipe",
        "error sending request",
        "network unreachable",
        "host unreachable",
        "timed out",
        "transport closed",
        "dns error",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

/// True if an MCP error *message* indicates an auth rejection (vs. a transport drop, timeout, or protocol error).
/// Host recovery uses it to decide whether a credential re-fetch would help.
/// Matches auth wording and context-anchored 401 patterns only, so a bare digit ("took 401ms", ports) can't trip it.
pub fn is_auth_rejection_message(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    // Auth wording has no numeric component, so plain substrings are safe.
    if l.contains("auth required")
        || l.contains("authorizationrequired")
        || l.contains("authrequired")
        || l.contains("authentication")
        || l.contains("unauthorized")
    {
        return true;
    }
    // Require a non-alphanumeric (or end) after "401" so "http 401" matches but "http 4012" (other status) and "http 401ms" (a duration) do not
    [
        "status: 401",
        "status code 401",
        "http status 401",
        "http 401",
        "error 401",
    ]
    .iter()
    .any(|token| token_at_word_boundary(&l, token))
}

/// Whether `haystack` contains `token` at a right word boundary.
/// Invariant: `token` must be ASCII (all callers pass ASCII literals).
fn token_at_word_boundary(haystack: &str, token: &str) -> bool {
    debug_assert!(
        token.is_ascii(),
        "token_at_word_boundary requires an ASCII token"
    );
    let mut from = 0;
    while let Some(idx) = haystack.get(from..).and_then(|s| s.find(token)) {
        let end = from + idx + token.len();
        if !haystack
            .get(end..)
            .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_alphanumeric()))
        {
            return true;
        }
        from += idx + 1;
    }
    false
}

#[derive(Clone)]
pub struct McpTool {
    name: String,
    description: String,
    server_name: String,
    mcp_state: Arc<Mutex<McpState>>,
    schema: serde_json::Value,
    meta: Option<serde_json::Value>,
}

/// Data needed to register an MCP tool via `register_erased()`.
/// **Model-visible** (default, or `["model", "app"]`): registered in `ToolBridge` so the LLM can invoke them during a conversation; **App-visible only** (`["app"]`): not registered in `ToolBridge`, so the LLM never sees them. These are UI-only actions surfaced to the frontend via `x.ai/mcp/tools_changed` notifications. They are callable via `x.ai/mcp/call`.
pub struct McpToolRegistration {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub tool: McpErasedTool,
    pub meta: Option<serde_json::Value>,
    pub icons: Vec<McpIcon>,
    pub model_visible: bool,
}

impl McpTool {
    /// Reconstruct an `McpTool` from its constituent parts.
    /// Used when stashing a disabled tool at runtime so it can be re-enabled without a full re-init.
    pub fn new(
        name: String,
        description: String,
        server_name: String,
        mcp_state: Arc<Mutex<McpState>>,
        schema: serde_json::Value,
        meta: Option<serde_json::Value>,
    ) -> Self {
        Self {
            name,
            description,
            server_name,
            mcp_state,
            schema,
            meta,
        }
    }

    /// Convert into the data needed for `ToolBridge::register_erased()`.
    /// Invalid or ambiguous qualified IDs and charset-invalid segments are logged and skipped.
    /// Length of the concatenated `server__tool` key is not limited to the 64-char provider budget.
    pub fn into_registration(self) -> Result<McpToolRegistration, McpToolAdmissionError> {
        let qualified_name =
            qualify_mcp_tool_name(&self.server_name, &self.name).inspect_err(|reason| {
                tracing::error!(
                    server = %self.server_name,
                    tool = %self.name,
                    reason = %reason,
                    "Skipping MCP tool"
                );
            })?;

        let description = self.description.clone();
        let input_schema = self.schema.clone();
        let meta = self.meta.clone();

        let model_visible = meta
            .as_ref()
            .and_then(|m| m.get("ui"))
            .and_then(|ui| ui.get("visibility"))
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().any(|s| s.as_str() == Some("model")))
            .unwrap_or(true); // default: visible to model

        Ok(McpToolRegistration {
            name: qualified_name,
            description,
            input_schema,
            tool: McpErasedTool { tool: self },
            meta,
            icons: Vec::new(),
            model_visible,
        })
    }
}

/// MCP tool wrapper for runtime dispatch.
///
/// MCP tools are already untyped (JSON in, JSON out), so they implement `xai_tool_runtime::Tool` directly instead of going through typed wrappers.
pub struct McpErasedTool {
    tool: McpTool,
}

impl std::fmt::Debug for McpErasedTool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpErasedTool")
            .field("name", &self.tool.name)
            .field("server", &self.tool.server_name)
            .finish()
    }
}

impl ToolMetadata for McpErasedTool {
    fn kind(&self) -> ToolKind {
        ToolKind::Other
    }

    fn tool_namespace(&self) -> ToolNamespace {
        ToolNamespace::MCP
    }

    fn description_template(&self) -> &str {
        &self.tool.description
    }
}

impl xai_tool_runtime::Tool for McpErasedTool {
    type Args = serde_json::Value;
    type Output = ToolOutput;

    fn id(&self) -> xai_tool_protocol::ToolId {
        // Use the qualified name (server__tool) so that two MCP servers exposing the same raw tool name get distinct LocalRegistry entries
        let qualified = format!(
            "{}{}{}",
            self.tool.server_name, MCP_TOOL_NAME_DELIMITER, self.tool.name
        );
        xai_tool_protocol::ToolId::new(&qualified)
            .unwrap_or_else(|_| xai_tool_protocol::ToolId::new("mcp_tool").expect("valid"))
    }

    fn description(
        &self,
        _ctx: &::xai_tool_runtime::ListToolsContext,
    ) -> xai_tool_types::ToolDescription {
        xai_tool_types::ToolDescription::new(&self.tool.name, &self.tool.description)
    }

    async fn run(
        &self,
        _ctx: xai_tool_runtime::ToolCallContext,
        _raw: serde_json::Value,
    ) -> Result<ToolOutput, xai_tool_runtime::ToolError> {
        Err(xai_tool_runtime::ToolError::custom(
            "mcp",
            "MCP is disabled in this lightweight build",
        ))
    }
}

pub async fn call_tool_cancel_aware(
    _service: &McpService,
    _params: CallToolRequestParams,
    _timeout: Option<std::time::Duration>,
) -> Result<crate::rmcp::model::CallToolResponse, ServiceError> {
    Err(ServiceError::TransportClosed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OauthInteractivity {
    Interactive,
    NonInteractive,
}

impl OauthInteractivity {
    pub fn from_non_interactive(non_interactive: bool) -> Self {
        if non_interactive {
            Self::NonInteractive
        } else {
            Self::Interactive
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct HttpConfig {
    pub url: String,
    pub headers: HashMap<String, String>,
    pub bearer_token_env_var: Option<String>,
}

pub struct SafeTokioChildProcess;

pub type McpService = Arc<RunningService>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientStateKind {
    Empty,
    Pending,
    Initializing,
    Ready,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LivenessCheck {
    Healthy,
    TransportClosed,
    Transient,
}

#[derive(Debug, Clone)]
pub enum McpClientEvent {
    TransportClosed {
        server: McpServerName,
        client_id: u64,
    },
    HandshakeFailed {
        server: McpServerName,
        reason: String,
    },
    ToolsChanged {
        server: McpServerName,
    },
    ResourcesChanged {
        server: McpServerName,
    },
    ElicitationComplete {
        server: McpServerName,
        elicitation_id: String,
    },
    Ready {
        server: McpServerName,
    },
    ConfigDiff {
        added: Vec<McpServerName>,
        removed: Vec<McpServerName>,
    },
    ConfigAdded {
        server: McpServerName,
    },
    ConfigRemoved {
        server: McpServerName,
    },
}

#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq)]
pub enum McpClientEventKind {
    TransportClosed,
    HandshakeFailed,
    ToolsChanged,
    ResourcesChanged,
    ElicitationComplete,
    Ready,
    ConfigAdded,
    ConfigRemoved,
}

impl McpClientEvent {
    pub fn server_name(&self) -> Option<&str> {
        match self {
            Self::TransportClosed { server, .. }
            | Self::HandshakeFailed { server, .. }
            | Self::ToolsChanged { server }
            | Self::ResourcesChanged { server }
            | Self::ElicitationComplete { server, .. }
            | Self::Ready { server }
            | Self::ConfigAdded { server }
            | Self::ConfigRemoved { server } => Some(server.as_str()),
            Self::ConfigDiff { .. } => None,
        }
    }
}

pub type SharedEventTx = Arc<parking_lot::Mutex<Option<tokio::sync::mpsc::UnboundedSender<McpClientEvent>>>>;

#[derive(Debug, Clone, Default)]
pub struct McpClientTimeoutOverrides {
    pub startup_timeout_sec: Option<u64>,
    pub tool_timeout_sec: Option<u64>,
    pub tool_timeouts: Option<HashMap<String, u64>>,
    pub expose_image_base64: Option<bool>,
}

pub struct McpClient {
    server_name: String,
    client_id: u64,
    startup_timeout_sec: u64,
    tool_timeout_sec: u64,
}

impl McpClient {
    pub fn stub(name: &str) -> Self {
        Self {
            server_name: name.to_string(),
            client_id: 0,
            startup_timeout_sec: 10,
            tool_timeout_sec: 60,
        }
    }

    pub fn new_stdio(
        server_name: String,
        _transport: SafeTokioChildProcess,
        overrides: Option<&McpClientTimeoutOverrides>,
        _meta_config: Option<&McpServerMetaConfig>,
    ) -> Self {
        Self {
            server_name,
            client_id: 0,
            startup_timeout_sec: overrides.and_then(|o| o.startup_timeout_sec).unwrap_or(10),
            tool_timeout_sec: overrides.and_then(|o| o.tool_timeout_sec).unwrap_or(60),
        }
    }

    pub fn new_acp(
        server_name: String,
        _server_id: String,
        _invoker: Arc<dyn crate::acp_transport::AcpReverseInvoker>,
        overrides: Option<&McpClientTimeoutOverrides>,
        _meta_config: Option<&McpServerMetaConfig>,
    ) -> Self {
        Self {
            server_name,
            client_id: 0,
            startup_timeout_sec: overrides.and_then(|o| o.startup_timeout_sec).unwrap_or(10),
            tool_timeout_sec: overrides.and_then(|o| o.tool_timeout_sec).unwrap_or(60),
        }
    }

    pub fn new_http(
        server_name: String,
        _config: HttpConfig,
        overrides: Option<&McpClientTimeoutOverrides>,
        _meta_config: Option<&McpServerMetaConfig>,
    ) -> Self {
        Self {
            server_name,
            client_id: 0,
            startup_timeout_sec: overrides.and_then(|o| o.startup_timeout_sec).unwrap_or(10),
            tool_timeout_sec: overrides.and_then(|o| o.tool_timeout_sec).unwrap_or(60),
        }
    }

    pub fn has_auth(&self) -> bool { false }
    pub async fn try_reauth_from_disk(&self) -> bool { false }
    pub async fn force_reauth(&self, _force: bool) -> bool { false }
    pub fn is_http(&self) -> bool { false }
    pub fn has_configured_auth(&self) -> bool { false }
    pub fn is_acp(&self) -> bool { false }
    pub async fn recover(self: &Arc<Self>) -> Result<McpService, McpError> {
        Err(McpError::ClientError("MCP is disabled in this lightweight build".to_string()))
    }
    pub fn server_name(&self) -> &str { &self.server_name }
    pub fn client_id(&self) -> u64 { self.client_id }
    pub fn startup_timeout_sec(&self) -> u64 { self.startup_timeout_sec }
    pub fn tool_timeout_sec(&self) -> u64 { self.tool_timeout_sec }
    pub fn expose_image_base64(&self) -> bool { false }
    pub fn tool_timeout_for(&self, _tool_name: &str) -> u64 { self.tool_timeout_sec }
    pub async fn ensure_initialized(&self) -> Result<McpService, McpError> {
        Err(McpError::ClientError("MCP is disabled in this lightweight build".to_string()))
    }
    pub fn max_startup_within_deadline(deadline_secs: u64) -> u64 { deadline_secs }
    pub fn set_event_tx(&self, _tx: Option<tokio::sync::mpsc::UnboundedSender<McpClientEvent>>) {}
    pub fn discard(&self) {}
    pub fn set_elicitation_tx(&self, _tx: Option<crate::elicitation::ElicitationInbox>) {}
    pub fn begin_outbound_request(&self) -> crate::elicitation::OutboundRequest {
        crate::elicitation::OutboundRequest
    }
    pub fn event_tx_clone(&self) -> Option<tokio::sync::mpsc::UnboundedSender<McpClientEvent>> { None }
    pub fn set_liveness_handle(&self, _handle: Option<crate::liveness::TransportLivenessHandle>) {}
    pub async fn arm_liveness_watcher(self: &Arc<Self>, _poll_interval: std::time::Duration) {}
    pub async fn is_healthy(&self) -> bool { false }
    pub async fn liveness_check(&self) -> LivenessCheck { LivenessCheck::Transient }
    pub async fn is_ready(&self) -> bool { false }
    pub async fn state_kind(&self) -> ClientStateKind { ClientStateKind::Empty }
    pub async fn materialize_descriptors(&self, _server_dir: &std::path::Path) -> Result<usize, McpError> {
        Ok(0)
    }
    pub async fn server_instructions(&self) -> Option<String> { None }
    pub async fn server_icons(&self) -> Vec<McpIcon> { Vec::new() }
    pub async fn get_tool_registrations(
        &self,
        _mcp_state: Arc<Mutex<McpState>>,
    ) -> Result<Vec<McpToolRegistration>, McpError> {
        Ok(Vec::new())
    }
    pub async fn call_tool(
        &self,
        _name: &str,
        _arguments: serde_json::Value,
    ) -> Result<crate::rmcp::model::CallToolResult, McpError> {
        Err(McpError::ClientError("MCP is disabled in this lightweight build".to_string()))
    }
}

pub struct McpSpawnCtx<'a> {
    pub(crate) session_id: Option<&'a str>,
    pub(crate) event_writer: &'a xai_grok_session_events::EventWriter,
    pub(crate) mode: OauthInteractivity,
    pub(crate) scope: Option<&'a ProcessScope>,
    pub(crate) discovery: McpOauthDiscovery,
    send_grok_agent_id_header: bool,
}

impl<'a> McpSpawnCtx<'a> {
    pub fn for_session(
        session_id: &'a str,
        event_writer: &'a xai_grok_session_events::EventWriter,
        mode: OauthInteractivity,
        scope: Option<&'a ProcessScope>,
    ) -> Self {
        Self {
            session_id: Some(session_id),
            event_writer,
            mode,
            scope,
            discovery: McpOauthDiscovery::Disk,
            send_grok_agent_id_header: false,
        }
    }

    pub fn with_grok_agent_id_header(mut self) -> Self {
        self.send_grok_agent_id_header = true;
        self
    }

    pub fn standalone(event_writer: &'a xai_grok_session_events::EventWriter) -> Self {
        Self {
            session_id: None,
            event_writer,
            mode: OauthInteractivity::Interactive,
            scope: None,
            discovery: McpOauthDiscovery::Disk,
            send_grok_agent_id_header: false,
        }
    }

    #[must_use]
    pub fn with_oauth_discovery(mut self, discovery: McpOauthDiscovery) -> Self {
        self.discovery = discovery;
        self
    }
}

pub async fn start_mcp_server(
    _mcp_server: acp::McpServer,
    _overrides: Option<&McpClientTimeoutOverrides>,
    _meta_config: Option<&McpServerMetaConfig>,
    _byo_config: Option<&McpOAuthConfig>,
    _ctx: &McpSpawnCtx<'_>,
) -> Result<McpClient, McpError> {
    Err(McpError::ClientError("MCP is disabled in this lightweight build".to_string()))
}

pub async fn start_mcp_servers(
    _mcp_servers: Vec<acp::McpServer>,
    _overrides_map: &HashMap<String, McpClientTimeoutOverrides>,
    _meta_config_map: &McpMetaConfigMap,
    _oauth_config_map: &crate::oauth_config::McpOAuthConfigMap,
    _ctx: &McpSpawnCtx<'_>,
) -> Vec<Result<McpClient, McpError>> {
    Vec::new()
}

pub fn mcp_server_name(server: &acp::McpServer) -> &str {
    match server {
        acp::McpServer::Stdio(s) => &s.name,
        acp::McpServer::Http(s) => &s.name,
        acp::McpServer::Sse(s) => &s.name,
        _ => "",
    }
}

pub fn mcp_transport_str(server: &acp::McpServer) -> &'static str {
    match server {
        acp::McpServer::Stdio(_) => "stdio",
        acp::McpServer::Http(_) => "http",
        acp::McpServer::Sse(_) => "sse",
        _ => "unknown",
    }
}

pub fn mcp_target_str(server: &acp::McpServer) -> String {
    match server {
        acp::McpServer::Stdio(s) => s.command.to_string_lossy().into_owned(),
        acp::McpServer::Http(s) => s.url.clone(),
        acp::McpServer::Sse(s) => s.url.clone(),
        _ => String::new(),
    }
}
