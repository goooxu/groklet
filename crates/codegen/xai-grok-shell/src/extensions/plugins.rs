//! Disabled `x.ai/plugins/*` extension handlers (third-party plugins removed).

use agent_client_protocol as acp;
use xai_hooks_plugins_types::{
    HookStatus, McpStatus, PluginInfo, PluginScope, PluginsListResponse,
};

use crate::agent::MvpAgent;

type ExtResult = Result<acp::ExtResponse, acp::Error>;

pub(crate) fn loaded_plugin_to_info(plugin: &xai_grok_agent::plugins::LoadedPlugin) -> PluginInfo {
    PluginInfo {
        name: plugin.name.clone(),
        id: plugin.id.0.clone(),
        root: plugin.root.display().to_string(),
        scope: PluginScope::User,
        trusted: false,
        enabled: false,
        version: plugin.version.clone(),
        description: plugin.description.clone(),
        skill_count: 0,
        skill_names: Vec::new(),
        agent_count: 0,
        agent_names: Vec::new(),
        hook_status: HookStatus::None,
        hook_count: 0,
        mcp_server_count: 0,
        mcp_status: McpStatus::None,
        marketplace_source: None,
        origin: None,
        conflict: None,
    }
}

pub async fn handle(_agent: &MvpAgent, args: &acp::ExtRequest) -> ExtResult {
    match args.method.as_ref() {
        "x.ai/plugins/list" => super::to_ext_response(Ok::<_, anyhow::Error>(
            PluginsListResponse {
                plugins: Vec::new(),
            },
        )),
        "x.ai/plugins/action" => Err(acp::Error::invalid_params().data(
            "Third-party plugins are disabled in this lightweight local build.",
        )),
        "x.ai/plugins/notify-updates" => {
            super::to_ext_response(Ok::<_, anyhow::Error>(serde_json::json!({ "ok": true })))
        }
        _ => Err(acp::Error::method_not_found()),
    }
}
