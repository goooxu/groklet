//! REST client for feedback collection via cli-chat-proxy.
//!
//! This client handles:
//! - Syncing session signals to cli-chat-proxy
//! - Submitting feedback responses
//! - Completing or dismissing feedback requests
//! - Creating feedback requests (when triggered by heuristics)

use std::sync::Arc;

use anyhow::{Context, Result};
use reqwest::RequestBuilder;
use serde::de::DeserializeOwned;

use prod_mc_cli_chat_proxy_types::feedback_types::{
    ClientType, CreateFeedbackRequestInput, CreateFeedbackRequestResponse,
    FeedbackHeuristicsConfig, FeedbackRequestUpdateResponse, FeedbackResponse, FeedbackSubmission,
    SessionSignalsUpdate, SessionSignalsUpdateResponse, SessionTurnDelta, SessionTurnDeltaResponse,
    TurnOutcome,
};

/// Client version header sent on every request to cli-chat-proxy for version gating.
const CLIENT_VERSION_HEADER: &str = "x-grok-client-version";

/// HTTP error from the feedback/signals API with a preserved status code.
///
/// Used to let callers distinguish auth failures (401) from transient errors without fragile string matching on error messages.
#[derive(Debug, thiserror::Error)]
#[error("{context} failed with status {status}: {body}")]
pub(crate) struct FeedbackApiError {
    pub status: reqwest::StatusCode,
    pub context: &'static str,
    pub body: String,
}

impl FeedbackApiError {
    /// Returns `true` if this is a 401 Unauthorized response.
    pub(crate) fn is_unauthorized(&self) -> bool {
        self.status == reqwest::StatusCode::UNAUTHORIZED
    }

    /// Returns `true` if this is a 403 Forbidden response.
    pub(crate) fn is_forbidden(&self) -> bool {
        self.status == reqwest::StatusCode::FORBIDDEN
    }
}

/// Client for the feedback collection API via cli-chat-proxy.
#[derive(Clone)]
pub struct FeedbackClient {
    http: reqwest::Client,
    client: reqwest_middleware::ClientWithMiddleware,
    base_url: String,
    credentials: crate::util::grok_auth_credentials::GrokAuthCredentials,
    session_id: Option<String>,
}

impl FeedbackClient {
    pub fn new(base_url: impl Into<String>, user_token: Option<String>) -> Self {
        let http = crate::http::shared_client();
        let credentials = crate::util::grok_auth_credentials::GrokAuthCredentials::new(user_token);
        let client = Self::build_middleware_client(&http, &credentials);
        Self {
            http,
            client,
            base_url: base_url.into(),
            credentials,
            session_id: None,
        }
    }

