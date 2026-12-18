//! Pure resolution of the external OTEL stream config: no I/O besides reading env vars.
//! The shell resolves the startup value once and passes the resolved struct to [`crate::external::init`].
//! The `[telemetry]` `otel_*` config keys are layered under the env vars.
//!
//! Activation requires a **double opt-in**: `GROK_EXTERNAL_OTEL=1` plus a real exporter in `OTEL_METRICS_EXPORTER` or `OTEL_LOGS_EXPORTER`.
//! The master switch alone enables nothing; the exporter vars alone enable nothing.

use std::time::Duration;

/// OTLP transport/protocol for external exporters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OtlpTransport {
    /// OTLP over HTTP with protobuf bodies.
    #[default]
    HttpProtobuf,
    /// OTLP over gRPC/protobuf.
    Grpc,
}

impl OtlpTransport {
    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "http/protobuf" | "http-protobuf" | "http" => Some(Self::HttpProtobuf),
            "grpc" => Some(Self::Grpc),
            "" => Some(Self::HttpProtobuf),
            _ => None,
        }
    }

    pub fn as_protocol_str(self) -> &'static str {
        match self {
            Self::HttpProtobuf => "http/protobuf",
            Self::Grpc => "grpc",
        }
    }
}

/// Master switch env var.
/// Deliberately *not* `GROK_ENABLE_TELEMETRY`: that is a word-order typo away from `GROK_TELEMETRY_ENABLED` (product events/Mixpanel mode).
/// The two vars control data flowing in opposite directions (to xAI vs. to the customer's collector).
pub const ENV_MASTER_SWITCH: &str = "GROK_EXTERNAL_OTEL";

/// Exporter selection for one signal (`OTEL_METRICS_EXPORTER` / `OTEL_LOGS_EXPORTER`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExporterSelection {
    /// No exporter: the signal is not produced.
    #[default]
    None,
    /// OTLP to the configured endpoint using [`OtlpTransport`].
    Otlp,
    /// Redacted records printed to **stderr** (debugging).
    /// Stdout protocol channels (headless/stream-JSON) are never touched.
    Console,
}

impl ExporterSelection {
    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "otlp" => Some(Self::Otlp),
            "console" => Some(Self::Console),
            "none" | "" => Some(Self::None),
            _ => None,
        }
    }

    /// `true` for any selection that produces output.
    pub fn is_active(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Content gates (additive opt-ins; default off).
/// They may only **tighten** post-init: a remote policy can force them off, never on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContentGates {
    /// `OTEL_LOG_USER_PROMPTS=1`: prompt text on `grok_code.user_prompt` (60 KB cap, secret-scrubbed).
    pub log_user_prompts: bool,
    /// `OTEL_LOG_TOOL_DETAILS=1`: gated tool params preview / full paths / verbatim
    /// MCP, skill, and plugin names. Does **not** include full bodies.
    pub log_tool_details: bool,
    /// `OTEL_LOG_ASSISTANT_RESPONSES`: gated `response` on
    /// `grok_code.assistant_response`. Unset follows `log_user_prompts`;
    /// explicit `0` keeps responses redacted while prompts stay on.
    pub log_assistant_responses: bool,
    /// `OTEL_LOG_TOOL_CONTENT=1`: full bodies (`tool_input`, `tool_output`,
    /// `full_command`, failure `error_message`). Default off. Does **not**
    /// follow details — CONTENT without DETAILS is valid.
    pub log_tool_content: bool,
}

/// Delta vs. cumulative metric temporality (`OTEL_EXPORTER_OTLP_METRICS_TEMPORALITY_PREFERENCE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TemporalityPreference {
    #[default]
    Delta,
    Cumulative,
}

/// Identity of the binary emitting external telemetry; becomes resource attributes.
/// The caller (pager/shell) fills it in at init.
#[derive(Debug, Clone, Default)]
pub struct ExternalClientInfo {
    /// Engine build (version and commit), exported as `service.version`.
    pub service_version: String,
    /// Front-end client version, exported as `client.version`.
    pub client_version: String,
    /// How the session was launched (`cli`/`headless`/`agent`), exported as `app.entrypoint`.
    pub app_entrypoint: String,
}

