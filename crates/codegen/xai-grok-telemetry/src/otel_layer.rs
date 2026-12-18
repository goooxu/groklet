//! Disabled OTEL tracing layer stub.

use tracing_subscriber::registry::LookupSpan;

pub use xai_grok_otel::config::{OtelClientInfo, OtelExporterConfig, OtelLayerConfig};

pub fn build_otel_layer<S>(
    _client: OtelClientInfo,
    _config: OtelLayerConfig,
) -> impl tracing_subscriber::layer::Layer<S>
where
    S: tracing::Subscriber + for<'span> LookupSpan<'span>,
{
    tracing_subscriber::layer::Identity::new()
}

pub fn shutdown_otel() {
    crate::external::shutdown();
}

pub struct OtelGuard;

impl Drop for OtelGuard {
    fn drop(&mut self) {
        shutdown_otel();
    }
}

pub fn otel_guard() -> OtelGuard {
    OtelGuard
}