    pub fn with_session_id(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    pub fn with_alpha_test_key(mut self, key: Option<String>) -> Self {
        self.credentials.alpha_test_key = key;
        self.rebuild_middleware();
        self
    }

    pub fn with_deployment_key(mut self, key: Option<String>) -> Self {
        self.credentials.deployment_key = key;
        self.rebuild_middleware();
        self
    }

    pub fn with_client(
        http: reqwest::Client,
        base_url: impl Into<String>,
        user_token: Option<String>,
    ) -> Self {
        let credentials = crate::util::grok_auth_credentials::GrokAuthCredentials::new(user_token);
        let client = Self::build_middleware_client(&http, &credentials);
        Self {
            http,
            client,
            base_url: base_url.into(),
            credentials,
            session_id: None,
        }
    }

    pub(crate) fn with_auth_manager(
        mut self,
        auth_manager: std::sync::Arc<xai_grok_login::AuthManager>,
    ) -> Self {
        self.credentials = self.credentials.with_auth_manager(auth_manager);
        self.rebuild_middleware();
        self
    }

    /// Whether this client can refresh credentials on a 401.
    /// Requires both an attached `AuthManager` and a `TokenRefresher`; a static deployment-key session returns false.
    pub(crate) fn has_token_refresher(&self) -> bool {
        self.credentials
            .auth_manager()
            .is_some_and(|am| am.has_refresher_attached())
    }

    /// Rebuild the middleware-wrapped client from the current credentials.
    /// Called by each builder method so the middleware sees the final state.
    fn rebuild_middleware(&mut self) {
        self.client = Self::build_middleware_client(&self.http, &self.credentials);
    }

    fn build_middleware_client(
        http: &reqwest::Client,
        credentials: &crate::util::grok_auth_credentials::GrokAuthCredentials,
    ) -> reqwest_middleware::ClientWithMiddleware {
        let provider = Self::make_auth_provider(credentials);
        // max_retries=0: the middleware stamps the auth header but does NOT drive its own ServerRejected recovery on 401
        // Background consumers (signals sync, turn deltas) retry at the application level via with_one_shot_auth_retry or try_refresh_and_retry_sync
        // Those first wait for the proactive refresh to complete before falling back to active recovery Otherwise the middleware's eager ServerRejected refresh would race every other auth consumer during token-expiry windows and amplify 401s
        reqwest_middleware::ClientBuilder::new(http.clone())
            .with(xai_grok_auth::AuthRetryMiddleware::new(provider, 0))
            .build()
    }

    fn make_auth_provider(
        credentials: &crate::util::grok_auth_credentials::GrokAuthCredentials,
    ) -> Arc<dyn xai_grok_auth::AuthCredentialProvider> {
        if let Some(am) = credentials.auth_manager() {
            Arc::new(
                xai_grok_login::credential_provider::ShellAuthCredentialProvider::with_deployment_id_resolver(
                    am.clone(),
                    credentials.deployment_key.clone(),
                    credentials.alpha_test_key.clone(),
                    std::sync::Arc::new(xai_grok_cloud_config::managed_config::resolve_deployment_id),
                ),
            )
        } else {
            let wire_bearer = credentials
                .deployment_key
                .clone()
                .or(credentials.user_token.clone());
            Arc::new(xai_grok_auth::StaticAuthCredentialProvider::new(
                Box::new(credentials.clone()),
                wire_bearer,
            ))
        }
    }

    fn record_401_attribution_if_needed(
        &self,
        response: &reqwest::Response,
        stamp: Option<&xai_grok_auth::StampedBearerSuffix>,
        op: &str,
    ) {
        if response.status() == reqwest::StatusCode::UNAUTHORIZED
            && let Some(am) = self.credentials.auth_manager()
        {
            // Attribute what the middleware stamped, never a re-resolved or constructor-time credential (see `StampedBearerSuffix`)
            // `None` means the request went out with no bearer
            xai_grok_login::attribution::record_consumer_401(
                am.as_ref(),
                self.session_id.as_deref(),
                xai_grok_login::attribution::ConsumerKind::FeedbackClient,
                op,
                stamp.map(|s| s.0.as_str()),
            );
        }
    }

    pub(crate) async fn try_refresh_credentials(&self) -> bool {
        let Some(manager) = self.credentials.auth_manager() else {
            return false;
        };
        manager
            .try_recover_unauthorized(xai_grok_login::recovery::RecoverySource::Background)
            .await
    }

    /// Wait for another consumer (proactive refresh, main request path) to refresh the token.
    /// Returns `true` if the token changed within the timeout.
    /// Background consumers call this before driving their own `ServerRejected` recovery to avoid amplifying 401 bursts.
    pub(crate) async fn wait_for_token_refresh(&self, timeout: std::time::Duration) -> bool {
        let Some(manager) = self.credentials.auth_manager() else {
            return false;
        };
        manager.wait_for_token_refresh(timeout).await
    }

    /// `true` iff the attached `AuthManager` holds a permanent-failure verdict from the IdP that has not aged out.
    pub(crate) fn is_auth_permanently_failed(&self) -> bool {
        self.credentials
            .auth_manager()
            .is_some_and(|am| am.has_permanent_failure())
    }

    /// Create a POST request builder with common headers.
    fn post(&self, url: &str) -> RequestBuilder {
        self.add_common_headers(self.http.post(url))
    }

    /// Create a GET request builder with common headers.
    fn get(&self, url: &str) -> RequestBuilder {
        self.add_common_headers(self.http.get(url))
    }

    fn add_common_headers(&self, builder: RequestBuilder) -> RequestBuilder {
        let builder = builder
            .header(CLIENT_VERSION_HEADER, xai_grok_version::VERSION)
            .header(
                crate::http::CLIENT_MODE_HEADER,
                crate::http::process_client_mode(),
            );
        // User-token auth requires the companion marker header for proxy routing
        // Deployment keys do not need it
        if self.credentials.deployment_key.is_none() {
            builder.header("X-XAI-Token-Auth", "xai-grok-cli")
        } else {
            builder
        }
    }

    async fn send_json<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
        context: &'static str,
    ) -> Result<T> {
        let request = xai_grok_otel::inject_trace_context_into_request(request);
        let req = request.build().context(context)?;
        let (response, stamp) = xai_grok_auth::execute_with_stamp(&self.client, req)
            .await
            .context(context)?;

        self.record_401_attribution_if_needed(&response, stamp.as_ref(), context);

        if response.status() == reqwest::StatusCode::FORBIDDEN {
            tracing::debug!("{context} rejected (403), skipping");
            anyhow::bail!("{context} rejected (403)");
        }

        if !response.status().is_success() {
            let status = response.status();
            let body = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());
            return Err(FeedbackApiError {
                status,
                context,
                body,
            }
            .into());
        }

