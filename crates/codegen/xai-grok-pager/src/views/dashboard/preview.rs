//! Disabled dashboard preview stub.

use indexmap::IndexMap;
use super::state::DashboardState;
use crate::app::agent::AgentId;
use crate::app::agent_view::AgentView;

impl DashboardState {
    pub fn set_preview_enabled(&mut self, _enabled: bool, _agents: &mut IndexMap<AgentId, AgentView>) {}
}