/// Resolution layers it *under* the env vars. The field names here are internal; users write `otel_enabled`,
/// `otel_metrics_exporter`, and so on (see [`crate::config::TelemetryConfig`]). There is deliberately no `headers` key:
/// collector auth comes from the `OTEL_EXPORTER_OTLP_HEADERS` env var only. That keeps collector tokens off disk.
#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct ExternalOtelFileConfig {
    /// Mirrors `GROK_EXTERNAL_OTEL` (env wins).
    pub enabled: Option<bool>,
    /// `otlp` | `console` | `none`.
    pub metrics_exporter: Option<String>,
    /// `otlp` | `console` | `none`.
    pub logs_exporter: Option<String>,
    /// OTLP base endpoint (`/v1/logs`, `/v1/metrics` appended per spec for HTTP).
    pub endpoint: Option<String>,
    /// `http/protobuf` | `grpc`.
    pub protocol: Option<String>,
    pub certificate: Option<String>,
    pub client_certificate: Option<String>,
    pub client_key: Option<String>,
    /// Content gate (admins can pin this to `false` via requirements).
    pub log_user_prompts: Option<bool>,
    /// Content gate (admins can pin this to `false` via requirements).
    pub log_tool_details: Option<bool>,
    /// Content gate. Unset follows `log_user_prompts`.
    pub log_assistant_responses: Option<bool>,
    /// Content gate for full tool/MCP bodies. Default off; does not follow details.
    pub log_tool_content: Option<bool>,
    /// `OTEL_EXPORTER_OTLP_TIMEOUT` (ms), as a decimal string.
    pub timeout: Option<String>,
    /// `OTEL_METRIC_EXPORT_INTERVAL` (ms), as a decimal string.
    pub metric_export_interval: Option<String>,
    pub logs_endpoint: Option<String>,
    pub metrics_endpoint: Option<String>,
    pub logs_protocol: Option<String>,
    pub metrics_protocol: Option<String>,
    pub logs_certificate: Option<String>,
    pub metrics_certificate: Option<String>,
    pub logs_client_certificate: Option<String>,
    pub logs_client_key: Option<String>,
    pub metrics_client_certificate: Option<String>,
    pub metrics_client_key: Option<String>,
    /// `OTEL_METRICS_INCLUDE_SESSION_ID`.
    pub include_session_id: Option<bool>,
}

