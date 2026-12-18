//! Disabled scheduler actor stub (Scheduler tools removed).

#![allow(dead_code, unused_variables)]

use std::collections::HashSet;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::notification::types::ToolNotificationHandle;
use crate::types::resources::SharedResources;

use super::types::{SchedulerClock, SchedulerCommand, SchedulerError, SchedulerSnapshot};

pub struct PendingDurableRemoval;

pub struct SchedulerActor {
    pub(crate) resources: SharedResources,
    pub(crate) resources_persistence: std::sync::Arc<crate::persistence::ResourcesPersistence>,
    pub(crate) notification_handle: ToolNotificationHandle,
    pub(crate) cmd_rx: mpsc::UnboundedReceiver<SchedulerCommand>,
    pub(crate) cancel_token: CancellationToken,
    pub(crate) clock: SchedulerClock,
    pub(crate) pending_removal: Option<PendingDurableRemoval>,
    pub(crate) blocked_expiries: HashSet<String>,
}

impl SchedulerActor {
    pub async fn run(mut self) {
        loop {
            tokio::select! {
                _ = self.cancel_token.cancelled() => break,
                cmd = self.cmd_rx.recv() => {
                    let Some(cmd) = cmd else { break };
                    match cmd {
                        SchedulerCommand::Create { reply, .. } => {
                            let _ = reply.send(Err(SchedulerError::InvalidInterval(
                                "Scheduler is disabled in this lightweight build.".to_string(),
                            )));
                        }
                        SchedulerCommand::Delete { reply, .. } => {
                            let _ = reply.send(Err(SchedulerError::Cancelled));
                        }
                        SchedulerCommand::List { reply } => {
                            let _ = reply.send(SchedulerSnapshot {
                                version: Default::default(),
                                tasks: Vec::new(),
                            });
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}
