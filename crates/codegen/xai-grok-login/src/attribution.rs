//! Shell-side 401-attribution helpers.
//!
//! Every 401 emit site in the shell joins the bearer the client
//! actually sent on the wire (the `Authorization` value for OAI-compat
//! backends, `x-api-key` for the Anthropic Messages API, the API proxy
//! `Authorization` header for storage / feedback / registry /
//! idle-resume) with the manager's in-memory token
//! ([`AuthManager::current_or_expired`] -- hard-expired tokens stay
//! visible, since most 401s arrive exactly then). The two sinks are:
//!
//! 1. [`xai_grok_telemetry::unified_log::warn`] for the local
//!    `~/.grok/logs/unified.jsonl` file (best-effort; ships to GCS
//!    only on OIDC refresh failure via `auth/refresh.rs`).
//! 2. A discrete `tracing::warn_span!("auth_401_attribution", ...)` captured by the OTel layer in `util/otel_layer.rs` and shipped
//!    via OTLP export to the configured telemetry backend (queryable by span name `auth_401_attribution`).
//!
//! # Schema (every emit)
//!
//! ```text
//! {
//!   "sent_key_prefix": "<last 12 chars of bearer the client sent, or """>,
//!   "current_key_prefix": "<last 12 chars of the held token (current or
//!                         expired), or null when the manager is empty>",
//!   "mint_age_seconds": <i64; current time minus auth.create_time, or -1>,
//!   "expires_at_seconds_from_now": <i64; auth.expires_at minus now
//!                                 (negative once expired), or 0 when the
//!                                 manager is empty>,
//!   "consumer": "OaiCompatClient.<endpoint>" | "StorageClient.<op>"
//!             | "FeedbackClient.<op>" | "SessionRegistryClient.<op>"
//!             | "IdleResumeModelRefresh",
//!   "is_stale_snapshot": <bool; true iff a bearer was actually sent AND it
//!                        differs from the held token -- "sent nothing"
//!                        (fail-closed) and "held nothing" are both false>
//! }
//! ```
//!
//! # Cross-crate wiring
//!
//! [`xai_grok_sampler`] is intentionally decoupled from this crate.
//! It invokes the trait [`xai_grok_sampler::Auth401AttributionCallback`] at its six 401 arms.
//! This module provides [`ShellAttribution`], the concrete impl wired into [`xai_grok_sampler::SamplerConfig::attribution_callback`].
//! The shell does that wiring at every sampler-construction site.
//! Non-sampler sites (storage / feedback / registry / idle-resume) call [`record_consumer_401`] directly with their `(consumer_kind, op)` pair.

use std::sync::Arc;

use serde_json::Value as JsonValue;
use xai_grok_sampler::{Auth401AttributionCallback, SamplingConsumer};
use xai_grok_tools::{Auth401AttributionCallback as ToolAuth401AttributionCallback, ToolConsumer};

use crate::{AuthManager, TOKEN_TTL};
use xai_grok_auth::bearer_suffix;

/// `cfg(test)`-only process-global counter that bumps on every successful `record_auth_401` invocation.
///
/// Because the counter is process-global, every test that observes it MUST be annotated with `#[serial_test::serial(attribution_emit_count)]`.
#[cfg(any(test, feature = "test-support"))]
static EMIT_COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Read the test-only emit counter.
#[cfg(any(test, feature = "test-support"))]
pub fn test_emit_count() -> u64 {
    EMIT_COUNT.load(std::sync::atomic::Ordering::SeqCst)
}

/// Reset the test-only emit counter to zero.
/// Tests that span multiple instrumented call sites should call this at setup.
/// Leftover bumps from earlier tests in the same process then do not pollute the assertion.
#[cfg(any(test, feature = "test-support"))]
pub fn reset_test_emit_count() {
    EMIT_COUNT.store(0, std::sync::atomic::Ordering::SeqCst);
}

/// Concrete implementation of [`Auth401AttributionCallback`] for the sampler crate's six 401 arms.
/// One instance is constructed per `SamplerConfig` and cloned cheaply (the struct holds an `Arc` and an `Option<String>`).
/// The `session_id` is captured at construction time and used for the `unified_log::warn` `sid` field; non-session callers may pass `None`.
pub struct ShellAttribution {
    auth_manager: Arc<AuthManager>,
    session_id: Option<String>,
}