/// Returned by [`ExternalOtelConfig::resolve`] only when the double opt-in is satisfied.
/// `None` means the module is never constructed (zero allocation, zero threads, zero sockets).
#[derive(Debug, Clone)]
pub struct ExternalOtelConfig {
    pub metrics_exporter: ExporterSelection,
    pub logs_exporter: ExporterSelection,
    pub logs_transport: OtlpTransport,
    pub metrics_transport: OtlpTransport,
    /// Resolved logs endpoint (full `…/v1/logs` for HTTP; collector origin for gRPC).
    pub logs_endpoint: String,
    /// Resolved metrics endpoint (full `…/v1/metrics` for HTTP; collector origin for gRPC).
    pub metrics_endpoint: String,
    /// Customer collector headers for log exports, parsed from `OTEL_EXPORTER_OTLP_HEADERS` plus `OTEL_EXPORTER_OTLP_LOGS_HEADERS`.
    /// These are the **only** headers the external log exporter ever sends.
    pub logs_headers: Vec<(String, String)>,
    /// Customer collector headers for metric exports, parsed from `OTEL_EXPORTER_OTLP_HEADERS` plus `OTEL_EXPORTER_OTLP_METRICS_HEADERS`.
    /// These are the **only** headers the external metric exporter ever sends.
    pub metrics_headers: Vec<(String, String)>,
    /// PEM file with additional trusted CA certificate(s) for verifying the logs collector, additive to the default roots.
    /// `OTEL_EXPORTER_OTLP_LOGS_CERTIFICATE` overrides `OTEL_EXPORTER_OTLP_CERTIFICATE`.
    pub logs_ca_certificate: Option<String>,
    /// Same for the metrics collector; `OTEL_EXPORTER_OTLP_METRICS_CERTIFICATE` overrides `OTEL_EXPORTER_OTLP_CERTIFICATE`.
    pub metrics_ca_certificate: Option<String>,
    pub logs_client_certificate: Option<String>,
    pub logs_client_key: Option<String>,
    pub metrics_client_certificate: Option<String>,
    pub metrics_client_key: Option<String>,
    /// `OTEL_EXPORTER_OTLP_TIMEOUT` (ms). Default 10 s.
    pub timeout: Duration,
    /// `OTEL_BLRP_EXPORT_TIMEOUT` (ms). Bounds each log export; falls back to [`Self::timeout`].
    pub logs_export_timeout: Duration,
    /// `OTEL_METRIC_EXPORT_INTERVAL` (ms). Default 60 s.
    pub metric_export_interval: Duration,
    /// `OTEL_BLRP_SCHEDULE_DELAY` (spec name, wins) / `OTEL_LOGS_EXPORT_INTERVAL` (compatibility alias). Default 5 s.
    pub logs_export_interval: Duration,
    pub gates: ContentGates,
    pub temporality: TemporalityPreference,
    /// `OTEL_METRICS_INCLUDE_SESSION_ID` (default on): `session.id` on metrics (cardinality opt-out).
    pub include_session_id_on_metrics: bool,
    /// `OTEL_METRICS_INCLUDE_VERSION` (default off): `app.version` on metrics.
    pub include_version_on_metrics: bool,
    /// Resource identity, filled by the caller at init.
    pub client: ExternalClientInfo,
    /// Set by the shell when the **internal** firehose resolved its endpoint/headers from `OTEL_EXPORTER_OTLP_*` (the deprecated fallback).
    /// [`crate::external::init`] refuses to activate when true, so the same vars can never feed both the internal and the external exporters.
    pub internal_pipeline_consumed_otel_vars: bool,
    /// Which layer supplied the master switch (`"env"` | `"config"`), for the internal adoption meta-event.
    /// `remote` is not a possible startup source (init reads env and local config only).
    pub enabled_source: &'static str,
}

fn env_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" | "" => Some(false),
        _ => None,
    }
}

fn parse_ms(raw: Option<String>, default: Duration) -> Duration {
    raw.and_then(|s| s.trim().parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or(default)
}

/// Parse `k=v,k2=v2` header lists (OTLP env spec); blank keys are skipped.
pub fn parse_header_list(raw: &str) -> Vec<(String, String)> {
    raw.split(',')
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            let k = k.trim();
            (!k.is_empty()).then(|| (k.to_string(), v.trim().to_string()))
        })
        .collect()
}

/// OTLP HTTP default base endpoint per spec.
const DEFAULT_OTLP_HTTP_BASE: &str = "http://localhost:4318";
/// OTLP gRPC default endpoint per spec.
const DEFAULT_OTLP_GRPC_ENDPOINT: &str = "http://localhost:4317";

fn resolve_client_identity(
    signal: &str,
    certificate: Option<String>,
    key: Option<String>,
    cert_source: &str,
    key_source: &str,
) -> (Option<String>, Option<String>) {
    match (certificate, key) {
        (Some(cert), Some(key)) => (Some(cert), Some(key)),
        (None, None) => (None, None),
        (Some(_), None) => {
            tracing::warn!(
                signal,
                source = cert_source,
                "external otel: client certificate set without matching client key; \
                 mTLS identity ignored for this signal"
            );
            (None, None)
        }
        (None, Some(_)) => {
            tracing::warn!(
                signal,
                source = key_source,
                "external otel: client key set without matching client certificate; \
                 mTLS identity ignored for this signal"
            );
            (None, None)
        }
    }
}

