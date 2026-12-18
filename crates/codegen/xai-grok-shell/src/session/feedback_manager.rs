//! This manager coordinates:
//! - Signal tracking via SessionSignalsHandle
//! - Heuristics evaluation to determine when to request feedback
//! - Periodic sync of signals to the feedback/analytics backend
//! - Background loading of feedback configuration from the backend
//! - Creating feedback request records when triggered
//! - Sending feedback request notifications to clients
//!
//! ## Usage
//! ```ignore
//! // Create the manager when a session starts
//! let manager = FeedbackManager::new(session_id, feedback_api_url, user_token);
//!
//! // Get the signals handle to pass around for event tracking
//! let signals = manager.signals_handle();
//!
//! // Spawn the background sync task (also loads config)
//! tokio::spawn(manager.run_sync_loop());
//!
//! // Track events
//! signals.increment_turn();
//! signals.record_tool_call("read_file");
//!
//! // Check for feedback after each turn
//! // This also records the request with the feedback API if triggered
//! if let Some(request) = manager.maybe_request_feedback(None).await {
//!     // Send FeedbackRequest notification to client
//! }
//! ```

use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::{RwLock, mpsc, oneshot};

use crate::agent::feedback_client::{
    FeedbackApiError, FeedbackClient, signals_to_update, snapshot_to_turn_delta,
};
use crate::session::feedback::{
    FeedbackHeuristics, FeedbackRequest, FeedbackTier, TriggerCondition,
};
use crate::session::signals::{SessionSignalsActor, SessionSignalsHandle, TurnDeltaSnapshot};

use prod_mc_cli_chat_proxy_types::feedback_types::{
    ClientType, ContextType, CreateFeedbackRequestInput, FeedbackContent, FeedbackMode,
    FeedbackSubmission, FeedbackToolOutcome, SessionTurnDelta, TurnOutcome,
};

use crate::session::persistence::{LocalFeedbackEntry, PersistenceMsg, UserFeedbackEntry};
use xai_grok_feedback::{parse_structured_feedback, wire_value};
use xai_grok_telemetry::events::{FeedbackSendOutcome, UserFeedback};

pub(crate) enum SubmitOutcome {
    Submitted,
    /// No server configured for this session.
    LocalOnly,
    /// Server request failed.
    Failed(anyhow::Error),
}

/// The `user_feedback` event for one workflow call. `source` and the taxonomy ride only as the
/// frozen wire values of the parsed enums, never the client's raw strings.
fn user_feedback_event(
    submission: &FeedbackSubmission,
    outcome: &SubmitOutcome,
    solicited: bool,
) -> UserFeedback {
    let structured = parse_structured_feedback(submission.metadata.as_ref());
    let taxonomy = structured.map(|s| s.taxonomy).unwrap_or_default();
    UserFeedback {
        session_id: submission.session_id.clone(),
        has_feedback_text: submission
            .feedback_text
            .as_ref()
            .is_some_and(|text| !text.is_empty()),
        model_id: submission.model_id.clone(),
        rating_value: submission.rating_value,
        is_solicited: solicited,
        outcome: match outcome {
            SubmitOutcome::Submitted => FeedbackSendOutcome::Submitted,
            SubmitOutcome::LocalOnly => FeedbackSendOutcome::LocalOnly,
            SubmitOutcome::Failed(_) => FeedbackSendOutcome::Failed,
        },
        source: structured.and_then(|s| s.source).and_then(wire_value),
        feedback_type: taxonomy.r#type.and_then(wire_value),
        task_category: taxonomy.task_category.and_then(wire_value),
        failure_mode: taxonomy.failure_mode.and_then(wire_value),
    }
}

pub(crate) fn new_submission(
    session_id: String,
    client_type: ClientType,
    content: FeedbackContent,
) -> FeedbackSubmission {
    let mut s = FeedbackSubmission::with_content(session_id, client_type, content);
    s.shell_version = Some(xai_grok_version::VERSION.to_string());
    s
}

#[derive(Debug)]
pub(crate) struct SubmitFeedbackOptions {
    pub solicited: bool,
    pub telemetry_enabled: bool,
    pub author_identity: Option<crate::util::user_identity::ResolvedUserIdentity>,
}