// `AuthManager` does not implement `Debug` (it carries a `RwLock` over auth state and would expose secrets if it did)
// Hand-roll a redacted `Debug` impl so the trait's `Debug + Send + Sync` bound is satisfied without changing `AuthManager`'s API
impl std::fmt::Debug for ShellAttribution {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShellAttribution")
            .field("auth_manager", &"<redacted>")
            .field("session_id", &self.session_id)
            .finish()
    }
}

impl ShellAttribution {
    /// Construct a shareable attribution callback wired to the given [`AuthManager`].
    /// Returns `Arc<dyn Trait>` so callers can drop the value directly into [`xai_grok_sampler::SamplerConfig::attribution_callback`].
    /// That field expects exactly `Arc<dyn Trait>`; keeping the boundary in one place avoids `as Arc<dyn _>` coercions at every call site.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(
        auth_manager: Arc<AuthManager>,
        session_id: Option<String>,
    ) -> Arc<dyn Auth401AttributionCallback> {
        Arc::new(Self {
            auth_manager,
            session_id,
        })
    }

    /// Tool-side counterpart of [`Self::new`]: returns `Arc<dyn xai_grok_tools::Auth401AttributionCallback>` for the `with_attribution_callback(...)` builder on each tool HTTP client (`ImageGenClient`, `VideoGenClient`, `WebSearchClient`).
    /// The two callbacks share the same underlying impl and emit the same `auth_401_attribution` event format.
    /// Only the trait signature differs (`SamplingConsumer` vs. `ToolConsumer`).
    pub fn new_tool_callback(
        auth_manager: Arc<AuthManager>,
        session_id: Option<String>,
    ) -> Arc<dyn ToolAuth401AttributionCallback> {
        Arc::new(Self {
            auth_manager,
            session_id,
        })
    }
}

impl Auth401AttributionCallback for ShellAttribution {
    fn record_401(&self, consumer: SamplingConsumer, sent_bearer_suffix: Option<&str>) {
        // Already truncated by the sampler; the re-truncate downstream is a deliberate no-op so the full bearer never leaves that crate
        record_consumer_401(
            self.auth_manager.as_ref(),
            self.session_id.as_deref(),
            ConsumerKind::OaiCompatClient,
            consumer.as_endpoint(),
            sent_bearer_suffix,
        );
    }
}

/// Tool-side hook: each tool client (image_gen, video_gen, web_search) in `xai-grok-tools` emits a 401 attribution event through this trait when its HTTP request returns UNAUTHORIZED.
/// Same shape as the sampler-side impl above; routes to the same pair of sinks. `ToolConsumer::VideoGenStart` and `VideoGenPoll` collapse to the same [`ConsumerKind::VideoGen`] with different op strings.
/// The gate query can then break down video-gen 401s by phase.
impl ToolAuth401AttributionCallback for ShellAttribution {
    fn record_401(&self, consumer: ToolConsumer, sent_bearer_suffix: Option<&str>) {
        let (kind, op) = match consumer {
            ToolConsumer::ImageGen => (ConsumerKind::ImageGen, ""),
            ToolConsumer::VideoGenStart => (ConsumerKind::VideoGen, "start"),
            ToolConsumer::VideoGenPoll => (ConsumerKind::VideoGen, "poll"),
            ToolConsumer::WebSearch => (ConsumerKind::WebSearch, ""),
        };
        record_consumer_401(
            self.auth_manager.as_ref(),
            self.session_id.as_deref(),
            kind,
            op,
            sent_bearer_suffix,
        );
    }
}

/// Categories of 401-attribution emit sites. Each variant maps to a fixed prefix in the rendered `consumer` field; the per-site `op` string is appended after a `.` separator (omitted for variants that have no per-operation discriminator, e.g. [`ConsumerKind::IdleResumeModelRefresh`]).
#[derive(Debug, Clone, Copy)]
pub enum ConsumerKind {
    /// Sampler-side OpenAI-compat / Anthropic Messages API emit. The op
    /// string is the [`SamplingConsumer::as_endpoint`] return value.
    OaiCompatClient,
    /// Storage upload / batch / check sites in `upload/storage_client.rs`.
    StorageClient,
    /// Feedback collection sites in `agent/feedback_client.rs`.
    FeedbackClient,
    /// Session registry register/update sites in
    /// `agent/session_registry_client.rs`.
    SessionRegistryClient,
    /// Idle-resume model-metadata refresh in `session/acp_session.rs::maybe_refresh_model_metadata_on_resume`.
    /// No per-op discriminator; the consumer string is just `"IdleResumeModelRefresh"`.
    IdleResumeModelRefresh,
    /// `xai_grok_tools::ToolConsumer::ImageGen`, the Imagine API (`POST /images/generations`).
    /// No per-op discriminator; consumer string is just `"ImageGen"`.
    ImageGen,
    /// `xai_grok_tools::ToolConsumer::VideoGenStart` and `VideoGenPoll`, the Video Generation API.
    /// The op string is `"start"` (`POST /videos/generations`) or `"poll"` (`GET /videos/{request_id}`).
    VideoGen,
    /// `xai_grok_tools::ToolConsumer::WebSearch`, web search via `POST /responses` with a `WebSearch` tool.
    /// No per-op discriminator; consumer string is just `"WebSearch"`.
    WebSearch,
}

