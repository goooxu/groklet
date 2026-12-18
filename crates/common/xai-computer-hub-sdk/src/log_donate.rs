//! Disabled log donation stub (OTLP log donation stripped).

use tracing_subscriber::Layer;

use crate::server::ToolServer;

pub const TELEMETRY_TARGET: &str = "workspace::telemetry";

#[derive(Debug, Clone, Default)]
pub struct LogDonationSender;

#[derive(Debug, Clone, Default)]
pub struct DonatingLogLayer;

impl DonatingLogLayer {
    pub fn new_inert() -> Self {
        Self
    }

    pub fn activate(&self, _sender: LogDonationSender) {}
}

impl<S: tracing::Subscriber> Layer<S> for DonatingLogLayer {}

pub fn flush_log_layer() {}

#[derive(Debug, Default)]
pub struct LogDonationPump;

impl LogDonationPump {
    pub async fn drain(&self) {}
}

impl ToolServer {
    pub fn log_donation_layer(
        &self,
        _service_name: impl Into<String>,
    ) -> (LogDonationSender, LogDonationPump) {
        (LogDonationSender, LogDonationPump)
    }
}