/// Resolve a cert/key pair where the upper layer (env) is atomic over the lower layer (file or base).
/// A half-set upper layer never crosses with the lower layer's complementary path.
fn resolve_identity_layer(
    signal: &str,
    upper_certificate: Option<String>,
    upper_key: Option<String>,
    upper_cert_source: &str,
    upper_key_source: &str,
    lower_certificate: Option<String>,
    lower_key: Option<String>,
    lower_cert_source: &str,
    lower_key_source: &str,
) -> (Option<String>, Option<String>) {
    let upper_any = upper_certificate.is_some() || upper_key.is_some();
    if upper_any {
        let upper_partial = upper_certificate.is_some() ^ upper_key.is_some();
        let lower_complete = lower_certificate.is_some() && lower_key.is_some();
        // A single leftover upper-layer variable must not silently discard a complete managed/base pair: the only symptom is an empty collector
        if upper_partial && lower_complete {
            let set_source = if upper_certificate.is_some() {
                upper_cert_source
            } else {
                upper_key_source
            };
            tracing::warn!(
                signal,
                set = set_source,
                discarded_cert = lower_cert_source,
                discarded_key = lower_key_source,
                "external otel: half-set upper identity discards complete lower-layer \
                 mTLS pair; mTLS identity ignored for this signal"
            );
            return (None, None);
        }
        return resolve_client_identity(
            signal,
            upper_certificate,
            upper_key,
            upper_cert_source,
            upper_key_source,
        );
    }
    resolve_client_identity(
        signal,
        lower_certificate,
        lower_key,
        lower_cert_source,
        lower_key_source,
    )
}

fn resolve_signal_endpoint(
    signal_specific: Option<String>,
    base: Option<&str>,
    path: &str,
    transport: OtlpTransport,
) -> String {
    if let Some(full) = signal_specific.filter(|s| !s.trim().is_empty()) {
        return full.trim().trim_end_matches('/').to_string();
    }
    let default_base = match transport {
        OtlpTransport::HttpProtobuf => DEFAULT_OTLP_HTTP_BASE,
        OtlpTransport::Grpc => DEFAULT_OTLP_GRPC_ENDPOINT,
    };
    let base = base
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(default_base)
        .trim()
        .trim_end_matches('/');
    match transport {
        OtlpTransport::HttpProtobuf => format!("{base}/{path}"),
        OtlpTransport::Grpc => base.to_owned(),
    }
}

impl ExternalOtelConfig {
    /// Resolve from process env layered over the optional `[telemetry]` `otel_*` config-file layer.
    /// Returns `None` unless the double opt-in is satisfied (master switch and at least one real exporter) and the transport is supported.
    pub fn resolve(file: Option<&ExternalOtelFileConfig>) -> Option<Self> {
        Self::resolve_with(|name| std::env::var(name).ok(), file)
    }