impl ConsumerKind {
    /// Fixed prefix for the rendered `consumer` field.
    fn prefix(self) -> &'static str {
        match self {
            Self::OaiCompatClient => "OaiCompatClient",
            Self::StorageClient => "StorageClient",
            Self::FeedbackClient => "FeedbackClient",
            Self::SessionRegistryClient => "SessionRegistryClient",
            Self::IdleResumeModelRefresh => "IdleResumeModelRefresh",
            Self::ImageGen => "ImageGen",
            Self::VideoGen => "VideoGen",
            Self::WebSearch => "WebSearch",
        }
    }

    /// `true` for variants that take a per-operation discriminator appended as `<prefix>.<op>`.
    /// `false` for variants whose `consumer` string is just the prefix.
    /// `IdleResumeModelRefresh`, `ImageGen`, and `WebSearch` are each a single endpoint with no sub-operation.
    fn takes_op(self) -> bool {
        !matches!(
            self,
            Self::IdleResumeModelRefresh | Self::ImageGen | Self::WebSearch
        )
    }
}

/// Format a `(kind, op)` pair into the canonical `consumer` string.
fn format_consumer(kind: ConsumerKind, op: &str) -> String {
    if kind.takes_op() {
        format!("{}.{}", kind.prefix(), op)
    } else {
        kind.prefix().to_string()
    }
}

/// Emit a single `auth 401 attribution` event for a per-consumer 401. Wraps [`record_auth_401`] with the canonical `consumer` formatting (e.g., `"StorageClient.upload"`, `"FeedbackClient.submit"`).
/// All 401 emit sites in `xai-grok-shell` go through this helper.
/// The per-client `record_401_attribution` wrappers in `agent/feedback_client.rs`, `agent/session_registry_client.rs`, and `upload/storage_client.rs` each resolve their bearer and call this with the right `(kind, op)`. `sent_bearer` may be a full bearer or a 12-char prefix. The sampler-side [`Auth401AttributionCallback`] boundary passes a prefix; the sampler scrubs before crossing the crate boundary.
pub fn record_consumer_401(
    auth_manager: &AuthManager,
    session_id: Option<&str>,
    kind: ConsumerKind,
    op: &str,
    sent_bearer: Option<&str>,
) {
    let consumer = format_consumer(kind, op);
    record_auth_401(auth_manager, session_id, &consumer, sent_bearer);
}

