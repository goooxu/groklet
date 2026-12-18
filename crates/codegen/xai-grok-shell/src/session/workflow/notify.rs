//! Disabled workflow notification sender stub.

#![allow(dead_code, unused_variables)]

use super::store::WorkflowRunStore;
use super::tracker::WorkflowRunState;
use crate::session::persistence::PersistenceMsg;

#[derive(Clone)]
pub(crate) struct WorkflowNotifySender;

impl WorkflowNotifySender {
    pub(crate) fn new(
        _session_id: agent_client_protocol::SessionId,
        _gateway: xai_acp_lib::AcpAgentGatewaySender,
        _persistence_tx: tokio::sync::mpsc::UnboundedSender<PersistenceMsg>,
        _store: WorkflowRunStore,
    ) -> Self {
        Self
    }

    pub(crate) fn emit(&self, _state: &WorkflowRunState, _elapsed_ms: u64, _active_agents: u32) {}

    pub(crate) fn emit_ephemeral(&self, _state: &WorkflowRunState, _elapsed_ms: u64) {}

    pub(crate) fn broadcast(&self, _runs: &[WorkflowRunState]) {}
}