    /// Testable resolution core: `getenv` abstracts `std::env::var` so tests don't race on process-global env state.
    pub fn resolve_with(
        getenv: impl Fn(&str) -> Option<String>,
        file: Option<&ExternalOtelFileConfig>,
    ) -> Option<Self> {
        // Master switch: env wins over the config file; default off
        let (enabled, enabled_source) =
            match getenv(ENV_MASTER_SWITCH).as_deref().and_then(env_bool) {
                Some(v) => (v, "env"),
                None => match file.and_then(|f| f.enabled) {
                    Some(v) => (v, "config"),
                    None => (false, "env"),
                },
            };
        if !enabled {
            return None;
        }

        let select = |env_name: &str, file_value: Option<&str>| -> ExporterSelection {
            let raw = getenv(env_name).or_else(|| file_value.map(str::to_owned));
            match raw.as_deref().map(ExporterSelection::parse) {
                Some(Some(sel)) => sel,
                Some(None) => {
                    tracing::warn!(
                        var = env_name,
                        "external otel: unrecognized exporter selection; treating as `none`"
                    );
                    ExporterSelection::None
                }
                None => ExporterSelection::None,
            }
        };
        let metrics_exporter = select(
            "OTEL_METRICS_EXPORTER",
            file.and_then(|f| f.metrics_exporter.as_deref()),
        );
        let logs_exporter = select(
            "OTEL_LOGS_EXPORTER",
            file.and_then(|f| f.logs_exporter.as_deref()),
        );
        // Double opt-in: the master switch alone enables nothing
        if !metrics_exporter.is_active() && !logs_exporter.is_active() {
            return None;
        }

        // Unrecognized protocol on an *active* signal disables the stream
        // On an *inactive* signal it is ignored, so a stray fleet env var for a disabled signal cannot take down the other
        let resolve_protocol = |raw: Option<String>,
                                label: &str,
                                signal_active: bool|
         -> Option<Option<OtlpTransport>> {
            match raw {
                // Blank is treated as unset so signal vars inherit the base protocol instead of `parse("")` forcing HttpProtobuf
                None => Some(None),
                Some(s) if s.trim().is_empty() => Some(None),
                Some(s) => match OtlpTransport::parse(&s) {
                    Some(t) => Some(Some(t)),
                    None if signal_active => {
                        tracing::warn!(
                            protocol = %s,
                            signal = label,
                            "external otel: unrecognized OTLP protocol; stream disabled"
                        );
                        None
                    }
                    None => {
                        tracing::warn!(
                            protocol = %s,
                            signal = label,
                            "external otel: unrecognized OTLP protocol on inactive signal; ignoring"
                        );
                        Some(None)
                    }
                },
            }
        };
        // Base is soft: an invalid generic protocol must not block valid per-signal overrides (OTLP signal-over-generic precedence)
        // Only active signals that actually inherit a missing/invalid base fail
        #[derive(Clone, Copy)]
        enum BaseProtocol {
            Explicit(OtlpTransport),
            Default,
            Invalid,
        }
        let base_protocol = {
            let raw = getenv("OTEL_EXPORTER_OTLP_PROTOCOL")
                .or_else(|| file.and_then(|f| f.protocol.clone()));
            match raw {
                None => BaseProtocol::Default,
                Some(s) if s.trim().is_empty() => BaseProtocol::Default,
                Some(s) => match OtlpTransport::parse(&s) {
                    Some(t) => BaseProtocol::Explicit(t),
                    None => {
                        tracing::warn!(
                            protocol = %s,
                            "external otel: unrecognized base OTLP protocol; \
                             active signals without a signal-specific protocol will fail"
                        );
                        BaseProtocol::Invalid
                    }
                },
            }
        };
        let inherit_base = |signal_active: bool| -> Option<OtlpTransport> {
            match base_protocol {
                BaseProtocol::Explicit(t) => Some(t),
                BaseProtocol::Default => Some(OtlpTransport::HttpProtobuf),
                BaseProtocol::Invalid if signal_active => {
                    tracing::warn!(
                        "external otel: active signal inherits invalid base OTLP protocol; \
                         stream disabled"
                    );
                    None
                }
                BaseProtocol::Invalid => Some(OtlpTransport::HttpProtobuf),
            }
        };
        let logs_otlp = logs_exporter == ExporterSelection::Otlp;
        let metrics_otlp = metrics_exporter == ExporterSelection::Otlp;
        let logs_transport = match resolve_protocol(
            getenv("OTEL_EXPORTER_OTLP_LOGS_PROTOCOL")
                .or_else(|| file.and_then(|f| f.logs_protocol.clone())),
            "logs",
            logs_otlp,
        )? {
            Some(t) => t,
            None => inherit_base(logs_otlp)?,
        };
        let metrics_transport = match resolve_protocol(
            getenv("OTEL_EXPORTER_OTLP_METRICS_PROTOCOL")
                .or_else(|| file.and_then(|f| f.metrics_protocol.clone())),
            "metrics",
            metrics_otlp,
        )? {
            Some(t) => t,
            None => inherit_base(metrics_otlp)?,
        };

        let base_endpoint = getenv("OTEL_EXPORTER_OTLP_ENDPOINT")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| file.and_then(|f| f.endpoint.clone()))
            .filter(|s| !s.trim().is_empty());
        let logs_endpoint = resolve_signal_endpoint(
            getenv("OTEL_EXPORTER_OTLP_LOGS_ENDPOINT")
                .filter(|s| !s.trim().is_empty())
                .or_else(|| file.and_then(|f| f.logs_endpoint.clone())),
            base_endpoint.as_deref(),
            "v1/logs",
            logs_transport,
        );
        let metrics_endpoint = resolve_signal_endpoint(
            getenv("OTEL_EXPORTER_OTLP_METRICS_ENDPOINT")
                .filter(|s| !s.trim().is_empty())
                .or_else(|| file.and_then(|f| f.metrics_endpoint.clone())),
            base_endpoint.as_deref(),
            "v1/metrics",
            metrics_transport,
        );

