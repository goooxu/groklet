//! Disabled metric donation stub (OTLP/Prometheus metric donation stripped).

use crate::server::ToolServer;

#[derive(Debug, Clone, Default)]
pub struct DonatedMetricsSink;

impl DonatedMetricsSink {
    pub fn export_text_exposition(&self, _text: &str, _prefix: &str) -> usize {
        0
    }
}

pub fn active_metrics_sink() -> Option<DonatedMetricsSink> {
    None
}

pub(crate) fn gather_and_send() {}

pub(crate) fn clear_active_exporter() {}

#[derive(Debug, Default)]
pub struct MetricDonationPump;

impl MetricDonationPump {
    pub async fn drain(&self) {}
}

impl ToolServer {
    pub fn metric_donation_reporter(&self, _service_name: impl Into<String>) -> MetricDonationPump {
        MetricDonationPump
    }
}