pub(crate) async fn submit_feedback_workflow(
    submission: &mut FeedbackSubmission,
    feedback_client: Option<&FeedbackClient>,
    persistence_tx: Option<&tokio::sync::mpsc::UnboundedSender<PersistenceMsg>>,
    opts: SubmitFeedbackOptions,
) -> SubmitOutcome {
    let SubmitFeedbackOptions {
        solicited,
        telemetry_enabled,
        author_identity,
    } = opts;

    if let Some(mut user_meta) = crate::util::parse_json_object_env("GROK_USER_METADATA") {
        // `structured_feedback` is reserved for the client's typed envelope. The shallow merge
        // is later-wins, so an env copy would silently replace the client's enums (or invent
        // the key on reports that carry none); every other env key keeps later-wins.
        if let Some(user_meta) = user_meta.as_object_mut() {
            user_meta.remove("structured_feedback");
        }
        if user_meta.as_object().is_some_and(|meta| !meta.is_empty()) {
            submission.merge_metadata(user_meta);
        }
    }
    // Exhaustive destructure (no `..`) so a new field must be handled, not dropped.
    if let Some(crate::util::user_identity::ResolvedUserIdentity { name, email }) = author_identity
    {
        if let Some(name) = name {
            submission.author_name = Some(name);
        }
        if let Some(email) = email {
            submission.author_email = Some(email);
        }
    }

    if let Some(tx) = persistence_tx {
        // Persist the image inventory, never the payloads feedback.jsonl rides in trace archives with a hard per-file size cap (one screenshot's base64 would sink the whole record).
        // The bytes are also cleartext terminal captures.
        // Take/restore around the clone so the megabytes are never copied either.
        let images = std::mem::take(&mut submission.images);
        let mut persisted = submission.clone();
        persisted.images = images
            .iter()
            .map(
                |i| prod_mc_cli_chat_proxy_types::feedback_types::FeedbackImage {
                    data: format!("<{} base64 bytes stripped>", i.data.len()),
                    mime_type: i.mime_type.clone(),
                    file_name: i.file_name.clone(),
                },
            )
            .collect();
        submission.images = images;
        let entry = LocalFeedbackEntry::UserFeedback(UserFeedbackEntry {
            submitted_at: chrono::Utc::now(),
            session_id: submission.session_id.clone(),
            turn_number: submission.turn_number,
            solicited,
            request_id: submission.request_id.clone(),
            dismissed: false,
            submission: Some(persisted),
        });
        if tx.send(PersistenceMsg::Feedback(entry)).is_err() {
            tracing::warn!(
                session_id = %submission.session_id,
                "feedback persistence channel closed; entry dropped",
            );
        }
    }

    let request_id = submission.request_id.clone();
    let appearance_id = request_id.clone();

    // Send the full submission: the feedback backend shows these triage fields, so session context and metadata are intentionally not stripped here

    let outcome = if let Some(client) = feedback_client {
        let result = if let Some(req_id) = request_id {
            with_one_shot_auth_retry(client, || async {
                client
                    .complete_request(&req_id, submission)
                    .await
                    .map(|_| ())
            })
            .await
        } else {
            with_one_shot_auth_retry(client, || async {
                client.submit_feedback(submission).await.map(|_| ())
            })
            .await
        };
        match result {
            Ok(()) => SubmitOutcome::Submitted,
            Err(error) => {
                tracing::warn!(%error, "feedback submission failed");
                SubmitOutcome::Failed(error)
            }
        }
    } else {
        SubmitOutcome::LocalOnly
    };

    if telemetry_enabled {
        let event = user_feedback_event(submission, &outcome, solicited);
        let feedback_span = tracing::info_span!(
            "feedback.survey",
            survey_type = "session",
            event_type = "responded",
            appearance_id = %appearance_id.as_deref().unwrap_or(""),
            has_feedback_text = event.has_feedback_text,
            rating = tracing::field::Empty,
            is_solicited = solicited,
        );
        // Record `rating` only for star ratings; text-only feedback has no rating and must not export a fake 0
        if let Some(rating) = event.rating_value {
            feedback_span.record("rating", rating);
        }
        feedback_span.in_scope(|| {});
        xai_grok_telemetry::session_ctx::log_event(event);
    }

    outcome
}

/// Chat-state fields the session actor passes to [`FeedbackManager::submit_text_feedback`].
pub(crate) struct SessionFeedbackData {
    pub model_id: Option<String>,
    pub resolved_model_id: Option<String>,
    pub reasoning_effort: Option<String>,
    pub client_version: Option<String>,
    pub session_cwd: String,
}

/// Feedback feature flags threaded through session spawn.
#[derive(Debug, Clone, Default)]
pub(crate) struct FeedbackFlags {
    pub enabled: bool,
    pub user: Option<crate::agent::config::FeedbackUserConfig>,
}

/// Two concerns are gated by separate flags (`feedback_enabled`, `telemetry_enabled`).
/// Both default to `false`.
#[derive(Debug, Clone)]
pub struct FeedbackManagerConfig {
    /// Interval for syncing signals to the analytics backend (default: 30s)
    pub sync_interval: Duration,
    /// Whether user-facing feedback features are enabled (popups, `/feedback`, ratings).
    /// Gated by `GROK_FEEDBACK_ENABLED`.
    pub feedback_enabled: bool,
    /// Whether session analytics (signal sync, turn deltas) are enabled.
    /// Gated by `GROK_TELEMETRY_ENABLED`.
    /// These are analytics data that flow continuously without user action.
    pub telemetry_enabled: bool,
    pub client_type: ClientType,
    /// Whether LOC attribution tracking is enabled for this session.
    /// Propagated into every `SessionTurnDelta`.
    /// The server can then distinguish "tracking off" (zeros are noise) from "tracking on, no code changed" (zeros are real data).
    pub loc_tracking_enabled: bool,
    /// Preferred timeout for draining the upload queue on shutdown (default: 30s).
    /// Process exit clamps this under [`SHUTDOWN_DRAIN_CAP`] (or `GROK_SESSION_EXIT_DRAIN_SECS`) so a hung upload cannot exceed the agent join grace.
    /// Abandoned durable pairs are recovered on next-session startup.
    pub drain_timeout: Duration,
    pub user: Option<crate::agent::config::FeedbackUserConfig>,
}

impl Default for FeedbackManagerConfig {
    fn default() -> Self {
        Self {
            sync_interval: Duration::from_secs(60),
            feedback_enabled: false,
            telemetry_enabled: false,
            client_type: ClientType::Agent,
            loc_tracking_enabled: false,
            drain_timeout: Duration::from_secs(30),
            user: None,
        }
    }
}