/// Emit a single `auth 401 attribution` event to both sinks (local unified log file and OTel span for OTLP export).
/// Schema: `(sent_key_prefix, current_key_prefix, mint_age_seconds, expires_at_seconds_from_now, consumer, is_stale_snapshot)`.
/// `sent_bearer` is the bearer that was sent on the wire (the `Authorization` value with `"Bearer "` stripped, or `x-api-key`). It may also be that bearer's 12-char tail fragment: the sampler and middleware boundaries pass tails. A caller holding the full bearer may rely on the [`compute_attribution_payload`] truncation.
pub fn record_auth_401(
    auth_manager: &AuthManager,
    session_id: Option<&str>,
    consumer: &str,
    sent_bearer: Option<&str>,
) {
    let payload = compute_attribution_payload(auth_manager, consumer, sent_bearer);

    // Sink 1 -- local file (~/.grok/logs/unified.jsonl) + scrubbed tracing event
    // The local file is reliable but only ships to GCS on OIDC refresh failure (auth/refresh.rs::spawn_diagnostic_upload)
    // By itself it does not show the steady-state 401 population; Sink 2 below provides that
    xai_grok_telemetry::unified_log::warn(
        "auth 401 attribution",
        session_id,
        Some(payload.clone()),
    );

    // Sink 2: discrete OTel span exported via OTLP (util/otel_layer.rs) The schema fields below become OTel span attributes under `attributes.custom.<name>` per the tracing-opentelemetry bridge
    // The OTel layer attaches plain events to the currently-entered span only So a `tracing::warn!` from a `spawn_blocking` closure (idle-resume model refresh) or a background sync task is silently dropped
    // A `warn_span!` itself is always emitted by the layer's `on_new_span`/`on_close` hooks regardless of parent context Its `duration` is a few microseconds and it is logically a one-shot record, not a wrapping context for any other work
    let _attribution_span = tracing::warn_span!(
        "auth_401_attribution",
        // String fields
        // tracing flattens Option<&str> via Display, so we pre-collapse `None` to "" for both prefix fields and for session_id
        // Downstream queries should treat "" as absent
        sent_key_prefix = payload
            .get("sent_key_prefix")
            .and_then(|v| v.as_str())
            .unwrap_or(""),
        current_key_prefix = payload
            .get("current_key_prefix")
            .and_then(|v| v.as_str())
            .unwrap_or(""),
        consumer = consumer,
        session_id = session_id.unwrap_or(""),
        // Numeric fields. The sentinel values from `compute_attribution_payload` (-1, 0) carry through unchanged.
        mint_age_seconds = payload
            .get("mint_age_seconds")
            .and_then(|v| v.as_i64())
            .unwrap_or(-1),
        expires_at_seconds_from_now = payload
            .get("expires_at_seconds_from_now")
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
        // Boolean; the field stale-vs-live splits key on
        is_stale_snapshot = payload
            .get("is_stale_snapshot")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    )
    .entered();

    #[cfg(any(test, feature = "test-support"))]
    EMIT_COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// Pure (no I/O) computation of the attribution payload. Extracted from [`record_auth_401`] so unit tests can assert each field without reaching into `unified_log`'s writer or the tracing layer.
/// Reads [`AuthManager::current_or_expired`], NOT `current()`. `current()` is `None` by construction in the hard-expired window most 401s land in and would blank every field this event exists to fill.
/// `is_stale_snapshot` is `true` only when a bearer was actually sent and it differs from the held token. "Sent nothing" (fail-closed) and "held nothing" (empty manager) are both `false`.
fn compute_attribution_payload(
    auth_manager: &AuthManager,
    consumer: &str,
    sent_bearer: Option<&str>,
) -> JsonValue {
    let now = chrono::Utc::now();

    // Last-12-char suffix of the bearer the wire actually carried (see [`bearer_suffix`]: JWT headers share a common base64 prefix)
    // `""` when the request had no bearer at all
    // That is a distinct case from "had a bearer that turned out to be stale"; the gate-criteria query can break down on this
    let sent_suffix = sent_bearer.map(bearer_suffix).unwrap_or("");

    // One read; `current_or_expired` keeps the hard-expired token visible (see the fn doc)
    let current_auth = auth_manager.current_or_expired();
    let current_suffix_owned: Option<String> = current_auth
        .as_ref()
        .map(|a| bearer_suffix(&a.key).to_string());

    // True-positive staleness only: a bearer was sent AND differs from the held token
    // "Sent nothing" is the fail-closed path (in sync, credential dead); "held nothing" is no evidence; neither is stale
    let is_stale_snapshot = match (sent_suffix, current_suffix_owned.as_deref()) {
        ("", _) => false,
        (_, None) => false,
        (sent, Some(held)) => sent != held,
    };

    // Mint-age and expiry come from the same `current_auth` we already read; sentinels `-1 / 0` when the manager holds nothing
    // For a hard-expired token these report true age and (negative) time-past-expiry: how long the bearer was dead at the 401
    // TODO: mirror the full External-with-ttl branch from `AuthManager::is_token_expired` (uses `grok_com_config.auth_token_ttl` when `expires_at` is `None` and `auth_mode == External`) The current 2-branch fallback (`expires_at` if Some else `create_time + TOKEN_TTL`) is good enough for diagnostic metadata The External-ttl branch is worth wiring once a real consumer needs it
    let (mint_age_seconds, expires_at_seconds_from_now) = match current_auth {
        Some(auth) => {
            let mint_age = now.signed_duration_since(auth.create_time).num_seconds();
            let expiry = auth.expires_at.unwrap_or(auth.create_time + TOKEN_TTL);
            (mint_age, expiry.signed_duration_since(now).num_seconds())
        }
        None => (-1_i64, 0_i64),
    };

    serde_json::json!({
        "sent_key_prefix": sent_suffix,
        "current_key_prefix": current_suffix_owned,
        "mint_age_seconds": mint_age_seconds,
        "expires_at_seconds_from_now": expires_at_seconds_from_now,
        "consumer": consumer,
        "is_stale_snapshot": is_stale_snapshot,
    })
}

