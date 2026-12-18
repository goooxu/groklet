//! Managed connectors exist only via the gateway catalog (`GET /v1/mcp/tools/list`), not as injected `grok_com_*` HTTP servers.

pub use xai_grok_shell_session_support::managed_mcp::*;

use std::collections::HashMap;

use agent_client_protocol as acp;
use xai_grok_config::mcp_servers::{McpServerOrigin, SessionMcpTier};
use xai_grok_workspace::permission::resolution::{
    McpBlockReason, McpSubject, McpVerdict, PolicySubjectOrigin,
};

pub(crate) use xai_grok_config::mcp_servers::{admit_client_mcp_servers, mcp_server_name};

pub(crate) fn merge_managed_mcp_servers(
    client_mcp_servers: Vec<acp::McpServer>,
    cwd: &std::path::Path,
    plugin_registry: Option<&xai_grok_agent::plugins::PluginRegistry>,
    compat: &xai_grok_tools::types::compat::CompatConfig,
) -> Vec<acp::McpServer> {
    merge_managed_mcp_servers_with_policy(client_mcp_servers, cwd, plugin_registry, compat)
        .into_iter()
        .filter(|s| s.disabled_reason.is_none())
        .map(|s| s.server)
        .collect()
}

/// Returns `true` if the command was enqueued (session still alive).
pub(crate) fn merge_and_send_managed_mcp_update(
    cmd_tx: &tokio::sync::mpsc::UnboundedSender<crate::session::SessionCommand>,
    cwd: &std::path::Path,
    initial_client_mcp_servers: Vec<acp::McpServer>,
    plugin_registry: Option<&xai_grok_agent::plugins::PluginRegistry>,
    compat: &xai_grok_tools::types::compat::CompatConfig,
) -> bool {
    let merged =
        merge_managed_mcp_servers(initial_client_mcp_servers, cwd, plugin_registry, compat);
    let (tx, _rx) = tokio::sync::oneshot::channel();
    cmd_tx
        .send(crate::session::SessionCommand::UpdateMcpServers {
            mcp_servers: merged,
            client_seed: None,
            respond_to: tx,
        })
        .is_ok()
}

pub(crate) fn merge_managed_mcp_servers_with_policy(
    client_mcp_servers: Vec<acp::McpServer>,
    cwd: &std::path::Path,
    plugin_registry: Option<&xai_grok_agent::plugins::PluginRegistry>,
    compat: &xai_grok_tools::types::compat::CompatConfig,
) -> Vec<McpServerWithPolicy> {
    merge_managed_mcp_servers_with_policy_from(
        client_mcp_servers,
        cwd,
        plugin_registry,
        compat,
        xai_grok_workspace::permission::resolution::managed_settings(),
    )
}

/// Test seam: `managed_settings()` is a `OnceLock`, so tests inject a constructed policy here.
fn merge_managed_mcp_servers_with_policy_from(
    client_mcp_servers: Vec<acp::McpServer>,
    cwd: &std::path::Path,
    plugin_registry: Option<&xai_grok_agent::plugins::PluginRegistry>,
    compat: &xai_grok_tools::types::compat::CompatConfig,
    ms: &xai_grok_workspace::permission::resolution::ManagedSettings,
) -> Vec<McpServerWithPolicy> {
    let project = crate::agent::folder_trust::project_scoped_mcp_names(cwd);
    let resolved = {
        let _mcp_merge_timer = crate::instrumentation::timer("mcp_merge_managed");
        xai_grok_config::mcp_servers::resolve_session_mcp_servers(
            &crate::util::config::mcp_server_sources(cwd, compat, "merge_managed_mcp_servers"),
            &plugin_mcp_servers(plugin_registry),
            client_mcp_servers,
        )
    };
    let merged: Vec<(acp::McpServer, McpSubject)> = resolved
        .into_iter()
        .map(|entry| {
            let subject =
                mcp_subject_for_tier(mcp_server_name(&entry.server), entry.tier, &project);
            (entry.server, subject)
        })
        .collect();

    let disabled = crate::util::config::disabled_mcp_server_names(cwd);
    let merged = crate::agent::folder_trust::filter_untrusted_project_mcp_with(
        cwd,
        merged,
        &project,
        |(server, _)| mcp_server_name(server),
    );
    apply_mcp_server_policy(merged, &disabled, ms)
}

pub(crate) fn mcp_subject(
    server: &acp::McpServer,
    origin: &McpServerOrigin,
    project_names: &std::collections::HashSet<String>,
) -> McpSubject {
    mcp_subject_for_tier(
        mcp_server_name(server),
        SessionMcpTier::from(origin),
        project_names,
    )
}

/// The only origin classifier for the merge, discovery, and the agent pool. A project-claimed
/// name classifies foreign even from a native tier (fail closed).
pub(crate) fn mcp_subject_for_tier(
    server_name: &str,
    tier: SessionMcpTier,
    project_names: &std::collections::HashSet<String>,
) -> McpSubject {
    let project_scoped = project_names.contains(server_name);
    let origin = match tier {
        SessionMcpTier::Native if !project_scoped => PolicySubjectOrigin::GrokNative,
        SessionMcpTier::Native | SessionMcpTier::Foreign => PolicySubjectOrigin::Foreign,
    };
    McpSubject {
        origin,
        project_scoped,
    }
}