/// Manages feedback collection for a single session.
pub struct FeedbackManager {
    session_id: String,
    /// Handle for sending signals (cheap to clone)
    signals_handle: SessionSignalsHandle,
    heuristics: Arc<RwLock<FeedbackHeuristics>>,
    /// REST client for the feedback/analytics backend
    feedback_client: Option<FeedbackClient>,
    config: FeedbackManagerConfig,
    config_loaded: Arc<AtomicBool>,
    /// GCS upload queue stats for periodic snapshots into signals.
    /// Set once after the first upload queue is created via `set_upload_queue_stats()`.
    /// `OnceLock` because `FeedbackManager` is behind `Arc` and this is set after construction.
    upload_queue_stats: std::sync::OnceLock<Arc<xai_file_utils::queue::UploadQueueStats>>,
    /// Turn deltas post from one worker in send order, so the backend's append-only rows arrive
    /// in turn order and [`Self::shutdown`] can wait for an exit cancel's row. `None` without a client.
    turn_delta_tx: Option<mpsc::Sender<TurnDeltaJob>>,
}

/// Queued for the turn-delta worker. Bounded at [`TURN_DELTA_QUEUE_CAPACITY`]: a stalled backend
/// drops the newest deltas (logged) instead of growing without limit.
enum TurnDeltaJob {
    Post(Box<SessionTurnDelta>),
    /// Answered once every job queued before it has posted.
    Barrier(oneshot::Sender<()>),
}

/// One delta per turn, so this only fills when the backend is unreachable for many turns.
const TURN_DELTA_QUEUE_CAPACITY: usize = 64;

/// The shared HTTP client bounds only connection setup; without this a stalled response would
/// hold every later row behind it.
const TURN_DELTA_POST_TIMEOUT: Duration = Duration::from_secs(10);

/// Post queued turn deltas in order until every sender is dropped.
fn spawn_turn_delta_worker(
    session_id: String,
    client: FeedbackClient,
) -> mpsc::Sender<TurnDeltaJob> {
    let (tx, mut rx) = mpsc::channel(TURN_DELTA_QUEUE_CAPACITY);
    tokio::spawn(async move {
        while let Some(job) = rx.recv().await {
            match job {
                TurnDeltaJob::Post(delta) => {
                    let result = tokio::time::timeout(
                        TURN_DELTA_POST_TIMEOUT,
                        with_one_shot_auth_retry(&client, || {
                            client.send_turn_delta(&session_id, &delta)
                        }),
                    )
                    .await;
                    match result {
                        Ok(Ok(_)) => tracing::debug!(
                            session_id = %session_id,
                            turn = delta.turn_number,
                            "Turn delta sent to analytics backend"
                        ),
                        Ok(Err(e)) => tracing::warn!(
                            session_id = %session_id,
                            turn = delta.turn_number,
                            error = %e,
                            "Failed to send turn delta (non-fatal)"
                        ),
                        Err(_) => tracing::warn!(
                            session_id = %session_id,
                            turn = delta.turn_number,
                            timeout_secs = TURN_DELTA_POST_TIMEOUT.as_secs(),
                            "Turn delta post timed out (non-fatal)"
                        ),
                    }
                }
                TurnDeltaJob::Barrier(reached) => {
                    let _ = reached.send(());
                }
            }
        }
    });
    tx
}

impl FeedbackManager {
    /// If `feedback_client` is None, signal syncing is disabled but local tracking and heuristics evaluation still work.
    pub fn new(
        session_id: impl Into<String>,
        feedback_client: Option<FeedbackClient>,
        config: FeedbackManagerConfig,
    ) -> Self {
        let (signals_handle, actor) = SessionSignalsActor::with_sync_interval(config.sync_interval);

        tokio::spawn(actor.run());

        let session_id = session_id.into();
        let feedback_client = feedback_client.map(|c| c.with_session_id(session_id.clone()));
        let turn_delta_tx = feedback_client
            .as_ref()
            .map(|client| spawn_turn_delta_worker(session_id.clone(), client.clone()));
        tracing::info!(
            session_id = %session_id,
            feedback_enabled = config.feedback_enabled,
            telemetry_enabled = config.telemetry_enabled,
            has_client = feedback_client.is_some(),
            "FeedbackManager initialized"
        );

        Self {
            session_id,
            signals_handle,
            heuristics: Arc::new(RwLock::new(FeedbackHeuristics::new())),
            feedback_client,
            config,
            config_loaded: Arc::new(AtomicBool::new(false)),
            upload_queue_stats: std::sync::OnceLock::new(),
            turn_delta_tx,
        }
    }

    pub fn local_only(session_id: impl Into<String>) -> Self {
        Self::new(session_id, None, FeedbackManagerConfig::default())
    }

    pub(crate) fn set_upload_queue_stats(
        &self,
        stats: Arc<xai_file_utils::queue::UploadQueueStats>,
    ) {
        let _ = self.upload_queue_stats.set(stats);
    }