        // Headers: env only, never from the config file
        // Resolve them per signal so signal-specific overrides never bleed across streams
        let base_headers = parse_header_list(
            getenv("OTEL_EXPORTER_OTLP_HEADERS")
                .as_deref()
                .unwrap_or(""),
        );
        let resolve_signal_headers = |signal_var: &str| {
            let mut headers = base_headers.clone();
            if let Some(extra) = getenv(signal_var) {
                for (k, v) in parse_header_list(&extra) {
                    if let Some(existing) = headers.iter_mut().find(|(ek, _)| *ek == k) {
                        existing.1 = v;
                    } else {
                        headers.push((k, v));
                    }
                }
            }
            headers
        };
        let logs_headers = resolve_signal_headers("OTEL_EXPORTER_OTLP_LOGS_HEADERS");
        let metrics_headers = resolve_signal_headers("OTEL_EXPORTER_OTLP_METRICS_HEADERS");

        let base_certificate = getenv("OTEL_EXPORTER_OTLP_CERTIFICATE")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| file.and_then(|f| f.certificate.clone()))
            .filter(|s| !s.trim().is_empty());
        let resolve_signal_certificate = |signal_var: &str, file_value: Option<String>| {
            getenv(signal_var)
                .filter(|s| !s.trim().is_empty())
                .or(file_value)
                .or_else(|| base_certificate.clone())
                .map(|s| s.trim().to_string())
        };
        let logs_ca_certificate = resolve_signal_certificate(
            "OTEL_EXPORTER_OTLP_LOGS_CERTIFICATE",
            file.and_then(|f| f.logs_certificate.clone())
                .filter(|s| !s.trim().is_empty()),
        );
        let metrics_ca_certificate = resolve_signal_certificate(
            "OTEL_EXPORTER_OTLP_METRICS_CERTIFICATE",
            file.and_then(|f| f.metrics_certificate.clone())
                .filter(|s| !s.trim().is_empty()),
        );

        let env_client_certificate = getenv("OTEL_EXPORTER_OTLP_CLIENT_CERTIFICATE")
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string());
        let env_client_key = getenv("OTEL_EXPORTER_OTLP_CLIENT_KEY")
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string());
        let file_client_certificate = file
            .and_then(|f| f.client_certificate.clone())
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string());
        let file_client_key = file
            .and_then(|f| f.client_key.clone())
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string());
        let (base_client_certificate, base_client_key) = resolve_identity_layer(
            "base",
            env_client_certificate,
            env_client_key,
            "env OTEL_EXPORTER_OTLP_CLIENT_CERTIFICATE",
            "env OTEL_EXPORTER_OTLP_CLIENT_KEY",
            file_client_certificate,
            file_client_key,
            "config [telemetry].otel_client_certificate",
            "config [telemetry].otel_client_key",
        );
        let signal_identity = |signal: &str,
                               cert_var: &str,
                               key_var: &str,
                               file_cert: Option<String>,
                               file_key: Option<String>| {
            let signal_cert = getenv(cert_var)
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_string())
                .or_else(|| {
                    file_cert
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| s.trim().to_string())
                });
            let signal_key = getenv(key_var)
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_string())
                .or_else(|| {
                    file_key
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| s.trim().to_string())
                });
            resolve_identity_layer(
                signal,
                signal_cert,
                signal_key,
                &format!("env {cert_var}"),
                &format!("env {key_var}"),
                base_client_certificate.clone(),
                base_client_key.clone(),
                "resolved base client certificate",
                "resolved base client key",
            )
        };
        let (logs_client_certificate, logs_client_key) = signal_identity(
            "logs",
            "OTEL_EXPORTER_OTLP_LOGS_CLIENT_CERTIFICATE",
            "OTEL_EXPORTER_OTLP_LOGS_CLIENT_KEY",
            file.and_then(|f| f.logs_client_certificate.clone()),
            file.and_then(|f| f.logs_client_key.clone()),
        );
        let (metrics_client_certificate, metrics_client_key) = signal_identity(
            "metrics",
            "OTEL_EXPORTER_OTLP_METRICS_CLIENT_CERTIFICATE",
            "OTEL_EXPORTER_OTLP_METRICS_CLIENT_KEY",
            file.and_then(|f| f.metrics_client_certificate.clone()),
            file.and_then(|f| f.metrics_client_key.clone()),
        );

        let log_user_prompts = getenv("OTEL_LOG_USER_PROMPTS")
            .as_deref()
            .and_then(env_bool)
            .or_else(|| file.and_then(|f| f.log_user_prompts))
            .unwrap_or(false);
        let log_tool_details = getenv("OTEL_LOG_TOOL_DETAILS")
            .as_deref()
            .and_then(env_bool)
            .or_else(|| file.and_then(|f| f.log_tool_details))
            .unwrap_or(false);
        // Unset follows prompts; explicit 0 keeps responses off.
        let log_assistant_responses = getenv("OTEL_LOG_ASSISTANT_RESPONSES")
            .as_deref()
            .and_then(env_bool)
            .or_else(|| file.and_then(|f| f.log_assistant_responses))
            .unwrap_or(log_user_prompts);
        let log_tool_content = getenv("OTEL_LOG_TOOL_CONTENT")
            .as_deref()
            .and_then(env_bool)
            .or_else(|| file.and_then(|f| f.log_tool_content))
            .unwrap_or(false);
        let gates = ContentGates {
            log_user_prompts,
            log_tool_details,
            log_assistant_responses,
            log_tool_content,
        };

        let temporality = match getenv("OTEL_EXPORTER_OTLP_METRICS_TEMPORALITY_PREFERENCE")
            .map(|s| s.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("cumulative") => TemporalityPreference::Cumulative,
            // `delta`, `lowmemory`, unset, or unrecognized all resolve to the Delta default
            _ => TemporalityPreference::Delta,
        };

        let timeout = parse_ms(
            getenv("OTEL_EXPORTER_OTLP_TIMEOUT").or_else(|| file.and_then(|f| f.timeout.clone())),
            Duration::from_millis(10_000),
        );

        Some(Self {
            metrics_exporter,
            logs_exporter,
            logs_transport,
            metrics_transport,
            logs_endpoint,
            metrics_endpoint,
            logs_headers,
            metrics_headers,
            logs_ca_certificate,
            metrics_ca_certificate,
            logs_client_certificate,
            logs_client_key,
            metrics_client_certificate,
            metrics_client_key,
            timeout,
            logs_export_timeout: parse_ms(getenv("OTEL_BLRP_EXPORT_TIMEOUT"), timeout),
            metric_export_interval: parse_ms(
                getenv("OTEL_METRIC_EXPORT_INTERVAL")
                    .or_else(|| file.and_then(|f| f.metric_export_interval.clone())),
                Duration::from_millis(60_000),
            ),
            logs_export_interval: parse_ms(
                getenv("OTEL_BLRP_SCHEDULE_DELAY").or_else(|| getenv("OTEL_LOGS_EXPORT_INTERVAL")),
                Duration::from_millis(5_000),
            ),
            gates,
            temporality,
            include_session_id_on_metrics: getenv("OTEL_METRICS_INCLUDE_SESSION_ID")
                .as_deref()
                .and_then(env_bool)
                .or_else(|| file.and_then(|f| f.include_session_id))
                .unwrap_or(true),
            include_version_on_metrics: getenv("OTEL_METRICS_INCLUDE_VERSION")
                .as_deref()
                .and_then(env_bool)
                .unwrap_or(false),
            client: ExternalClientInfo::default(),
            internal_pipeline_consumed_otel_vars: false,
            enabled_source,
        })
    }
}