fn dropped_by_project_pin(
    ms: &xai_grok_workspace::permission::resolution::ManagedSettings,
    server: &acp::McpServer,
    subject: McpSubject,
) -> bool {
    if ms.mcp_project_pin_block(server, subject).is_none() {
        return false;
    }
    tracing::warn!(
        server = %mcp_server_name(server),
        source = %ms
            .project_mcp
            .source()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        "project-level MCP disabled by managed policy (enableAllProjectMcpServers = false)"
    );
    true
}

pub(crate) struct McpServerWithPolicy {
    pub server: acp::McpServer,
    pub disabled_reason: Option<McpBlockReason>,
}

/// The documented admin signal for a policy-dropped server. It also goes to the always-on
/// unified.jsonl because tracing alone reaches no file in a default run.
fn log_policy_block(name: &str, reason: &McpBlockReason) {
    tracing::warn!(
        name,
        reason = %reason,
        "MCP server blocked by managed settings policy"
    );
    xai_grok_telemetry::unified_log::warn(
        "MCP server blocked by managed settings policy",
        None,
        Some(serde_json::json!({ "server": name, "reason": reason.to_string() })),
    );
}

fn apply_mcp_server_policy(
    merged: Vec<(acp::McpServer, McpSubject)>,
    disabled: &std::collections::HashSet<String>,
    ms: &xai_grok_workspace::permission::resolution::ManagedSettings,
) -> Vec<McpServerWithPolicy> {
    merged
        .into_iter()
        .filter_map(|(server, subject)| {
            if disabled.contains(mcp_server_name(&server)) {
                return None;
            }
            if dropped_by_project_pin(ms, &server, subject) {
                return None;
            }
            match ms.mcp_verdict(&server, subject) {
                McpVerdict::Blocked(reason) => {
                    log_policy_block(mcp_server_name(&server), &reason);
                    Some(McpServerWithPolicy {
                        server,
                        disabled_reason: Some(reason),
                    })
                }
                McpVerdict::Allowed => Some(McpServerWithPolicy {
                    server,
                    disabled_reason: None,
                }),
            }
        })
        .collect()
}

/// Without this gate `x.ai/mcp/call` would spawn policy-blocked servers from the session-less pool.
pub(crate) fn filter_policy_blocked_agent_mcp(
    servers: Vec<acp::McpServer>,
    cwd: &std::path::Path,
) -> Vec<acp::McpServer> {
    let servers = drop_config_disabled_mcp(servers, cwd);
    if servers.is_empty() {
        return servers;
    }
    let toml_servers: HashMap<String, acp::McpServer> =
        crate::util::config::load_mcp_servers_toml_only(cwd)
            .into_iter()
            .map(|s| (mcp_server_name(&s).to_owned(), s))
            .collect();
    filter_policy_blocked_agent_mcp_with(
        servers,
        &toml_servers,
        &crate::agent::folder_trust::project_scoped_mcp_names(cwd),
        xai_grok_workspace::permission::resolution::managed_settings(),
    )
}

fn drop_config_disabled_mcp(
    servers: Vec<acp::McpServer>,
    cwd: &std::path::Path,
) -> Vec<acp::McpServer> {
    if servers.is_empty() {
        return servers;
    }
    let disabled = crate::util::config::disabled_mcp_server_names(cwd);
    servers
        .into_iter()
        .filter(|s| !disabled.contains(mcp_server_name(s)))
        .collect()
}

fn filter_policy_blocked_agent_mcp_with(
    servers: Vec<acp::McpServer>,
    toml_servers: &HashMap<String, acp::McpServer>,
    project_names: &std::collections::HashSet<String>,
    ms: &xai_grok_workspace::permission::resolution::ManagedSettings,
) -> Vec<acp::McpServer> {
    servers
        .into_iter()
        .filter(|server| {
            let name = mcp_server_name(server);
            // Name ownership alone is not enough: a squatted TOML name stays foreign (fail closed).
            let tier = if toml_servers.get(name).is_some_and(|disk| {
                xai_grok_config::mcp_servers::mcp_server_definitions_equal(disk, server)
            }) {
                SessionMcpTier::Native
            } else {
                SessionMcpTier::Foreign
            };
            let subject = mcp_subject_for_tier(name, tier, project_names);
            if dropped_by_project_pin(ms, server, subject) {
                return false;
            }
            match ms.mcp_verdict(server, subject) {
                McpVerdict::Allowed => true,
                McpVerdict::Blocked(reason) => {
                    log_policy_block(name, &reason);
                    false
                }
            }
        })
        .collect()
}