    pub fn signals_handle(&self) -> SessionSignalsHandle {
        self.signals_handle.clone()
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn is_enabled(&self) -> bool {
        self.config.feedback_enabled
    }

    pub fn feedback_client(&self) -> Option<&FeedbackClient> {
        self.feedback_client.as_ref()
    }

    pub fn client_type(&self) -> prod_mc_cli_chat_proxy_types::feedback_types::ClientType {
        self.config.client_type
    }

    /// Build and submit text feedback from the `/feedback` slash command.
    pub(crate) async fn submit_text_feedback(
        &self,
        text: String,
        session_data: SessionFeedbackData,
        persistence_tx: Option<&tokio::sync::mpsc::UnboundedSender<PersistenceMsg>>,
        telemetry_enabled: bool,
    ) -> SubmitOutcome {
        let sh = self.signals_handle();
        let (signals, tool_outcomes) = tokio::join!(sh.snapshot(), sh.last_turn_tool_outcomes());
        let signals = signals.unwrap_or_default();
        let turn_number = signals.turn_count.saturating_sub(1) as i64;
        let tool_outcomes: Vec<FeedbackToolOutcome> = tool_outcomes
            .into_iter()
            .map(|o| FeedbackToolOutcome {
                tool_name: o.tool_name,
                calls: o.successes + o.failures,
                failures: o.failures,
            })
            .collect();

        let mut submission = new_submission(
            self.session_id.clone(),
            self.config.client_type,
            FeedbackContent::Text(text),
        );
        submission.turn_number = Some(turn_number);
        submission.model_id = session_data.model_id;
        submission.resolved_model_id = session_data.resolved_model_id;
        submission.reasoning_effort = session_data
            .reasoning_effort
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        submission.last_user_message = None;
        submission.last_assistant_message = None;
        submission.tool_outcomes = tool_outcomes;
        submission.session_cwd = Some(session_data.session_cwd);
        submission.compaction_count = Some(signals.compaction_count as i64);
        submission.context_window_usage = Some(signals.context_window_usage);
        submission.context_tokens_used = Some(signals.context_tokens_used);
        submission.context_window_tokens = Some(signals.context_window_tokens);
        submission.client_version = session_data.client_version;

        let author_identity =
            crate::util::user_identity::cached_identity(self.config.user.as_ref()).await;

        submit_feedback_workflow(
            &mut submission,
            self.feedback_client.as_ref(),
            persistence_tx,
            SubmitFeedbackOptions {
                solicited: false,
                telemetry_enabled,
                author_identity,
            },
        )
        .await
    }

    /// Load feedback heuristics config from the backend.
    /// This is called automatically in run_sync_loop but can be called manually.
    /// Does not block: errors are logged and defaults are used.
    #[tracing::instrument(name = "feedback.load_config", skip_all, fields(
        session_id = %self.session_id,
    ))]
    pub async fn load_config(&self) {
        let Some(client) = &self.feedback_client else {
            return; // No client, use defaults
        };

        if self.config.feedback_enabled {
            match client.get_feedback_config().await {
                Ok(config) => {
                    let mut heuristics = self.heuristics.write().await;
                    heuristics.update_config(&config);
                    self.config_loaded.store(true, Ordering::Relaxed);
                    tracing::info!(
                        session_id = %self.session_id,
                        config_id = %config.config_id,
                        config_version = config.config_version,
                        enabled = config.enabled,
                        "Loaded feedback heuristics config from server"
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        session_id = %self.session_id,
                        error = %e,
                        "Failed to load feedback heuristics config, using defaults"
                    );
                }
            }
        }
    }

    /// Evaluate heuristics and return a FeedbackRequest if one should be sent.
    /// Call this after each turn to check if feedback should be requested.
    /// The tier was already triggered this session.
    #[tracing::instrument(name = "feedback.maybe_request_feedback", skip_all, fields(
        session_id = %self.session_id,
    ))]
    pub async fn maybe_request_feedback(
        &self,
        prompt_id: Option<String>,
    ) -> Option<FeedbackRequest> {
        if !self.config.feedback_enabled {
            return None;
        }

        let signals = self.signals_handle.snapshot().await?;
        let mut heuristics = self.heuristics.write().await;

        // Check if heuristics are globally enabled (from server config)
        if !heuristics.is_enabled() {
            return None;
        }

        let eval = heuristics.evaluate(&signals);

        if let (true, Some(trigger_condition)) =
            (eval.should_request, eval.trigger_condition.as_ref())
        {
            let tier = trigger_condition.tier;
            let feedback_mode = heuristics.feedback_mode(tier);
            let dismissible = heuristics.dismissible(tier);
            let prompt = heuristics.prompt(tier);
            let request = FeedbackRequest::with_mode(
                self.session_id.clone(),
                trigger_condition.clone(),
                feedback_mode,
                dismissible,
                Some(prompt),
            );
            tracing::info!(
                session_id = %self.session_id,
                tier = ?request.tier,
                trigger_type = %request.trigger_type,
                feedback_mode = ?request.feedback_mode,
                "Feedback request triggered"
            );

            self.record_feedback_request(&request, trigger_condition, feedback_mode, prompt_id)
                .await;

            return Some(request);
        }

        None
    }

    /// Engineers developing clients can call this via the `x.ai/debug/trigger_feedback` ACP extension method.
    /// When a `feedback_client` is configured, the request is also recorded via the feedback API, exactly like a real trigger.
    /// The subsequent `complete_request` / `dismiss_request` round-trip from the client then works end-to-end.
    #[tracing::instrument(name = "feedback.force_feedback_request", skip_all, fields(
        session_id = %self.session_id,
    ))]
    pub(crate) async fn force_feedback_request(
        &self,
        tier: FeedbackTier,
        mode: FeedbackMode,
    ) -> FeedbackRequest {
        use crate::session::feedback::TriggerSignalSnapshot;

        let condition = TriggerCondition {
            tier,
            condition: "debug/trigger_feedback (manual test trigger)".to_string(),
            signal_snapshot: TriggerSignalSnapshot {
                turn_count: 0,
                tool_calls_count: 0,
                compactions_count: 0,
                errors_count: 0,
                cancellations_count: 0,
                has_reverted: false,
            },
        };

        // Manual/debug triggers are always dismissible regardless of tier config
        let request = FeedbackRequest::with_mode(
            self.session_id.clone(),
            condition.clone(),
            mode,
            true,
            None,
        );

        self.record_feedback_request(&request, &condition, mode, None)
            .await;

        request
    }

    /// This is a best-effort operation: errors are logged but do not prevent the request from being sent to the client.
    #[tracing::instrument(name = "feedback.record_feedback_request", skip_all, fields(
        session_id = %self.session_id,
    ))]
    async fn record_feedback_request(
        &self,
        request: &FeedbackRequest,
        trigger_condition: &TriggerCondition,
        feedback_mode: FeedbackMode,
        prompt_id: Option<String>,
    ) {
        let Some(client) = &self.feedback_client else {
            return;
        };

        let input = CreateFeedbackRequestInput {
            request_id: request.request_id.clone(),
            session_id: self.session_id.clone(),
            client_type: self.config.client_type,
            feedback_mode,
            feedback_prompt: Some(request.prompt.clone()),
            priority: tier_to_priority(trigger_condition.tier),
            trigger_type: request.trigger_type.clone(),
            trigger_reason: Some(trigger_condition.trigger_reason()),
            context_type: Some(ContextType::Session),
            context_message_ids: vec![],
            expires_at: None,
            experiment_id: None,
            trigger_condition: serde_json::to_value(trigger_condition).ok(),
            prompt_id,
        };

        match with_one_shot_auth_retry(client, || client.create_feedback_request(&input)).await {
            Ok(response) => {
                tracing::debug!(
                    request_id = %response.request_id,
                    "Feedback request recorded with feedback API"
                );
            }
            Err(e) => {
                tracing::warn!(
                    request_id = %request.request_id,
                    error = %e,
                    "Failed to record feedback request (continuing anyway)"
                );
            }
        }
    }

    /// The signals actor accumulates tool calls, errors, and latency continuously, so the snapshot captures the full diff since the previous turn's.
    /// The caller provides the `TurnDeltaSnapshot` it took (each take advances the delta baseline), so this never advances it again.
    /// The POST runs on the turn-delta worker; errors are logged and never block the turn flow.
    #[tracing::instrument(skip_all, fields(session_id = %self.session_id))]
    pub(crate) async fn send_turn_delta_with_snapshot(
        &self,
        snapshot: Option<&TurnDeltaSnapshot>,
        request_id: Option<String>,
        turn_duration_ms: Option<i64>,
        turn_outcome: TurnOutcome,
    ) {
        if !self.config.telemetry_enabled {
            tracing::debug!("Turn delta skipped: telemetry is disabled");
            return;
        }

        tracing::debug!("Turn delta: sending pre-captured snapshot");

        let Some(turn_delta_tx) = &self.turn_delta_tx else {
            tracing::debug!("Turn delta skipped: no feedback client configured");
            return;
        };

        let Some(snapshot) = snapshot else {
            tracing::debug!(
                ?turn_outcome,
                "Turn delta skipped: no snapshot (signals actor shut down)"
            );
            return;
        };

        let (fb_requests_sent, fb_last_request_at) = {
            let h = self.heuristics.read().await;
            (h.requests_sent(), h.last_request_at())
        };
        let delta = snapshot_to_turn_delta(
            snapshot,
            self.config.client_type,
            request_id,
            fb_requests_sent,
            fb_last_request_at,
            self.config.loc_tracking_enabled,
            turn_duration_ms,
            turn_outcome,
        );

        let turn = delta.turn_number;
        if let Err(err) = turn_delta_tx.try_send(TurnDeltaJob::Post(Box::new(delta))) {
            tracing::warn!(
                session_id = %self.session_id,
                turn,
                capacity = TURN_DELTA_QUEUE_CAPACITY,
                error = %err,
                "Turn delta dropped: the post queue is full or its worker is gone"
            );
        }
    }

    /// Wait until every turn delta queued so far has posted, or `deadline` passes.
    async fn flush_turn_deltas(&self, deadline: tokio::time::Instant) {
        let Some(turn_delta_tx) = &self.turn_delta_tx else {
            return;
        };
        let (reached, wait) = oneshot::channel();
        let flushed = tokio::time::timeout_at(deadline, async {
            turn_delta_tx
                .send(TurnDeltaJob::Barrier(reached))
                .await
                .ok()?;
            wait.await.ok()
        })
        .await;
        if flushed.is_err() {
            tracing::warn!(
                session_id = %self.session_id,
                "Turn deltas still posting at exit; not waiting for them"
            );
        }
    }

    /// Returns Ok(()) if sync succeeded or was skipped (no client).
    pub async fn sync_signals(&self) -> anyhow::Result<()> {
        self.sync_signals_inner(false).await
    }

    /// Force-sync current signals to the analytics backend, bypassing the cooldown check.
    /// Used for the final sync on shutdown to ensure no data is lost.
    pub(crate) async fn force_sync_signals(&self) -> anyhow::Result<()> {
        self.sync_signals_inner(true).await
    }

    /// On `force` (the process-exit final sync), skip the HTTP POST when the session has no turns or tool calls, so exit cannot hang on slow egress.
    /// Periodic sync (`force=false`) still may send empty snapshots.
    async fn sync_signals_inner(&self, force: bool) -> anyhow::Result<()> {
        if !self.config.telemetry_enabled {
            return Ok(());
        }

        let Some(client) = &self.feedback_client else {
            return Ok(());
        };

        if !force && !self.signals_handle.check_and_mark_sync().await {
            return Ok(());
        }

        if let Some(stats) = self.upload_queue_stats.get() {
            self.signals_handle.snapshot_gcs_queue(stats);
        }

        let Some(signals) = self.signals_handle.snapshot().await else {
            return Ok(());
        };

        // Empty session at exit: no reportable activity, so skip the analytics POST
        if force && !signals_are_reportable(&signals) {
            tracing::debug!(
                session_id = %self.session_id,
                "Skipping final signal sync on empty session"
            );
            return Ok(());
        }

        let update = signals_to_update(&signals, self.config.client_type);

        match client.update_signals(&self.session_id, &update).await {
            Ok(_) => {
                tracing::debug!(
                    session_id = %self.session_id,
                    turns = signals.turn_count,
                    "Synced session signals to analytics backend"
                );
                Ok(())
            }
            Err(e) => {
                tracing::warn!(
                    session_id = %self.session_id,
                    error = %e,
                    "Failed to sync session signals"
                );
                Err(e)
            }
        }
    }

    /// Attempt OIDC token refresh after a 401 and retry the signal sync once.
    /// Returns the classified outcome for `handle_auth_outcome` to act on.
    /// Prefers waiting for the proactive-refresh task or main-request-path recovery over driving a `ServerRejected` refresh itself.
    async fn try_refresh_and_retry_sync(&self) -> SyncAuthOutcome {
        let Some(client) = &self.feedback_client else {
            return SyncAuthOutcome::Unrecoverable;
        };
        if !client.has_token_refresher() {
            return SyncAuthOutcome::Unrecoverable;
        }
        // 1. Wait briefly for the proactive refresh or main-path recovery to land a fresh token before driving our own ServerRejected.
        let refreshed = client.wait_for_token_refresh(Duration::from_secs(3)).await;
        // 2. If nobody refreshed, drive our own recovery as fallback.
        if !refreshed && !client.try_refresh_credentials().await {
            if client.is_auth_permanently_failed() {
                return SyncAuthOutcome::Permanent;
            }
            return SyncAuthOutcome::Transient;
        }
        // Any error after a successful refresh counts as a transient tick, so the consecutive-failure cap stays in effect
        // That covers a pathological flap (401, then refresh OK, then 5xx)
        // It also covers the rare sibling-rotation race where the IdP cache got re-set between our refresh and our retry
        match self.sync_signals().await {
            Ok(_) => SyncAuthOutcome::Recovered,
            Err(e) if client.is_auth_permanently_failed() => {
                tracing::warn!(
                    session_id = %self.session_id,
                    error = %e,
                    "Signal sync retry failed; IdP confirmed permanent failure"
                );
                SyncAuthOutcome::Permanent
            }
            Err(e) => {
                tracing::warn!(
                    session_id = %self.session_id,
                    error = %e,
                    "Signal sync retry failed after successful token refresh"
                );
                SyncAuthOutcome::Transient
            }
        }
    }

    /// Loads feedback heuristics config on startup.
    /// This should be spawned as a background task.
    #[tracing::instrument(skip_all, parent = None, fields(session_id = %self.session_id))]
    pub async fn run_sync_loop(self: Arc<Self>, cancel: tokio_util::sync::CancellationToken) {
        self.load_config().await;

        let mut interval = tokio::time::interval(self.config.sync_interval);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut consecutive_auth_failures: u8 = 0;

        loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    // Exit paths that need a final sync call `FeedbackManager::shutdown`, which owns the budgeted force-sync and drain
                    // Cancel alone must not double-POST or hang on a dead analytics endpoint
                    tracing::debug!("Feedback sync loop cancelled");
                    break;
                }
                _ = interval.tick() => {
                    match self.sync_signals().await {
                        Ok(_) => {
                            consecutive_auth_failures = 0;
                        }
                        Err(e) if is_forbidden_error(&e) => {
                            tracing::warn!(
                                session_id = %self.session_id,
                                error = %e,
                                "Signals sync loop stopped: 403 forbidden (session ownership mismatch)"
                            );
                            xai_grok_telemetry::unified_log::warn(
                                "signals sync loop stopped: 403 forbidden",
                                Some(&self.session_id),
                                None,
                            );
                            break;
                        }
                        Err(e) if is_auth_error(&e) => {
                            let outcome = self.try_refresh_and_retry_sync().await;
                            if handle_auth_outcome(
                                outcome,
                                &mut consecutive_auth_failures,
                                &self.session_id,
                            )
                            .is_break()
                            {
                                break;
                            }
                        }
                        Err(e) => {
                            tracing::warn!(
                                session_id = %self.session_id,
                                error = %e,
                                "Periodic signal sync failed"
                            );
                            // Non-auth error does not touch the counter.
                        }
                    }
                }
            }
        }
    }

    /// Force-sync with [`SHUTDOWN_SIGNAL_SYNC_TIMEOUT`].
    /// Empty sessions and telemetry-off are no-ops inside [`Self::sync_signals_inner`].
    async fn bounded_final_sync(&self, deadline: tokio::time::Instant) {
        match tokio::time::timeout_at(deadline, self.force_sync_signals()).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::warn!(
                    session_id = %self.session_id,
                    error = %e,
                    "Final signal sync failed during exit"
                );
            }
            Err(_) => {
                tracing::warn!(
                    session_id = %self.session_id,
                    timeout_ms = SHUTDOWN_SIGNAL_SYNC_TIMEOUT.as_millis() as u64,
                    "Final signal sync timed out during exit; continuing"
                );
            }
        }
    }

    /// Shutdown: turn-delta flush and final signal sync (one shared budget), optional upload drain, then signals actor stop.
    /// For an empty session (no turns or tool calls), `sync_signals_inner(force)` skips the analytics POST; drain is skipped when pending is also 0.
    /// Non-empty drains use `min(config.drain_timeout, cap)` (default cap 5s, `GROK_SESSION_EXIT_DRAIN_SECS` up to hard max 7s).
    pub async fn shutdown(&self, queue: Option<&xai_file_utils::queue::UploadQueue>) {
        let pending = queue
            .map(|q| q.stats().pending.load(Ordering::Relaxed))
            .unwrap_or(0);
        // Snapshot before final sync/shutdown so drain can still see activity after the signals actor is torn down later
        let reportable = match self.signals_handle.snapshot().await {
            Some(s) => signals_are_reportable(&s),
            None => false,
        };

        // (1) Queued turn deltas (an exit cancel's row is the last one), then the final force-sync,
        // under one budget so exit stays inside the agent join grace.
        // The telemetry-off and empty-session checks live in sync_signals_inner.
        let deadline = tokio::time::Instant::now() + SHUTDOWN_SIGNAL_SYNC_TIMEOUT;
        self.flush_turn_deltas(deadline).await;
        self.bounded_final_sync(deadline).await;

        // (2) Drain only when needed: an empty session with zero pending is skipped
        if let Some(queue) = queue {
            if pending == 0 && !reportable {
                tracing::debug!(
                    session_id = %self.session_id,
                    "Skipping upload drain on empty session with nothing pending"
                );
            } else {
                let budget = if pending == 0 {
                    SHUTDOWN_EMPTY_DRAIN_TIMEOUT
                } else {
                    nonempty_drain_budget(self.config.drain_timeout)
                };
                let remaining = queue.drain(budget).await;
                if remaining > 0 {
                    let pending_bytes = queue.stats().pending_bytes.load(Ordering::Relaxed);
                    tracing::warn!(
                        session_id = %self.session_id,
                        remaining,
                        pending_bytes,
                        budget_ms = budget.as_millis() as u64,
                        "Upload queue drain incomplete, {} items deferred to next-session recovery ({} bytes pending)",
                        remaining,
                        pending_bytes
                    );
                } else {
                    tracing::debug!(
                        session_id = %self.session_id,
                        "Upload queue drained successfully"
                    );
                }
            }
        }

        self.signals_handle.shutdown();
    }
}