        response
            .json()
            .await
            .with_context(|| format!("Failed to parse {} response", context))
    }

    async fn send_empty(&self, request: RequestBuilder, context: &'static str) -> Result<()> {
        let request = xai_grok_otel::inject_trace_context_into_request(request);
        let req = request.build().context(context)?;
        let (response, stamp) = xai_grok_auth::execute_with_stamp(&self.client, req)
            .await
            .context(context)?;

        self.record_401_attribution_if_needed(&response, stamp.as_ref(), context);

        if response.status() == reqwest::StatusCode::FORBIDDEN {
            tracing::debug!("{context} rejected (403), skipping");
            return Ok(());
        }

        if !response.status().is_success() {
            let status = response.status();
            let body = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());
            return Err(FeedbackApiError {
                status,
                context,
                body,
            }
            .into());
        }

        Ok(())
    }

    /// Update session signals.
    /// POST /v1/sessions/{session_id}/signals
    pub async fn update_signals(
        &self,
        session_id: &str,
        update: &SessionSignalsUpdate,
    ) -> Result<SessionSignalsUpdateResponse> {
        let url = format!("{}/sessions/{}/signals", self.base_url, session_id);
        let request = self.post(&url).json(update);
        self.send_json(request, "Signals update").await
    }

    /// Submit feedback.
    /// POST /v1/feedback
    pub async fn submit_feedback(
        &self,
        submission: &FeedbackSubmission,
    ) -> Result<FeedbackResponse> {
        let url = format!("{}/feedback", self.base_url);
        let request = self.post(&url).json(submission);
        self.send_json(request, "Feedback submission").await
    }

    /// Complete a feedback request.
    /// POST /v1/feedback/requests/{request_id}/complete
    pub async fn complete_request(
        &self,
        request_id: &str,
        submission: &FeedbackSubmission,
    ) -> Result<()> {
        let url = format!(
            "{}/feedback/requests/{}/complete",
            self.base_url, request_id
        );
        let request = self.post(&url).json(submission);
        self.send_empty(request, "Completing feedback request")
            .await
    }

    /// Dismiss a feedback request.
    /// POST /v1/feedback/requests/{request_id}/dismiss
    pub async fn dismiss_request(&self, request_id: &str) -> Result<FeedbackRequestUpdateResponse> {
        let url = format!("{}/feedback/requests/{}/dismiss", self.base_url, request_id);
        let request = self.post(&url);
        self.send_json(request, "Dismissing feedback request").await
    }

    /// Create a new feedback request. POST /v1/feedback/requests Called when the agent decides to request feedback (based on heuristics).
    /// This creates a record in the analytics store before the FeedbackRequest notification is sent to the client.
    pub async fn create_feedback_request(
        &self,
        input: &CreateFeedbackRequestInput,
    ) -> Result<CreateFeedbackRequestResponse> {
        let url = format!("{}/feedback/requests", self.base_url);
        let request = self.post(&url).json(input);
        self.send_json(request, "Creating feedback request").await
    }

    /// Get the active feedback heuristics configuration.
    /// GET /v1/feedback/config
    /// This fetches the current feedback configuration from the server, including tier thresholds, sample rates, and feedback modes.
    pub async fn get_feedback_config(&self) -> Result<FeedbackHeuristicsConfig> {
        let url = format!("{}/feedback/config", self.base_url);
        let request = self.get(&url);
        self.send_json(request, "Fetching feedback config").await
    }

    /// Send a per-turn delta to the backend.
    /// POST /v1/sessions/{session_id}/turn-deltas
    /// Called at the end of every turn to stream time-series data for regression tracking and session analytics.
    pub(crate) async fn send_turn_delta(
        &self,
        session_id: &str,
        delta: &SessionTurnDelta,
    ) -> Result<SessionTurnDeltaResponse> {
        let url = format!("{}/sessions/{}/turn-deltas", self.base_url, session_id);
        let request = self.post(&url).json(delta);
        self.send_json(request, "Sending turn delta").await
    }
}

