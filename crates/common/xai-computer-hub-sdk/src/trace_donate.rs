//! Disabled trace donation stub (`fastrace` & OTLP trace donation stripped).

use crate::server::ToolServer;

#[derive(Debug, Default)]
pub struct HubDonatingReporter;

#[derive(Debug, Default)]
pub struct TraceDonationPump;

impl TraceDonationPump {
    pub async fn drain(&self) {}
}

impl ToolServer {
    pub fn trace_donation_reporter(
        &self,
        _service_name: impl Into<String>,
    ) -> (HubDonatingReporter, TraceDonationPump) {
        (HubDonatingReporter, TraceDonationPump)
    }
}
