//! Disabled span-profile layer stub.

use std::path::PathBuf;
use tracing::Subscriber;
use tracing_subscriber::layer::Layer;
use tracing_subscriber::registry::LookupSpan;

pub const OUT_ENV: &str = "GROK_SPAN_PROFILE_OUT";

pub fn layer<S>(_label: &'static str) -> Box<dyn Layer<S> + Send + Sync>
where
    S: Subscriber + for<'span> LookupSpan<'span> + Send + Sync + 'static,
{
    Box::new(tracing_subscriber::layer::Identity::new())
}

pub fn finalize() -> Option<PathBuf> {
    None
}