pub fn signals_to_update(
    signals: &crate::session::signals::SessionSignals,
    client_type: ClientType,
) -> SessionSignalsUpdate {
    SessionSignalsUpdate {
        client_type,
        total_turns: Some(signals.turn_count as i64),
        user_message_count: Some(signals.user_message_count as i64),
        assistant_message_count: Some(signals.assistant_message_count as i64),
        cancellation_count: Some(signals.cancellation_count as i64),
        consecutive_cancellations: Some(signals.consecutive_cancellations as i64),
        error_count: Some(signals.error_count as i64),
        tool_failure_count: Some(signals.tool_failure_count as i64),
        tool_call_count: Some(signals.tool_call_count as i64),
        compaction_count: Some(signals.compaction_count as i64),
        regeneration_count: Some(signals.regeneration_count as i64),
        edit_and_retry_count: Some(signals.edit_and_retry_count as i64),
        positive_ratings: Some(signals.positive_ratings as i64),
        negative_ratings: Some(signals.negative_ratings as i64),
        long_pauses_count: Some(signals.long_pauses_count as i64),
        session_duration_seconds: Some(signals.session_duration_seconds as i64),
        tools_used: signals.tools_used.clone(),
        models_used: signals.models_used.clone(),
        primary_model_id: signals.primary_model_id.clone(),
        // Latency metrics
        avg_time_to_first_token_ms: Some(signals.avg_time_to_first_token_ms as i64),
        avg_response_time_ms: Some(signals.avg_response_time_ms as i64),
        min_time_to_first_token_ms: Some(signals.min_time_to_first_token_ms as i64),
        max_time_to_first_token_ms: Some(signals.max_time_to_first_token_ms as i64),
        latency_sample_count: Some(signals.latency_sample_count as i64),
        // ITL metrics (session-level aggregates)
        // Guard p50/p99 with itl_sample_count > 0 so fresh sessions (no ITL measured) send None, which lands as SQL NULL
        // That preserves the "not yet reported" meaning of the nullable PG columns
        last_itl_p50_ms: signals.itl_p50_ms.map(|v| v as i64),
        last_itl_p99_ms: signals.itl_p99_ms.map(|v| v as i64),
        worst_itl_max_ms: signals.itl_max_ms.map(|v| v as i64),
        avg_itl_mean_ms: signals.itl_mean_ms.map(|v| v as i64),
        total_chunk_count: Some(signals.total_chunk_count as i64),
        itl_sample_count: Some(signals.itl_sample_count as i64),
        // Inference idle timeout tracing
        inference_idle_timeouts: Some(signals.inference_idle_timeouts as i64),
        inference_idle_timeout_configured_secs: signals
            .inference_idle_timeout_configured_secs
            .map(|v| v as i64),
        // Legacy client-side doom-loop detection removed; keep its columns null.
        doom_loop_warnings: None,
        doom_loop_terminations: None,
        doom_loop_threshold: None,
        doom_loop_ro_threshold: None,
        // Doom-loop recovery (server-detected, client-resampled) tracing
        doom_loop_recovery_fired: Some(
            signals.doom_loop_recovery_attempts > 0
                || signals.doom_loop_recovery_accepted_after_budget > 0,
        ),
        doom_loop_recovery_attempts: Some(signals.doom_loop_recovery_attempts as i64),
        doom_loop_recovery_accepted_after_budget: Some(
            signals.doom_loop_recovery_accepted_after_budget as i64,
        ),
        doom_loop_recovery_top_trigger: signals.doom_loop_recovery_top_trigger.clone(),
        doom_loop_recovery_aborted_chunks: Some(signals.doom_loop_recovery_aborted_chunks as i64),
        // GCS upload queue tracing
        gcs_queue_enqueued: Some(signals.gcs_queue_enqueued as i64),
        gcs_queue_uploaded: Some(signals.gcs_queue_uploaded as i64),
        gcs_queue_failed: Some(signals.gcs_queue_failed as i64),
        gcs_queue_fallbacks: Some(signals.gcs_queue_fallbacks as i64),
        gcs_queue_circuit_breaker_trips: Some(signals.gcs_queue_circuit_breaker_trips as i64),
        gcs_queue_pending: Some(signals.gcs_queue_pending as i64),
        gcs_queue_pending_bytes: Some(signals.gcs_queue_pending_bytes as i64),
        gcs_queue_orphans_cleaned: Some(signals.gcs_queue_orphans_cleaned as i64),
        // LOC Attribution
        agent_lines_added: Some(signals.agent_lines_added),
        agent_lines_removed: Some(signals.agent_lines_removed),
        agent_lines_added_reverted: Some(signals.agent_lines_added_reverted),
        agent_lines_removed_reverted: Some(signals.agent_lines_removed_reverted),
        human_lines_added: Some(signals.human_lines_added),
        human_lines_removed: Some(signals.human_lines_removed),
        human_lines_added_reverted: Some(signals.human_lines_added_reverted),
        human_lines_removed_reverted: Some(signals.human_lines_removed_reverted),
        agent_files_touched: Some(signals.agent_files_touched as i64),
        human_files_touched: Some(signals.human_files_touched as i64),
        total_files_touched: Some(signals.total_files_touched as i64),
        metadata: None,
    }
}

