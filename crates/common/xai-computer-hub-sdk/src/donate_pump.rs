//! Disabled donation pump stub (OTLP telemetry donation stripped).

use tokio::sync::mpsc;

pub(crate) enum PumpMsg {}

pub(crate) async fn drain_via(_tx: &mpsc::Sender<PumpMsg>) {}
