//! Disabled workflow manager stub (workflows removed).

#![allow(dead_code, unused_variables)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::{mpsc, oneshot};
use xai_grok_sampling_types::ReasoningEffort;
use xai_grok_tools::implementations::grok_build::workflow::WorkflowControl;

use super::WorkflowOutcome;
use super::host_service::TelemetryHook;
use super::notify::WorkflowNotifySender;
use super::registry::ResolvedWorkflow;
use super::store::WorkflowRunStore;
use super::tracker::{WorkflowRunState, WorkflowRunStatus, WorkflowTracker};
use crate::agent::remote_config::task_model_policy::LatchedTaskModelSelection;

pub(crate) const WORKFLOW_MAX_ACTIVE_RUNS_PER_SESSION: usize = 4;
pub(crate) const WORKFLOW_DEFAULT_AGENT_BUDGET: u64 = super::DEFAULT_AGENT_BUDGET;

pub(crate) struct LaunchSpec {
    pub objective: String,
    pub args: serde_json::Value,
    pub agent_budget: Option<u64>,
    pub effort: Option<ReasoningEffort>,
    pub resume_run_id: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum LaunchError {
    #[error("local workflows are disabled in this lightweight build")]
    Disabled,
    #[error("workflow run not found: {0}")]
    UnknownRun(String),
    #[error("journal error: {0}")]
    Journal(String),
    #[error("workflow store error: {0}")]
    Store(String),
    #[error("run is not resumable (status: {0})")]
    NotResumable(String),
    #[error("run is budget-limited at {used} of {limit} agents")]
    BudgetNotRaised { used: u64, limit: u64 },
    #[error("too many active workflow runs")]
    TooManyActiveRuns,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ControlError {
    #[error("no workflow run in this session matches '{0}'")]
    UnknownRun(String),
    #[error("run '{name}' is {} and cannot be controlled", status.as_ref())]
    NotApplicable {
        name: String,
        status: WorkflowRunStatus,
        control: WorkflowControl,
    },
}

pub(crate) struct WorkflowManager {
    tracker: Arc<parking_lot::Mutex<WorkflowTracker>>,
}

impl WorkflowManager {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        _session_id: String,
        _session_dir: Option<PathBuf>,
        _cwd: PathBuf,
        tracker: Arc<parking_lot::Mutex<WorkflowTracker>>,
        _active_work: Arc<std::sync::atomic::AtomicUsize>,
        _store: WorkflowRunStore,
        _notify: WorkflowNotifySender,
        _subagent_event_tx: mpsc::UnboundedSender<
            xai_grok_tools::implementations::grok_build::task::types::SubagentEvent,
        >,
        _telemetry: TelemetryHook,
        _session_cmd_tx: mpsc::UnboundedSender<crate::session::commands::SessionCommand>,
        _templates: HashMap<String, String>,
        _max_concurrent_agents: usize,
        _task_model_selection: LatchedTaskModelSelection,
    ) -> Self {
        Self { tracker }
    }

    pub(crate) fn tracker(&self) -> Arc<parking_lot::Mutex<WorkflowTracker>> {
        Arc::clone(&self.tracker)
    }

    pub(crate) fn launch(
        &mut self,
        _resolved: ResolvedWorkflow,
        _spec: LaunchSpec,
    ) -> Result<(String, oneshot::Receiver<WorkflowOutcome>), LaunchError> {
        Err(LaunchError::Disabled)
    }

    pub(crate) fn pause(&mut self, _run_id: &str) -> bool {
        false
    }

    pub(crate) fn cancel(&mut self, _run_id: &str) -> bool {
        false
    }

    pub(crate) fn control_run(
        &mut self,
        key: &str,
        _control: WorkflowControl,
    ) -> Result<WorkflowRunState, ControlError> {
        Err(ControlError::UnknownRun(key.to_owned()))
    }

    pub(crate) async fn cancel_all_and_drain(
        &mut self,
        _timeout: std::time::Duration,
    ) -> Result<(), Vec<String>> {
        Ok(())
    }

    pub(crate) fn script_copy_for(&self, _run_id: &str) -> Option<String> {
        None
    }

    pub(crate) fn script_copy_path(&self, _run_id: &str) -> Option<PathBuf> {
        None
    }

    pub(crate) fn args_copy_for(&self, _run_id: &str) -> serde_json::Value {
        serde_json::Value::Null
    }
}