/// Build a `SessionTurnDelta` from a `TurnDeltaSnapshot` produced by the signals actor.
/// `feedback_requests_sent` and `last_feedback_request_at` come from the caller (`FeedbackHeuristics`); the signals actor does not track feedback state. `request_id` is the prompt/request identifier for this turn.
/// `loc_tracking_enabled` indicates whether the LOC attribution hunk tracker was active for this session. When `false`, LOC delta fields are zeros because the tracker was never spawned, not because no code changed.
pub(crate) fn snapshot_to_turn_delta(
    snapshot: &crate::session::signals::TurnDeltaSnapshot,
    client_type: ClientType,
    request_id: Option<String>,
    feedback_requests_sent: u32,
    last_feedback_request_at: Option<chrono::DateTime<chrono::Utc>>,
    loc_tracking_enabled: bool,
    turn_duration_ms: Option<i64>,
    turn_outcome: TurnOutcome,
) -> SessionTurnDelta {
    let metadata = {
        let mut metadata = serde_json::Map::new();
        if let Some(mode) = snapshot.start_prompt_mode.as_ref() {
            metadata.insert("startPromptMode".to_owned(), serde_json::json!(mode));
        }
        if let Some(mode) = snapshot.end_prompt_mode.as_ref() {
            metadata.insert("endPromptMode".to_owned(), serde_json::json!(mode));
        }
        (!metadata.is_empty()).then_some(serde_json::Value::Object(metadata))
    };
    let d = &snapshot.delta;
    let c = &snapshot.current;
    SessionTurnDelta {
        client_type,
        turn_number: d.turn_number as i64,
        // Deltas
        delta_tool_calls: d.delta_tool_calls,
        delta_tool_failures: d.delta_tool_failures,
        delta_errors: d.delta_errors,
        delta_cancellations: d.delta_cancellations,
        delta_regenerations: d.delta_regenerations,
        delta_compactions: d.delta_compactions,
        delta_edit_and_retries: d.delta_edit_and_retries,
        delta_positive_ratings: d.delta_positive_ratings,
        delta_negative_ratings: d.delta_negative_ratings,
        delta_assistant_messages: d.delta_assistant_messages,
        delta_long_pauses: d.delta_long_pauses,
        delta_successful_tool_uses: d.delta_successful_tool_uses,
        // Turn-level snapshot values
        consecutive_cancellations: d.consecutive_cancellations as i64,
        // Turn-level absolute values
        time_to_first_token_ms: d.last_time_to_first_token_ms.map(|v| v as i64),
        total_response_time_ms: d.last_total_response_time_ms.map(|v| v as i64),
        // Per-turn ITL (delta uses u64, wire type uses i64)
        itl_p50_ms: d.last_itl_p50_ms.map(|v| v as i64),
        itl_p99_ms: d.last_itl_p99_ms.map(|v| v as i64),
        itl_max_ms: d.last_itl_max_ms.map(|v| v as i64),
        itl_mean_ms: d.last_itl_mean_ms.map(|v| v as i64),
        context_window_usage: c.context_window_usage as i64,
        model_id: c.primary_model_id.clone(),
        turn_duration_ms,
        turn_outcome: Some(turn_outcome),
        model_fingerprint: snapshot.model_fingerprint.clone(),
        tools_used_this_turn: d.tools_this_turn.clone(),
        error_types_this_turn: d.error_types_this_turn.clone(),
        tool_outcomes: if d.tool_outcomes_this_turn.is_empty() {
            String::new()
        } else {
            serde_json::to_string(&d.tool_outcomes_this_turn).unwrap_or_default()
        },
        // Cumulative totals
        cumulative_tool_calls: c.tool_call_count as i64,
        cumulative_errors: c.error_count as i64,
        session_duration_seconds: c.session_duration_seconds as i64,
        total_tokens_before_compaction: c.total_tokens_before_compaction as i64,
        metadata,
        request_id,
        session_start_at: None, // set by caller if available
        feedback_requests_sent: feedback_requests_sent as i64,
        last_feedback_request_at,
        response_tokens: d.response_tokens.map(|v| v as i64),
        thinking_tokens: d.thinking_tokens.map(|v| v as i64),
        // LOC Attribution
        delta_agent_lines_added: d.delta_agent_lines_added,
        delta_agent_lines_removed: d.delta_agent_lines_removed,
        delta_agent_lines_added_reverted: d.delta_agent_lines_added_reverted,
        delta_agent_lines_removed_reverted: d.delta_agent_lines_removed_reverted,
        delta_human_lines_added: d.delta_human_lines_added,
        delta_human_lines_removed: d.delta_human_lines_removed,
        delta_human_lines_added_reverted: d.delta_human_lines_added_reverted,
        delta_human_lines_removed_reverted: d.delta_human_lines_removed_reverted,
        delta_agent_files_touched: d.delta_agent_files_touched,
        delta_human_files_touched: d.delta_human_files_touched,
        delta_total_files_touched: d.delta_total_files_touched,
        loc_tracking_enabled,
    }
}