/// Bound on the final signals POST at process exit.
/// Prefer a fast exit over waiting out a hung analytics endpoint; session metrics are best-effort.
pub(crate) const SHUTDOWN_SIGNAL_SYNC_TIMEOUT: Duration = Duration::from_secs(2);

/// Default ceiling on non-empty upload-queue drain at process exit.
/// Keeps sync and drain under [`crate::agent::activity::SESSION_FLUSH_GRACE`] with residual time for hooks/memory.
/// Override with `GROK_SESSION_EXIT_DRAIN_SECS` (still hard-capped by [`SHUTDOWN_DRAIN_HARD_MAX`]).
const SHUTDOWN_DRAIN_CAP: Duration = Duration::from_secs(5);

/// Absolute max non-empty drain at process exit.
/// The 10s flush grace, less the 2s signal-sync budget and the turn-end queue's two 250ms waits, leaves 7.5s; held at 7s for residual.
pub(crate) const SHUTDOWN_DRAIN_HARD_MAX: Duration = Duration::from_secs(7);

/// When nothing is pending, only wait this long for the upload worker to exit after the shutdown signal; in practice this takes milliseconds.
const SHUTDOWN_EMPTY_DRAIN_TIMEOUT: Duration = Duration::from_millis(500);

/// Non-empty drain wait: honor config (tests / shorter defaults) but never exceed the process-exit cap.
/// Fleets on slow networks may raise it with `GROK_SESSION_EXIT_DRAIN_SECS`, up to [`SHUTDOWN_DRAIN_HARD_MAX`].
/// Raising it does not slow the empty-session fast path.
fn nonempty_drain_budget(config_timeout: Duration) -> Duration {
    let cap = std::env::var("GROK_SESSION_EXIT_DRAIN_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(SHUTDOWN_DRAIN_CAP)
        .min(SHUTDOWN_DRAIN_HARD_MAX)
        // A zero or garbage env value must not skip the drain entirely
        .max(Duration::from_secs(1));
    config_timeout.min(cap)
}

/// Used to skip the exit force_sync POST and the empty upload drain when a session exits with nothing to report.
fn signals_are_reportable(s: &crate::session::signals::SessionSignals) -> bool {
    s.turn_count > 0 || s.tool_call_count > 0
}

// Auth outcome handler used by run_sync_loop on 401.

/// Max consecutive failed sync ticks tolerated before stopping the loop.
/// ~10 minutes at the default 60s interval.
const MAX_CONSECUTIVE_AUTH_FAILURES: u8 = 10;

/// Telemetry `reason` discriminators on the `signals sync loop stopped permanently` event.
/// Pinned because alerts filter on these strings.
const REASON_AUTH_PERMANENT_FAILURE: &str = "auth_permanent_failure";
const REASON_NO_CLIENT_OR_REFRESHER: &str = "no_client_or_refresher";

const LOG_TITLE_TRANSIENT: &str = "signals sync transient auth failure";
const LOG_TITLE_STOPPED_PERMANENTLY: &str = "signals sync loop stopped permanently";

/// Classification of one 401-recovery attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SyncAuthOutcome {
    /// Refresh and retry succeeded.
    Recovered,
    /// Refresh or retry failed transiently (lock timeout, network, sibling race, post-refresh 5xx).
    /// Increment the counter and retry next tick.
    Transient,
    /// IdP confirmed a terminal failure (`invalid_grant` / `invalid_client`).
    /// Only re-login will recover.
    Permanent,
    /// No client or no refresher configured, so nothing to retry.
    Unrecoverable,
}

