//! Disabled workflow request service stub (rejects all launch/control requests).

#![allow(dead_code, unused_variables)]

use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::mpsc;
use xai_grok_tools::implementations::grok_build::workflow::{
    WorkflowLaunchAck, WorkflowLaunchEnvelope,
};

use super::manager::WorkflowManager;

pub(crate) struct RequestServiceOptions {
    pub(crate) manager: Arc<tokio::sync::Mutex<WorkflowManager>>,
    pub(crate) cwd: PathBuf,
    pub(crate) session_dir: PathBuf,
    pub(crate) enabled: bool,
}

pub(crate) fn spawn_request_service(
    mut rx: mpsc::UnboundedReceiver<WorkflowLaunchEnvelope>,
    _options: RequestServiceOptions,
) {
    tokio::spawn(async move {
        while let Some((_req, ack)) = rx.recv().await {
            let _ = ack.send(WorkflowLaunchAck::Rejected {
                code: "workflows_disabled",
                detail: "Local workflows are disabled in this lightweight build.".into(),
            });
        }
    });
}
