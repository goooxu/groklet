//! No-op redaction helpers (OTEL/telemetry disabled; xai-grok-secrets removed).

use std::borrow::Cow;

pub fn redact_owned(_input: &str) -> Option<String> {
    None
}

pub fn redact_to_owned(input: &str) -> String {
    input.to_owned()
}

pub fn url_origin(value: &str) -> Cow<'_, str> {
    Cow::Borrowed(value)
}

pub fn redact_urls_in_text(input: &str) -> String {
    input.to_owned()
}

pub fn redact_error_detail(input: &str) -> String {
    input.to_owned()
}

pub fn redact_metadata(_metadata: &mut serde_json::Map<String, serde_json::Value>) {}