/// The only reasons-map assembly for doctor and `mcp/list`, so CLI verdicts cannot drift from the merge.
pub(crate) fn mcp_blocked_reasons<'a>(
    definitions: impl IntoIterator<Item = (&'a str, &'a acp::McpServer, McpSubject)>,
    ms: &xai_grok_workspace::permission::resolution::ManagedSettings,
) -> HashMap<String, McpBlockReason> {
    let mut out = HashMap::new();
    for (name, server, subject) in definitions {
        if let McpVerdict::Blocked(reason) = ms.mcp_verdict(server, subject) {
            out.entry(name.to_string()).or_insert(reason);
        }
    }
    out
}

pub(crate) fn merge_managed_mcp_servers_sourced(
    cwd: &std::path::Path,
    plugin_registry: Option<&xai_grok_agent::plugins::PluginRegistry>,
    compat: &xai_grok_tools::types::compat::CompatConfig,
) -> Vec<(acp::McpServer, McpServerOrigin)> {
    let _mcp_merge_timer = crate::instrumentation::timer("mcp_merge_managed");
    xai_grok_config::mcp_servers::load_mcp_servers_with_origin(
        &crate::util::config::mcp_server_sources(cwd, compat, "merge_managed_mcp_servers_sourced"),
        &plugin_mcp_servers(plugin_registry),
    )
}

#[derive(Clone, Copy)]
pub(crate) struct McpDiscoveryInputs<'a> {
    pub cwd: &'a std::path::Path,
    pub plugin_registry: Option<&'a xai_grok_agent::plugins::PluginRegistry>,
    pub compat: &'a xai_grok_tools::types::compat::CompatConfig,
}

pub(crate) fn discover_mcp_definitions_ignoring_disable(
    inputs: &McpDiscoveryInputs<'_>,
) -> HashMap<String, (acp::McpServer, McpSubject)> {
    use crate::util::config::{
        McpEnabledFilter, load_mcp_preferences, load_mcp_server_configs_with_project,
        materialize_mcp_config,
    };

    let cwd = inputs.cwd;
    let plugin_registry = inputs.plugin_registry;
    let compat = inputs.compat;

    let preferences = load_mcp_preferences().file();
    let sub = &crate::config::expand_env_vars_in_string;
    let toml_claimed = crate::util::config::all_toml_mcp_server_names(cwd);

    let project = crate::agent::folder_trust::project_scoped_mcp_names(cwd);
    let mut by_name: HashMap<String, (acp::McpServer, McpSubject)> = HashMap::new();
    for (name, (config, scope)) in load_mcp_server_configs_with_project(cwd) {
        let Some(transport) =
            materialize_mcp_config(&name, config, &preferences, sub, McpEnabledFilter::Ignore)
        else {
            continue;
        };
        let tier = if scope == crate::util::config::MCP_SCOPE_PROJECT {
            SessionMcpTier::Foreign
        } else {
            SessionMcpTier::Native
        };
        let subject = mcp_subject_for_tier(&name, tier, &project);
        by_name.insert(name, (transport, subject));
    }
    for (server, origin) in xai_grok_config::mcp_servers::non_toml_mcp_servers_with_origin(
        &crate::util::config::mcp_server_sources(
            cwd,
            compat,
            "discover_mcp_definitions_ignoring_disable",
        ),
        &plugin_mcp_servers(plugin_registry),
        &toml_claimed,
    ) {
        let subject = mcp_subject(&server, &origin, &project);
        by_name
            .entry(mcp_server_name(&server).to_owned())
            .or_insert((server, subject));
    }

    let entries: Vec<(acp::McpServer, McpSubject)> = by_name.into_values().collect();
    let entries = crate::agent::folder_trust::filter_untrusted_project_mcp_with(
        cwd,
        entries,
        &project,
        |(server, _)| mcp_server_name(server),
    );
    // Project-pinned definitions stay: consumers gate through `mcp_verdict`, whose ProjectPin leg
    // names the pinning source. Dropping them would report "not found in config".
    entries
        .into_iter()
        .map(|(server, subject)| (mcp_server_name(&server).to_owned(), (server, subject)))
        .collect()
}

fn plugin_mcp_servers(
    plugin_registry: Option<&xai_grok_agent::plugins::PluginRegistry>,
) -> Vec<xai_grok_config::mcp_servers::PluginMcpServers> {
    let Some(registry) = plugin_registry else {
        return Vec::new();
    };
    registry
        .active_plugins()
        .into_iter()
        .map(crate::util::config::plugin_mcp_servers)
        .collect()
}

pub(crate) fn collect_plugin_oauth_configs(
    plugin_registry: Option<&xai_grok_agent::plugins::PluginRegistry>,
) -> crate::util::config::McpOAuthConfigMap {
    xai_grok_config::mcp_servers::plugin_oauth_configs(&plugin_mcp_servers(plugin_registry))
}

pub(crate) fn merge_plugin_oauth_into(
    oauth_config_map: &mut crate::util::config::McpOAuthConfigMap,
    plugin_oauth: crate::util::config::McpOAuthConfigMap,
    toml_mcp_names: &std::collections::HashSet<String>,
) {
    for (name, cfg) in plugin_oauth {
        if toml_mcp_names.contains(&name) {
            continue;
        }
        oauth_config_map.insert(name, cfg);
    }
}