fn handle_auth_outcome(
    outcome: SyncAuthOutcome,
    consecutive_auth_failures: &mut u8,
    session_id: &str,
) -> ControlFlow<()> {
    match outcome {
        SyncAuthOutcome::Recovered => {
            *consecutive_auth_failures = 0;
            tracing::info!(
                session_id = %session_id,
                "Signal sync recovered after token refresh"
            );
            ControlFlow::Continue(())
        }
        SyncAuthOutcome::Transient => {
            *consecutive_auth_failures = consecutive_auth_failures.saturating_add(1);
            tracing::warn!(
                session_id = %session_id,
                consecutive_failures = *consecutive_auth_failures,
                max = MAX_CONSECUTIVE_AUTH_FAILURES,
                "Signals sync transient auth failure"
            );
            xai_grok_telemetry::unified_log::warn(
                LOG_TITLE_TRANSIENT,
                Some(session_id),
                Some(serde_json::json!({
                    "consecutive_failures": *consecutive_auth_failures,
                    "max": MAX_CONSECUTIVE_AUTH_FAILURES,
                })),
            );
            if *consecutive_auth_failures >= MAX_CONSECUTIVE_AUTH_FAILURES {
                tracing::warn!(
                    session_id = %session_id,
                    consecutive_failures = *consecutive_auth_failures,
                    "Signals sync loop stopped: consecutive transient auth failures"
                );
                xai_grok_telemetry::unified_log::warn(
                    "signals sync loop stopped: consecutive transient auth failures",
                    Some(session_id),
                    Some(serde_json::json!({
                        "consecutive_failures": *consecutive_auth_failures,
                        "max": MAX_CONSECUTIVE_AUTH_FAILURES,
                    })),
                );
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        }
        SyncAuthOutcome::Permanent => {
            tracing::warn!(
                session_id = %session_id,
                reason = REASON_AUTH_PERMANENT_FAILURE,
                "Signals sync loop stopped: IdP confirmed permanent auth failure"
            );
            xai_grok_telemetry::unified_log::warn(
                LOG_TITLE_STOPPED_PERMANENTLY,
                Some(session_id),
                Some(serde_json::json!({ "reason": REASON_AUTH_PERMANENT_FAILURE })),
            );
            ControlFlow::Break(())
        }
        SyncAuthOutcome::Unrecoverable => {
            tracing::warn!(
                session_id = %session_id,
                reason = REASON_NO_CLIENT_OR_REFRESHER,
                "Signals sync loop stopped: no client or no refresher configured"
            );
            xai_grok_telemetry::unified_log::warn(
                LOG_TITLE_STOPPED_PERMANENTLY,
                Some(session_id),
                Some(serde_json::json!({ "reason": REASON_NO_CLIENT_OR_REFRESHER })),
            );
            ControlFlow::Break(())
        }
    }
}

/// Check if an error is an HTTP 401 Unauthorized response.
/// Uses typed downcast on [`FeedbackApiError`] instead of string matching, so it stays correct even if error messages change.
fn is_auth_error(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<FeedbackApiError>()
        .is_some_and(|e| e.is_unauthorized())
}

/// Check if an error is an HTTP 403 Forbidden response.
/// 403 from the signals endpoint means the session does not belong to the current user, a permanent condition that will never self-resolve.
fn is_forbidden_error(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<FeedbackApiError>()
        .is_some_and(|e| e.is_forbidden())
}

/// Run `op` once; on 401, wait for an in-flight refresh to land, then retry once.
/// Prefers waiting for the proactive-refresh task or main-request-path recovery over driving a `ServerRejected` refresh itself.
/// That avoids amplifying 401 bursts during token-expiry windows.
async fn with_one_shot_auth_retry<T, F, Fut>(
    client: &FeedbackClient,
    mut op: F,
) -> anyhow::Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<T>>,
{
    match op().await {
        Ok(v) => Ok(v),
        Err(e) if is_auth_error(&e) => {
            // 1. Wait briefly for the proactive refresh or main-path recovery to land a fresh token.
            let refreshed = client.wait_for_token_refresh(Duration::from_secs(3)).await;
            // 2. If nobody refreshed, drive our own recovery as fallback.
            if refreshed || client.try_refresh_credentials().await {
                op().await
            } else {
                Err(e)
            }
        }
        Err(e) => Err(e),
    }
}

/// Convert a FeedbackTier to a priority value (1-10, higher is more important).
fn tier_to_priority(tier: crate::session::feedback::FeedbackTier) -> i32 {
    use crate::session::feedback::FeedbackTier;
    match tier {
        FeedbackTier::Tier1 => 5, // Standard engagement
        FeedbackTier::Tier2 => 6, // Complex session with recovery
        FeedbackTier::Tier3 => 7, // Recovery from friction
    }
}

