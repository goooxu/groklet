use reqwest::header::HeaderMap;

pub fn link_span_to_current(_span: &tracing::Span) {}

pub fn current_traceparent() -> Option<String> {
    None
}

pub fn span_traceparent(_span: &tracing::Span) -> Option<String> {
    None
}

pub fn traceparent_of_span(_span: &tracing::Span) -> Option<String> {
    None
}

pub fn inject_trace_context_into_request(
    builder: reqwest::RequestBuilder,
) -> reqwest::RequestBuilder {
    builder
}

pub fn trace_context_headers() -> HeaderMap {
    HeaderMap::new()
}

pub fn inject_trace_context(_headers: &mut HeaderMap) {}

pub fn span_from_meta_traceparent(
    _meta: &serde_json::Map<String, serde_json::Value>,
) -> tracing::Span {
    tracing::info_span!("acp_dispatch")
}

pub fn link_span_to_meta(_span: &tracing::Span, _meta: &serde_json::Value) -> bool {
    false
}

pub fn link_current_span_to_meta(_meta: &serde_json::Value) {}

pub fn set_parent_from_traceparent(_span: &tracing::Span, _traceparent: &str) -> bool {
    false
}

#[must_use]
pub struct LocalTraceGuard {
    _subscriber: tracing::subscriber::DefaultGuard,
}

pub fn set_local_trace_subscriber() -> LocalTraceGuard {
    let subscriber = tracing::subscriber::set_default(tracing_subscriber::Registry::default());
    LocalTraceGuard {
        _subscriber: subscriber,
    }
}
