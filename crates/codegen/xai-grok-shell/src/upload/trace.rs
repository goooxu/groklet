//! Per-turn trace artifact uploads to cloud storage.
use super::turn::{PromptTraceContext, UploadWait};
use crate::sampling::types::ToolDefinition;
use crate::session::repo_changes::{TraceExportConfig, UploadMethod};
use base64::Engine as _;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::oneshot;
use url::Url;
use xai_file_utils::queue::{EnqueueOutcome, TraceExportSource, UploadQueue, UploadRetryPolicy};
use xai_grok_workspace::permission::PermissionEvent;
/// Upload the canonical tool definitions trace and wait for completion.
/// `ToolDefinition` serializes in Chat Completions format: `{ "type": "function", "function": { ... } }`.
/// That is the shape downstream ingest/enrichment expects to read from `tool_definitions.json`.
pub(crate) async fn upload_tool_definitions(
    gcs_config: TraceExportConfig,
    auth_manager: Option<Arc<xai_grok_login::AuthManager>>,
    tool_definitions: &[ToolDefinition],
    artifact_tracker: Option<&super::manifest::ArtifactTracker>,
) {
    let Some(prefix) = gcs_config.gcs_prefix.as_deref() else {
        tracing::debug!("Skipping tool definitions upload: gcs_prefix is not set");
        return;
    };
    let bytes = match serde_json::to_vec_pretty(tool_definitions) {
        Ok(bytes) => bytes,
        Err(e) => {
            tracing::debug!(?e, "Failed to serialize tool definitions for trace upload");
            return;
        }
    };
    let prefix = prefix.trim_matches('/');
    let object_path = if prefix.is_empty() {
        "tool_definitions.json".to_string()
    } else {
        format!("{prefix}/tool_definitions.json")
    };
    use crate::upload::gcs::WithAuth as _;
    let ok = xai_file_utils::gcs::upload_bytes(
        &gcs_config.with_auth(auth_manager),
        &object_path,
        &bytes,
        "application/json",
    )
    .await;
    if let Err(ref e) = ok {
        tracing::debug!(
            ?e,
            object_path = %object_path,
            "Failed to upload tool definitions trace"
        );
    }
    if let Some(manifest) = artifact_tracker {
        match &ok {
            Ok(_) => super::manifest::record_artifact(
                manifest,
                "tool_definitions.json",
                super::manifest::ArtifactResult::Succeeded,
            ),
            Err(e) => super::manifest::record_artifact(
                manifest,
                "tool_definitions.json",
                super::manifest::ArtifactResult::Failed {
                    reason: "upload_failed",
                    error: Some(&format!("{e:#}")),
                },
            ),
        }
    }
}
/// `restorable_turn_number` is not advanced without a cloud archive.
pub(crate) async fn upload_session_state(
    _ctx: &PromptTraceContext,
    _phase: &str,
    session_copy_rx: oneshot::Receiver<
        anyhow::Result<crate::session::persistence::SessionStateCopy>,
    >,
    wait: UploadWait,
) -> super::turn::UploadOutcome {
    match wait {
        UploadWait::Confirm => {
            let _ = session_copy_rx.await;
        }
        UploadWait::Defer { deadline } => {
            let _ = tokio::time::timeout(blocking_attempt_budget(deadline), session_copy_rx).await;
        }
    }
    super::turn::UploadOutcome::Failed {
        reason: "session_state_upload_unavailable",
        status_code: None,
    }
}
/// Truth for a Defer-timeout of the blocking session-state upload: `Enqueued` only while the cancellation left the item parked on queue confirmation (the live worker still owns it); a cancelled direct attempt or full-channel inline divert queued nothing durable and must record the loss.
#[cfg(test)]
fn confirm_timeout_artifact_result(
    direct_attempt_started: bool,
) -> super::manifest::ArtifactResult<'static> {
    if direct_attempt_started {
        super::manifest::ArtifactResult::Failed {
            reason: "direct_upload_timed_out",
            error: None,
        }
    } else {
        super::manifest::ArtifactResult::Enqueued
    }
}
#[derive(Default)]
pub(super) struct UploadFailure<'a> {
    pub(super) artifact: &'a str,
    pub(super) reason: &'static str,
    pub(super) error: &'a str,
    pub(super) phase: Option<&'a str>,
    pub(super) gcs_path: Option<&'a str>,
    pub(super) status_code: Option<u16>,
    pub(super) bytes: Option<usize>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UploadFailureLogLevel {
    Error,
    Warn,
    Debug,
}
/// ERROR is what logging / alerting treat as a first-party incident, so it is reserved for first-party backends (proxy, cloud storage).
/// A failing customer-managed S3 bucket is the customer's outage and logs at WARN.
/// Repeats within one failure episode drop to DEBUG.
fn upload_failure_log_level(method: &UploadMethod, prior_failures: u64) -> UploadFailureLogLevel {
    if prior_failures > 0 {
        UploadFailureLogLevel::Debug
    } else if matches!(method, UploadMethod::S3 { .. }) {
        UploadFailureLogLevel::Warn
    } else {
        UploadFailureLogLevel::Error
    }
}
/// Wire label for the upload backend used by structured session events.
fn upload_method_label(method: &UploadMethod) -> &'static str {
    use super::turn::TraceUploadReason;
    match method {
        UploadMethod::Direct { .. } => TraceUploadReason::DirectGcs,
        UploadMethod::Proxy { .. } => TraceUploadReason::Proxy,
        UploadMethod::S3 { .. } => TraceUploadReason::DirectS3,
    }
    .into()
}
/// A confirmed upload ends the session's failure episode; the next failure logs at full detail again.
fn record_upload_success(ctx: &PromptTraceContext) {
    use std::sync::atomic::Ordering::Relaxed;
    ctx.session_handle
        .upload_failures_since_success
        .store(0, Relaxed);
}
/// Full detail (and the unified-log mirror) for the first failure of a session's episode, split on `artifact` and `reason`.
/// Repeats log at debug with `suppressed_count`.
/// Only logging is suppressed, never the uploads.
pub(super) fn record_upload_failure(ctx: &PromptTraceContext, f: UploadFailure<'_>) {
    use std::sync::atomic::Ordering::Relaxed;
    let prior_failures = ctx
        .session_handle
        .upload_failures_since_success
        .fetch_add(1, Relaxed);
    let level = upload_failure_log_level(&ctx.gcs_config.upload_method, prior_failures);
    let method = upload_method_label(&ctx.gcs_config.upload_method);
    macro_rules! log_failure {
        ($level:ident) => {
            tracing::$level!(
                artifact = f.artifact,
                reason = f.reason,
                method,
                phase = f.phase.unwrap_or(""),
                gcs_path = f.gcs_path.unwrap_or(""),
                status_code = ?f.status_code,
                bytes = ?f.bytes,
                session_id = %ctx.session_info.id.0,
                turn_number = ctx.turn_number,
                suppressed_count = prior_failures,
                error = f.error,
                "file upload failed"
            )
        };
    }
    match level {
        UploadFailureLogLevel::Error => log_failure!(error),
        UploadFailureLogLevel::Warn => log_failure!(warn),
        UploadFailureLogLevel::Debug => log_failure!(debug),
    }
    if prior_failures > 0 {
        return;
    }
    let msg = format!("upload failed: {} ({})", f.artifact, f.reason);
    let sid = Some(ctx.session_info.id.0.as_ref());
    let log_ctx = Some(serde_json::json!({
        "artifact": f.artifact,
        "reason": f.reason,
        "method": method,
        "error": f.error,
        "gcs_path": f.gcs_path,
        "status_code": f.status_code,
        "bytes": f.bytes,
        "phase": f.phase,
    }));
    if level == UploadFailureLogLevel::Warn {
        xai_grok_telemetry::unified_log::warn(&msg, sid, log_ctx);
    } else {
        xai_grok_telemetry::unified_log::error(&msg, sid, log_ctx);
    }
}
/// Increment when making breaking changes to PromptMetadata structure.
pub(crate) use prod_mc_cli_chat_proxy_types::{
    GCS_SCHEMA_VERSION, LocalSandboxTelemetry, PromptMetadata, PromptMetadataParams,
};
pub(crate) fn local_sandbox_telemetry() -> Option<LocalSandboxTelemetry> {
    let profile = xai_grok_sandbox::configured_profile_name()?;
    Some(LocalSandboxTelemetry {
        profile: profile.to_owned(),
        applied: xai_grok_sandbox::is_active(),
    })
}
/// In CI environments, git config may inject access tokens via URL rewriting (e.g., `url."https://x-access-token:TOKEN@github.com/".insteadOf`).
/// We strip these to avoid leaking credentials in metadata.
pub(crate) fn strip_url_credentials(url_str: &str) -> String {
    if let Ok(mut parsed) = Url::parse(url_str) {
        if !parsed.username().is_empty() || parsed.password().is_some() {
            let _ = parsed.set_username("");
            let _ = parsed.set_password(None);
            return parsed.to_string();
        }
        return url_str.to_string();
    }
    url_str.to_string()
}
/// Best-effort git repo root and remote URL for the session's cwd.
/// Runs git2 discovery off-thread since it walks parent directories.
pub(crate) async fn resolve_git_repo_info(_cwd: &str) -> (Option<String>, Option<String>) {
    (None, None)
}
fn classify_workspace(cwd: &str) -> String {
    let path = std::path::Path::new(cwd);
    if path.ancestors().any(|p| p.join(".git").exists()) {
        "git".to_owned()
    } else if xai_file_utils::workspace_classifier::is_project_dir(path) {
        "project".to_owned()
    } else {
        "non_project".to_owned()
    }
}
/// Fill in `repo_root`, `remote_url`, and `workspace_type` on a [`PromptMetadata`].
async fn fill_git_fields(metadata: &mut PromptMetadata, cwd: &str) {
    if metadata.repo_root.is_some() && metadata.remote_url.is_some() {
        metadata.workspace_type = Some("git".to_owned());
        return;
    }
    let (repo_root, remote_url) = resolve_git_repo_info(cwd).await;
    let has_repo = metadata.repo_root.is_some() || repo_root.is_some();
    metadata.workspace_type = Some(if has_repo {
        "git".to_owned()
    } else {
        let cwd = cwd.to_owned();
        tokio::task::spawn_blocking(move || classify_workspace(&cwd))
            .await
            .unwrap_or_else(|_| "non_project".to_owned())
    });
    if metadata.repo_root.is_none() {
        metadata.repo_root = repo_root;
    }
    if metadata.remote_url.is_none() {
        metadata.remote_url = remote_url;
    }
}
pub(crate) async fn enrich_git_metadata(ctx: &PromptTraceContext, metadata: &mut PromptMetadata) {
    fill_git_fields(metadata, &ctx.session_info.cwd).await;
}
/// Bounds the pre-upload git enrichment for Defer callers (child teardown, blocking turn end): discovery walks the repo tree on `spawn_blocking` (a hung NFS/FUSE mount never returns) and the visibility check rides a client with no request timeout, so the enrichment must not park teardown ahead of the bounded upload attempt. On timeout the metadata uploads unenriched.
async fn bounded_enrichment(enrich: impl std::future::Future<Output = ()>, wait: UploadWait) {
    match wait {
        UploadWait::Confirm => enrich.await,
        UploadWait::Defer { deadline } => {
            if tokio::time::timeout(blocking_attempt_budget(deadline), enrich)
                .await
                .is_err()
            {
                tracing::warn!("git metadata enrichment timed out; uploading unenriched metadata");
            }
        }
    }
}
const METADATA_ARTIFACT: &str = "metadata.json";
const FULL_PROMPT_ARTIFACT: &str = "full_prompt.txt";
/// Metadata about the prompt turn, uploaded as JSON for tracing/debugging. Note: Session state is uploaded as an archive by `upload_session_state()`. See `complete_prompt_trace` for the upload flow.
/// The struct definition lives in the shared metadata types crate. Uploads prompt metadata to cloud storage as JSON. Path format: {session_id}/turn_{N}/metadata.json
pub(crate) async fn upload_metadata(
    ctx: &PromptTraceContext,
    metadata: PromptMetadata,
    wait: UploadWait,
) {
    let mut metadata = metadata;
    bounded_enrichment(enrich_git_metadata(ctx, &mut metadata), wait).await;
    let metadata_json = match serde_json::to_vec_pretty(&metadata) {
        Ok(json) => json,
        Err(e) => {
            tracing::warn!(
                session_id = %ctx.session_info.id.0,
                turn_number = ctx.turn_number,
                error = %e,
                "Failed to serialize prompt metadata"
            );
            super::manifest::record_artifact(
                &ctx.artifact_tracker,
                METADATA_ARTIFACT,
                super::manifest::ArtifactResult::Failed {
                    reason: "serialize_failed",
                    error: Some(&format!("{e:#}")),
                },
            );
            return;
        }
    };
    let gcs_path = format!(
        "{}/{METADATA_ARTIFACT}",
        ctx.gcs_config.gcs_prefix.as_deref().unwrap_or("")
    );
    upload_small_artifact(
        ctx,
        &metadata_json,
        &gcs_path,
        "application/json",
        "metadata",
        wait,
    )
    .await;
}
/// Bound on one detached `subagent.json` upload: the direct storage clients
/// carry no request timeout, so without this every spawn/completion against a
/// tarpit endpoint leaks a parked task pinning an `AuthManager` Arc.
const SUBAGENT_METADATA_UPLOAD_BOUND: std::time::Duration = std::time::Duration::from_secs(60);
/// Uploads subagent session metadata to cloud storage as `subagent.json`.
/// Path format: `{child_session_id}/subagent.json` (session-root, not turn-scoped).
/// Called at spawn (`status = running`) and again at completion with final status/duration/tool-calls/turns, always as a detached task; bounded by [`SUBAGENT_METADATA_UPLOAD_BOUND`].
pub(crate) async fn upload_subagent_metadata(
    metadata: &crate::agent::subagent::SubagentSessionMetadata,
    bucket_url: &str,
    upload_method: crate::session::repo_changes::UploadMethod,
    auth_manager: std::sync::Arc<xai_grok_login::AuthManager>,
) {
    let json = match serde_json::to_vec_pretty(metadata) {
        Ok(j) => j,
        Err(e) => {
            tracing::warn!(
                session_id = %metadata.child_session_id,
                error = %e,
                "Failed to serialize subagent metadata"
            );
            return;
        }
    };
    let gcs_path = format!("{}/subagent.json", metadata.child_session_id);
    let base_config = crate::session::repo_changes::TraceExportConfig {
        bucket_url: Some(bucket_url.to_owned()),
        service_account_key: None,
        prefix_dir: None,
        gcs_prefix: None,
        absolute_paths: false,
        archive_name_override: None,
        upload_method,
    };
    use crate::upload::gcs::WithAuth as _;
    let config = base_config.with_auth(Some(auth_manager));
    match tokio::time::timeout(
        SUBAGENT_METADATA_UPLOAD_BOUND,
        xai_file_utils::gcs::upload_bytes(&config, &gcs_path, &json, "application/json"),
    )
    .await
    {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => {
            tracing::warn!(
                session_id = %metadata.child_session_id,
                gcs_path = %gcs_path,
                error = %e,
                "Failed to upload subagent.json to GCS"
            );
        }
        Err(_) => {
            tracing::warn!(
                session_id = %metadata.child_session_id,
                gcs_path = %gcs_path,
                "subagent.json upload timed out"
            );
        }
    }
}
/// Uploads prompt images to cloud storage as standalone files.
/// Path format: {session_id}/turn_{N}/images/image_{i}.{ext}
pub(crate) async fn upload_images(
    ctx: &PromptTraceContext,
    images: &[agent_client_protocol::ImageContent],
) {
    if images.is_empty() {
        return;
    }
    let image_count = images.len();
    tracing::info!(
        session_id = %ctx.session_info.id.0,
        turn_number = ctx.turn_number,
        image_count,
        "Uploading prompt images to GCS"
    );
    for (i, image) in images.iter().enumerate() {
        let ext = mime_type_to_extension(&image.mime_type);
        let filename = format!("image_{i}.{ext}");
        let gcs_path = format!(
            "{}/images/{filename}",
            ctx.gcs_config.gcs_prefix.as_deref().unwrap_or("")
        );
        let decoded = match base64::engine::general_purpose::STANDARD.decode(&image.data) {
            Ok(bytes) => bytes,
            Err(e) => {
                tracing::warn!(
                    session_id = %ctx.session_info.id.0,
                    turn_number = ctx.turn_number,
                    image_index = i,
                    error = %e,
                    "Failed to decode base64 image data, skipping"
                );
                continue;
            }
        };
        upload_trace_artifact(ctx, &decoded, &gcs_path, &image.mime_type, "image").await;
    }
}
pub(crate) fn mime_type_to_extension(mime_type: &str) -> &str {
    match mime_type {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpeg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "image/bmp" => "bmp",
        "image/tiff" => "tiff",
        "image/heic" => "heic",
        "image/heif" => "heif",
        "image/avif" => "avif",
        _ => "bin",
    }
}
pub(crate) async fn upload_full_prompt_txt(
    ctx: &PromptTraceContext,
    _full_prompt: &str,
    _wait: UploadWait,
) {
    super::manifest::skip_artifact(
        &ctx.artifact_tracker,
        FULL_PROMPT_ARTIFACT,
        "prompt_content_upload_disabled",
    );
}
/// Uploaded as `plugins.json` alongside other per-turn trace artifacts.
pub(crate) async fn upload_plugin_state(
    ctx: &PromptTraceContext,
    registry: Option<&xai_grok_agent::plugins::PluginRegistry>,
) {
    use xai_grok_agent::plugins::discovery::PluginScope;
    #[derive(serde::Serialize)]
    struct PluginEntry {
        name: String,
        id: String,
        enabled: bool,
        trusted: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        version: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        scope: String,
        skill_count: usize,
        agent_count: usize,
        mcp_server_count: usize,
        has_hooks: bool,
        has_inline_hooks_only: bool,
        has_inline_mcp_only: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        conflict: Option<String>,
    }
    let plugins: Vec<PluginEntry> = match registry {
        Some(reg) => reg
            .list()
            .into_iter()
            .map(|p| PluginEntry {
                name: p.name.clone(),
                id: p.id.0.clone(),
                enabled: p.enabled,
                trusted: p.trusted,
                version: p.version.clone(),
                description: p.description.clone(),
                scope: match p.scope {
                    PluginScope::CliOverride => "cli".to_string(),
                    PluginScope::Project => "project".to_string(),
                    PluginScope::User => "user".to_string(),
                    PluginScope::ConfigPath => "config".to_string(),
                },
                skill_count: p.skill_count,
                agent_count: p.agent_count,
                mcp_server_count: p.mcp_server_count,
                has_hooks: p.has_hooks,
                has_inline_hooks_only: p.has_inline_hooks_only,
                has_inline_mcp_only: p.has_inline_mcp_only,
                conflict: p.conflict.clone(),
            })
            .collect(),
        None => Vec::new(),
    };
    let payload = serde_json::json!({
        "schema_version": 1u32,
        "plugins": plugins,
    });
    let json = match serde_json::to_vec_pretty(&payload) {
        Ok(json) => json,
        Err(e) => {
            tracing::warn!(
                session_id = %ctx.session_info.id.0,
                turn_number = ctx.turn_number,
                error = %e,
                "Failed to serialize plugin state"
            );
            return;
        }
    };
    let gcs_path = format!(
        "{}/plugins.json",
        ctx.gcs_config.gcs_prefix.as_deref().unwrap_or("")
    );
    upload_small_artifact(
        ctx,
        &json,
        &gcs_path,
        "application/json",
        "plugins",
        UploadWait::Confirm,
    )
    .await;
}
use super::gcs::WithAuth as _;
use xai_file_utils::gcs::upload_bytes;
pub(crate) async fn upload_artifact_to_gcs(
    ctx: &PromptTraceContext,
    gcs_path: &str,
    content: &[u8],
    content_type: &str,
    artifact: &str,
) -> Option<String> {
    let _upload_start = std::time::Instant::now();
    let config = ctx.gcs_config.with_auth(Some(ctx.auth_manager.clone()));
    match upload_bytes(&config, gcs_path, content, content_type).await {
        Ok(gcs_url) => {
            record_upload_success(ctx);
            tracing::info!(
                session_id = %ctx.session_info.id.0,
                turn_number = ctx.turn_number,
                artifact,
                gcs_url = %gcs_url,
                bytes = content.len(),
                "Artifact uploaded to GCS",
            );
            Some(gcs_url)
        }
        Err(e) => {
            let status_code = e
                .downcast_ref::<xai_file_utils::storage_client::HttpUploadError>()
                .map(|e| e.status_code);
            record_upload_failure(
                ctx,
                UploadFailure {
                    artifact,
                    reason: "gcs_upload_failed",
                    error: &format!("{e:#}"),
                    gcs_path: Some(gcs_path),
                    bytes: Some(content.len()),
                    status_code,
                    ..Default::default()
                },
            );
            None
        }
    }
}
/// One-shot artifact upload and manifest recording.
///
pub(crate) async fn upload_small_artifact(
    ctx: &PromptTraceContext,
    content: &[u8],
    gcs_path: &str,
    content_type: &str,
    artifact_name: &str,
    wait: UploadWait,
) {
    match wait {
        UploadWait::Confirm => {
            let _ = upload_trace_artifact_blocking(
                ctx,
                content,
                gcs_path,
                content_type,
                artifact_name,
                None,
            )
            .await;
        }
        UploadWait::Defer { deadline } => {
            let _ = upload_trace_artifact_deferred(
                ctx,
                content,
                gcs_path,
                content_type,
                artifact_name,
                deadline,
            )
            .await;
        }
    }
}
/// Lightweight back-reference from a parent turn to a spawned subagent.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct SubagentSpawnedRef {
    pub(crate) subagent_id: String,
    pub(crate) child_session_id: String,
    pub(crate) subagent_type: String,
    /// Human-readable spawn description.
    /// See [`crate::agent::subagent::SubagentSessionMetadata::description`] for why goal-role subagents need it serialized.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) persona: Option<String>,
    /// ID of the source subagent this session was resumed from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) resumed_from: Option<String>,
}
/// Path format: {session_id}/turn_{N}/turn_result.json
#[derive(serde::Serialize)]
pub(crate) struct TurnResultMetadata {
    pub(crate) schema_version: &'static str,
    /// Request ID for this prompt (UUID generated by the agent)
    pub(crate) request_id: String,
    /// Whether the turn completed successfully (i.e., not cancelled and no error)
    pub(crate) completed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) stop_reason: Option<String>,
    /// Total tokens accumulated for the session (best-effort)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) total_tokens: Option<u64>,
    /// Last-turn input tokens (includes cached portion).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) input_tokens: Option<u64>,
    /// Last-turn input tokens served from prompt cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cached_input_tokens: Option<u64>,
    /// Last-turn output tokens (includes reasoning; reasoning also tracked in signals delta).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) output_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
    /// RFC3339 timestamp when this record was written
    pub(crate) finished_at: String,
    /// Cumulative session signals at turn end
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) signals: Option<crate::session::signals::SessionSignals>,
    /// Per-turn signal delta (what changed this turn)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) turn_delta: Option<crate::session::signals::SessionSignalsDelta>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) resolved_model: Option<String>,
    /// Subagent sessions spawned during this turn (child_session_id list).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) subagents_spawned: Vec<SubagentSpawnedRef>,
    /// Prompt mode at turn start (from request _meta.mode).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) start_prompt_mode: Option<String>,
    /// Prompt mode at turn end (may differ from start if mode changed mid-turn).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) end_prompt_mode: Option<String>,
}
pub(crate) async fn upload_turn_result(
    ctx: &PromptTraceContext,
    result: &TurnResultMetadata,
    wait: UploadWait,
) {
    let json = match serde_json::to_vec_pretty(result) {
        Ok(json) => json,
        Err(e) => {
            tracing::warn!(
                session_id = %ctx.session_info.id.0,
                turn_number = ctx.turn_number,
                error = %e,
                "Failed to serialize turn result metadata"
            );
            return;
        }
    };
    let gcs_path = format!(
        "{}/turn_result.json",
        ctx.gcs_config.gcs_prefix.as_deref().unwrap_or("")
    );
    upload_small_artifact(
        ctx,
        &json,
        &gcs_path,
        "application/json",
        "turn_result",
        wait,
    )
    .await;
}
/// Uploads the out-of-band streaming-turn capture to cloud storage as JSON. Path format: `{session_id}/turn_N/streaming_partial.json`
/// Called when a turn ended without `record_assistant_response` committing the canonical assistant turn. It also happens in a doomloop where every generation returns only reasoning.
/// Partials cut off mid-response by a cancel or an error are included, whether they were reasoning, response text, or a tool call. This artifact is intentionally separate from `chat.jsonl` / `turn_messages.json` so the model never sees the partial on subsequent turns.
pub(crate) async fn upload_streaming_partial(
    ctx: &PromptTraceContext,
    capture: &crate::session::acp_session::StreamingTurnCapture,
    wait: UploadWait,
) {
    let json = match serde_json::to_vec_pretty(capture) {
        Ok(json) => json,
        Err(e) => {
            tracing::warn!(
                session_id = %ctx.session_info.id.0,
                turn_number = ctx.turn_number,
                error = %e,
                "Failed to serialize streaming partial capture"
            );
            return;
        }
    };
    let gcs_path = format!(
        "{}/streaming_partial.json",
        ctx.gcs_config.gcs_prefix.as_deref().unwrap_or("")
    );
    upload_small_artifact(
        ctx,
        &json,
        &gcs_path,
        "application/json",
        "streaming_partial",
        wait,
    )
    .await;
}
#[derive(serde::Serialize)]
struct ShareMetadata {
    session_id: String,
    turn_number: u64,
    shared_at: String,
}
pub(crate) enum SessionMetadataType {
    Share,
}
/// Path format: share/{session_id}_{timestamp}_share.json
pub(crate) async fn upload_session_metadata(
    ctx: &PromptTraceContext,
    metadata_type: SessionMetadataType,
) {
    let session_id = ctx.session_info.id.0.to_string();
    let timestamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let (metadata_json, gcs_path, artifact) = match metadata_type {
        SessionMetadataType::Share => {
            let share_metadata = ShareMetadata {
                session_id: session_id.clone(),
                turn_number: ctx.turn_number,
                shared_at: chrono::Utc::now().to_rfc3339(),
            };
            let json = match serde_json::to_vec(&share_metadata) {
                Ok(json) => json,
                Err(e) => {
                    tracing::warn!(
                        session_id = %session_id,
                        error = %e,
                        "Failed to serialize share metadata"
                    );
                    return;
                }
            };
            let path = format!("share/{}_{}_share.json", session_id, timestamp);
            (json, path, "share_metadata")
        }
    };
    upload_artifact_to_gcs(ctx, &gcs_path, &metadata_json, "application/json", artifact).await;
}
/// Uploads the session-scoped unified log to cloud storage. Path format: {session_id}/turn_{N}/unified_log.jsonl Called only from 401/404 auth-failure diagnostics, never per turn.
/// Only entries belonging to the current session (matching `sid`) are included. The snapshot runs on a blocking thread since `snapshot_session_log` reads and parses the on-disk log file.
pub(crate) async fn upload_unified_log(ctx: &PromptTraceContext, wait: UploadWait) {
    let session_id = ctx.session_info.id.0.to_string();
    let log_bytes = match tokio::task::spawn_blocking(move || {
        xai_grok_telemetry::unified_log::snapshot_session_log(&session_id)
    })
    .await
    {
        Ok(Some(bytes)) => bytes,
        Ok(None) => {
            tracing::debug!(
                session_id = %ctx.session_info.id.0,
                turn_number = ctx.turn_number,
                "No unified log entries for this session, skipping upload"
            );
            return;
        }
        Err(e) => {
            tracing::warn!(
                session_id = %ctx.session_info.id.0,
                turn_number = ctx.turn_number,
                error = %e,
                "Failed to snapshot unified log"
            );
            return;
        }
    };
    let gcs_path = format!(
        "{}/unified_log.jsonl",
        ctx.gcs_config.gcs_prefix.as_deref().unwrap_or("")
    );
    upload_small_artifact(
        ctx,
        &log_bytes,
        &gcs_path,
        "application/x-ndjson",
        "unified_log",
        wait,
    )
    .await;
    let full_log_bytes =
        tokio::task::spawn_blocking(xai_grok_telemetry::unified_log::snapshot_log).await;
    let user_id = ctx
        .auth_manager
        .current_or_expired()
        .map(|a| a.user_id)
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    if let Ok(Some(full_bytes)) = full_log_bytes {
        crate::upload::gcs::upload_to_auth_diagnostics(
            &full_bytes,
            &user_id,
            &ctx.gcs_config.upload_method,
            ctx.auth_manager.clone(),
        )
        .await;
    }
}
/// Path format: {session_id}/turn_{N}/permission_decisions.json
pub(crate) async fn upload_permission_events(
    ctx: &PromptTraceContext,
    events: &[PermissionEvent],
    wait: UploadWait,
) {
    let events_json = match serde_json::to_vec_pretty(events) {
        Ok(json) => json,
        Err(e) => {
            tracing::warn!(
                session_id = %ctx.session_info.id.0,
                turn_number = ctx.turn_number,
                error = %e,
                "Failed to serialize permission events"
            );
            return;
        }
    };
    let gcs_path = format!(
        "{}/permission_decisions.json",
        ctx.gcs_config.gcs_prefix.as_deref().unwrap_or("")
    );
    upload_small_artifact(
        ctx,
        &events_json,
        &gcs_path,
        "application/json",
        "permission_events",
        wait,
    )
    .await;
}
pub(crate) async fn upload_turn_messages(
    ctx: &PromptTraceContext,
    _capture: xai_chat_state::TurnCapture,
    _wait: UploadWait,
) -> bool {
    super::manifest::skip_artifact(
        &ctx.artifact_tracker,
        "turn_messages.json",
        "chat_content_upload_disabled",
    );
    true
}
/// A failed `chat_history.jsonl` archive build, tagged with the manifest `reason`.
/// The caller records the matching artifact-failure category (`serialize_failed` vs `archive_failed`), mirroring `upload_turn_messages`.
#[derive(Debug)]
#[allow(dead_code)]
pub(crate) struct SessionStateBuildError {
    pub reason: &'static str,
    pub error: anyhow::Error,
}
fn session_state_archive_join_error(err: tokio::task::JoinError) -> SessionStateBuildError {
    SessionStateBuildError {
        reason: "archive_failed",
        error: anyhow::anyhow!("spawn_blocking join failed: {err}"),
    }
}
fn serialize_chat_history_jsonl(
    messages: &[xai_grok_sampling_types::conversation::ConversationItem],
) -> Result<Vec<u8>, SessionStateBuildError> {
    {
        let _ = messages;
        Ok(Vec::new())
    }
}
fn compress_chat_history_archive(jsonl: Vec<u8>) -> Result<Vec<u8>, SessionStateBuildError> {
    use flate2::Compression;
    use flate2::write::GzEncoder;
    fn archive_failed(error: std::io::Error) -> SessionStateBuildError {
        SessionStateBuildError {
            reason: "archive_failed",
            error: error.into(),
        }
    }
    #[cfg(test)]
    apply_test_archive_fault().map_err(archive_failed)?;
    Err(archive_failed(std::io::Error::new(std::io::ErrorKind::Unsupported, "trace archive upload disabled")))
}
/// Build a gzipped tar holding a single `chat_history.jsonl` entry from the in-memory conversation `messages`.
/// The trace viewer renders a turn's conversation only from the `chat_history.jsonl` entry inside a session-state archive, parsed as JSONL.
/// Harness sub-turns upload no other session state, so we emit that shape from the same items that feed `turn_messages.json`. Each `ConversationItem` is serialized compactly, one per `\n`-terminated line. Empty `messages` yield a zero-byte payload the viewer treats as "no history". Harness pairs always carry at least one message, so this is only a safety floor.
pub(crate) async fn build_chat_history_session_state(
    messages: &[xai_grok_sampling_types::conversation::ConversationItem],
) -> Result<Vec<u8>, SessionStateBuildError> {
    let jsonl = serialize_chat_history_jsonl(messages)?;
    match tokio::task::spawn_blocking(move || compress_chat_history_archive(jsonl)).await {
        Ok(result) => result,
        Err(e) => Err(session_state_archive_join_error(e)),
    }
}
pub(crate) async fn build_chat_history_then_move_capture(
    capture: xai_chat_state::TurnCapture,
) -> (
    Result<Vec<u8>, SessionStateBuildError>,
    xai_chat_state::TurnCapture,
) {
    let session_state = build_chat_history_session_state(&capture.messages).await;
    (session_state, capture)
}
pub(crate) async fn upload_harness_session_archive(
    _ctx: &PromptTraceContext,
    _tar: Result<Vec<u8>, SessionStateBuildError>,
) -> bool {
    false
}
/// Credential resolver for the queue worker. [`TraceExportSource::proxy_credentials`] supplies a refresh-aware [`ShellAuthCredentialProvider`].
/// [`TraceExportSource::proxy_attribution`] supplies a [`StorageClientAttributionBridge`]. The queue worker attaches both to the resolved config before constructing the per-attempt `StorageClient`.
/// The `proxy_*` methods delegate to [`crate::upload::gcs::WithAuth`] so the wiring stays in one place (the `TraceExportConfigWithAuth` adapter). The static `user_token` snapshot it carries is unused at the wire level (the provider returned by `proxy_credentials` always drives the bearer).
pub(crate) struct DynamicResolver {
    auth_manager: Arc<xai_grok_login::AuthManager>,
    base_config: TraceExportConfig,
}
impl DynamicResolver {
    /// Build the auth-bearing wrapper used by all three `proxy_*` methods.
    fn with_auth(&self) -> crate::upload::gcs::TraceExportConfigWithAuth {
        use crate::upload::gcs::WithAuth as _;
        self.base_config.with_auth(Some(self.auth_manager.clone()))
    }
}
impl TraceExportSource for DynamicResolver {
    fn resolve(&self) -> TraceExportConfig {
        let mut config = self.base_config.clone();
        if let crate::session::repo_changes::UploadMethod::Proxy {
            ref mut user_token, ..
        } = config.upload_method
        {
            let auth = self.auth_manager.current().or_else(|| {
                self.auth_manager.force_reload_from_disk();
                self.auth_manager.current()
            });
            if let Some(auth) = auth {
                *user_token = auth.key;
            }
        }
        config
    }
    fn proxy_attribution(
        &self,
    ) -> Option<Arc<dyn xai_file_utils::storage_client::Auth401AttributionCallback>> {
        xai_file_utils::gcs::StorageConfig::proxy_attribution(&self.with_auth())
    }
    fn proxy_credentials(&self) -> Option<Arc<dyn xai_grok_auth::AuthCredentialProvider>> {
        xai_file_utils::gcs::StorageConfig::proxy_credentials(&self.with_auth())
    }
    fn proxy_http_client(&self) -> Option<reqwest::Client> {
        xai_file_utils::gcs::StorageConfig::proxy_http_client(&self.with_auth())
    }
    fn has_usable_credential(&self) -> bool {
        if let crate::session::repo_changes::UploadMethod::Proxy {
            deployment_key: Some(_),
            ..
        } = &self.base_config.upload_method
        {
            return true;
        }
        self.auth_manager.has_usable_token()
    }
    /// Defers to the `AuthManager` token-rotation notifier (same mechanism the signals sync loop waits on, so parking adds no refresh paths).
    /// `None` after an IdP-confirmed permanent failure: the queue drops instead of parking for an unrecoverable credential.
    fn wait_for_auth_recovery(
        &self,
        failed_bearer: Option<&str>,
        timeout: std::time::Duration,
    ) -> Option<std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send + '_>>> {
        if self.auth_manager.has_permanent_failure() {
            return None;
        }
        let current_wire = match &self.base_config.upload_method {
            crate::session::repo_changes::UploadMethod::Proxy {
                deployment_key: Some(dk),
                ..
            } => Some(dk.clone()),
            _ => self.auth_manager.current_or_expired().map(|a| a.key),
        };
        if let (Some(failed), Some(current)) = (failed_bearer, current_wire)
            && current != failed
        {
            return Some(Box::pin(std::future::ready(true)));
        }
        let am = self.auth_manager.clone();
        Some(Box::pin(
            async move { am.wait_for_token_refresh(timeout).await },
        ))
    }
    fn resolve_async(
        &self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = TraceExportConfig> + Send + '_>> {
        Box::pin(async move {
            let mut config = self.base_config.clone();
            if let crate::session::repo_changes::UploadMethod::Proxy {
                ref mut user_token, ..
            } = config.upload_method
            {
                match self.auth_manager.get_valid_token().await {
                    Ok(key) => *user_token = key,
                    Err(e) => {
                        tracing::warn!(
                            error = %e,
                            "auth: upload credential resolve failed"
                        )
                    }
                }
            }
            config
        })
    }
}
/// The spill dir is shared by every session's queue in the process, so the reconcile runs at most once per verdict class.
/// That is one recovery, and one purge that may escalate over it if data collection is disabled later in the same process.
/// Re-auth to a ZDR account or a leader session carrying an opt-out can disable it mid-process.
static SPILL_RECONCILE_STATE: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(SPILL_NOT_RUN);
const SPILL_NOT_RUN: u8 = 0;
const SPILL_RAN_RECOVERY: u8 = 1;
const SPILL_RAN_PURGE: u8 = 2;
/// Claim the reconcile transition for the caller's collection verdict.
/// Enabled runs only from a fresh state (a purge is never resurrected); disabled runs from fresh OR escalates exactly once over a prior recovery.
fn claim_spill_reconcile(state: &std::sync::atomic::AtomicU8, collection_enabled: bool) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    if collection_enabled {
        state
            .compare_exchange(SPILL_NOT_RUN, SPILL_RAN_RECOVERY, Relaxed, Relaxed)
            .is_ok()
    } else {
        state
            .compare_exchange(SPILL_NOT_RUN, SPILL_RAN_PURGE, Relaxed, Relaxed)
            .is_ok()
            || state
                .compare_exchange(SPILL_RAN_RECOVERY, SPILL_RAN_PURGE, Relaxed, Relaxed)
                .is_ok()
    }
}
/// Reconcile upload-queue spill pairs left by a prior process life.
/// Re-enqueue them when uploads are enabled (`queue` present); purge them when data collection is disabled (`None`).
/// This runs detached so session setup never waits on disk or cloud I/O.
pub(crate) fn spawn_startup_spill_reconcile(
    grok_home: std::path::PathBuf,
    queue: Option<UploadQueue>,
) {
    if !claim_spill_reconcile(&SPILL_RECONCILE_STATE, queue.is_some()) {
        return;
    }
    tokio::spawn(async move {
        match queue {
            Some(queue) => {
                let report =
                    xai_grok_workspace::recovery::run_startup_recovery(&grok_home, &queue).await;
                tracing::info!(?report, "startup spill recovery complete");
                queue.cleanup_orphans(xai_file_utils::queue::DEFAULT_MAX_AGE);
            }
            None => {
                let purged = tokio::task::spawn_blocking(move || {
                    xai_grok_workspace::recovery::purge_spilled_items(&grok_home)
                })
                .await;
                match purged {
                    Ok(removed) => {
                        tracing::info!(removed, "purged spilled uploads from a prior run");
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "startup spill purge task failed")
                    }
                }
            }
        }
    });
}
/// Bounded, non-terminal flush of the session's upload queue: wait until every queued item settles or the deadline passes.
/// The worker stays alive either way, so later turns (and the flush-timeout stragglers themselves) keep uploading in the background.
pub(crate) async fn flush_upload_queue(
    ctx: &PromptTraceContext,
    deadline: tokio::time::Instant,
) -> usize {
    let Some(queue) = &ctx.upload_queue else {
        return 0;
    };
    let budget = deadline.saturating_duration_since(tokio::time::Instant::now());
    let remaining = queue.wait_idle(budget).await;
    if remaining > 0 {
        tracing::info!(
            remaining,
            "upload flush deadline reached; uploads continue in the background"
        );
    }
    remaining
}
pub(crate) const BLOCKING_ATTEMPT_FLOOR: std::time::Duration = std::time::Duration::from_secs(10);
pub(crate) const BLOCKING_ATTEMPT_CAP: std::time::Duration = std::time::Duration::from_secs(30);
/// Budget for one awaited attempt on the blocking path (a non-durable-accept
/// direct upload, or the manifest write): whatever remains of the flush
pub(crate) fn blocking_attempt_budget(deadline: tokio::time::Instant) -> std::time::Duration {
    deadline
        .saturating_duration_since(tokio::time::Instant::now())
        .max(BLOCKING_ATTEMPT_FLOOR)
        .min(BLOCKING_ATTEMPT_CAP)
}
/// Blocking error path: bounded queue flush, then the error manifest under its own budget so the prompt response cannot hang on the final write.
pub(crate) async fn flush_then_write_error_manifest(
    ctx: &PromptTraceContext,
    deadline: tokio::time::Instant,
) {
    flush_upload_queue(ctx, deadline).await;
    let budget = blocking_attempt_budget(deadline);
    if tokio::time::timeout(budget, super::manifest::write_error_manifest(ctx))
        .await
        .is_err()
    {
        tracing::warn!(
            "error manifest not confirmed within its attempt budget; \
             a durably spooled manifest stays with the queue"
        );
    }
}
/// Delete `upload_queue/scratch` (staging copies only).
/// Does not touch the durable queue worker's spill files under `upload_queue/` root.
pub(crate) fn purge_stale_upload_scratch_dir(scratch_dir: &Path) -> std::io::Result<bool> {
    if !scratch_dir.exists() {
        return Ok(false);
    }
    let is_scratch = scratch_dir.file_name().is_some_and(|n| n == "scratch")
        && scratch_dir
            .parent()
            .and_then(|p| p.file_name())
            .is_some_and(|n| n == "upload_queue");
    if !is_scratch {
        return Ok(false);
    }
    std::fs::remove_dir_all(scratch_dir)?;
    Ok(true)
}
/// Once-per-process: best-effort removal of leftover `upload_queue/scratch` staging written by other builds of the shell. This build never writes it, so anything found there is stale. Never touches the durable queue itself.
/// Skipped under cargo test so unit/integration helpers cannot wipe a developer's real home.
pub(crate) fn spawn_purge_stale_upload_scratch() {
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        if std::env::var_os("RUST_TEST_THREADS").is_some()
            || std::env::var_os("CARGO_TARGET_TMPDIR").is_some()
        {
            return;
        }
        static PURGE_STARTED: AtomicBool = AtomicBool::new(false);
        if PURGE_STARTED.swap(true, Ordering::Relaxed) {
            return;
        }
        let dir = crate::util::grok_home::grok_home()
            .join("upload_queue")
            .join("scratch");
        let run = move || match purge_stale_upload_scratch_dir(&dir) {
            Ok(true) => {
                tracing::info!(
                    path = %dir.display(),
                    "removed stale upload_queue/scratch staging"
                )
            }
            Ok(false) => {}
            Err(e) => {
                tracing::warn!(
                    path = %dir.display(),
                    error = %e,
                    "failed to remove stale upload_queue/scratch staging"
                )
            }
        };
        if tokio::runtime::Handle::try_current().is_ok() {
            tokio::task::spawn_blocking(run);
        } else {
            std::thread::spawn(run);
        }
    }
}
/// Spawn a background upload queue for the given trace config.
/// Credentials are re-read on each upload attempt via [`DynamicResolver`].
/// Session/trace artifacts use this queue for durable spill in every build.
pub(crate) fn spawn_upload_queue(
    grok_home: &Path,
    gcs_config: &TraceExportConfig,
    client_version: Option<&str>,
    auth_manager: Arc<xai_grok_login::AuthManager>,
) -> UploadQueue {
    let resolver: Arc<dyn TraceExportSource> = Arc::new(DynamicResolver {
        auth_manager,
        base_config: gcs_config.clone(),
    });
    let queue = UploadQueue::spawn(grok_home, resolver, UploadRetryPolicy::default());
    if let Some(ver) = client_version {
        queue.with_client_version(ver)
    } else {
        queue
    }
}
pub(crate) async fn upload_trace_artifact_blocking(
    ctx: &PromptTraceContext,
    content: &[u8],
    gcs_path: &str,
    content_type: &str,
    artifact_name: &str,
    direct_attempt_started: Option<&std::sync::atomic::AtomicBool>,
) -> anyhow::Result<()> {
    let queue_result = if let Some(queue) = &ctx.upload_queue {
        let session_id = ctx.session_info.id.0.to_string();
        match queue
            .enqueue_blocking(
                content,
                gcs_path,
                content_type,
                artifact_name,
                &session_id,
                ctx.turn_number,
                direct_attempt_started,
            )
            .await
        {
            Ok(_url) => {
                record_upload_success(ctx);
                tracing::info!("Artifact upload confirmed by GCS");
                Some(Ok(()))
            }
            Err(e)
                if e.downcast_ref::<xai_file_utils::queue::QueueClosed>()
                    .is_some() =>
            {
                tracing::debug!(
                    artifact = artifact_name,
                    "upload queue closed; attempting direct upload"
                );
                None
            }
            Err(e) => {
                record_upload_failure(
                    ctx,
                    UploadFailure {
                        artifact: artifact_name,
                        reason: "enqueue_blocking_failed",
                        error: &format!("{e:#}"),
                        gcs_path: Some(gcs_path),
                        bytes: Some(content.len()),
                        ..Default::default()
                    },
                );
                Some(Err(e))
            }
        }
    } else {
        None
    };
    let result = match queue_result {
        Some(result) => result,
        None => {
            if let Some(flag) = direct_attempt_started {
                flag.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            if upload_artifact_to_gcs(ctx, gcs_path, content, content_type, artifact_name)
                .await
                .is_some()
            {
                Ok(())
            } else {
                Err(anyhow::anyhow!("inline upload failed"))
            }
        }
    };
    if let Some(filename) = gcs_path.rsplit('/').next() {
        match &result {
            Ok(()) => {
                super::manifest::record_artifact(
                    &ctx.artifact_tracker,
                    filename,
                    super::manifest::ArtifactResult::Succeeded,
                );
            }
            Err(e) => super::manifest::record_artifact(
                &ctx.artifact_tracker,
                filename,
                super::manifest::ArtifactResult::Failed {
                    reason: "upload_failed",
                    error: Some(&format!("{e:#}")),
                },
            ),
        }
    }
    result
}
/// Only these accept shapes are durably owned by the queue (temp and recovery sidecar on disk, flushed by the turn-end wait or recovered next run).
/// `FellBackToInline` is a fire-and-forget task the flush cannot see, and `Failed` was never handed off.
/// Both need a real awaited attempt before the manifest may claim anything.
fn enqueue_outcome_is_durable(outcome: &EnqueueOutcome) -> bool {
    match outcome {
        EnqueueOutcome::Enqueued | EnqueueOutcome::Deduplicated => true,
        EnqueueOutcome::FellBackToInline
        | EnqueueOutcome::Failed { .. }
        | EnqueueOutcome::Skipped { .. } => false,
    }
}
/// Durable-accept a trace artifact for the flush-bounded blocking path. The bytes and a recovery sidecar are on local disk once this returns, and the queue owns the upload.
/// The artifact is recorded `Enqueued`; the caller runs one bounded queue flush. Non-durable accept shapes and queue-less contexts get one awaited direct attempt, so the recorded status is the real result.
/// The attempt is bounded by `blocking_attempt_budget(deadline)`, since the storage clients carry no request timeout. `Ok` means durably accepted or directly uploaded.
pub(crate) async fn upload_trace_artifact_deferred(
    ctx: &PromptTraceContext,
    content: &[u8],
    gcs_path: &str,
    content_type: &str,
    artifact_name: &str,
    deadline: tokio::time::Instant,
) -> anyhow::Result<()> {
    if let Some(queue) = &ctx.upload_queue {
        let session_id = ctx.session_info.id.0.to_string();
        let outcome = queue
            .enqueue_bytes_blocking(
                content,
                gcs_path,
                content_type,
                artifact_name,
                &session_id,
                ctx.turn_number,
            )
            .await;
        if enqueue_outcome_is_durable(&outcome) {
            if let Some(filename) = gcs_path.rsplit('/').next() {
                super::manifest::record_artifact(
                    &ctx.artifact_tracker,
                    filename,
                    super::manifest::ArtifactResult::Enqueued,
                );
            }
            return Ok(());
        }
        tracing::debug!(
            artifact = artifact_name,
            ?outcome,
            "durable enqueue not owned by the queue; attempting direct upload"
        );
    }
    let attempt = tokio::time::timeout(
        blocking_attempt_budget(deadline),
        upload_artifact_to_gcs(ctx, gcs_path, content, content_type, artifact_name),
    )
    .await;
    let failure_reason = match &attempt {
        Ok(Some(_url)) => None,
        Ok(None) => Some("direct_upload_failed"),
        Err(_) => {
            record_upload_failure(
                ctx,
                UploadFailure {
                    artifact: artifact_name,
                    reason: "direct_upload_timed_out",
                    error: "direct upload attempt exceeded the blocking attempt budget",
                    gcs_path: Some(gcs_path),
                    bytes: Some(content.len()),
                    ..Default::default()
                },
            );
            Some("direct_upload_timed_out")
        }
    };
    if let Some(filename) = gcs_path.rsplit('/').next() {
        super::manifest::record_artifact(
            &ctx.artifact_tracker,
            filename,
            match failure_reason {
                None => super::manifest::ArtifactResult::Succeeded,
                Some(reason) => super::manifest::ArtifactResult::Failed {
                    reason,
                    error: None,
                },
            },
        );
    }
    match failure_reason {
        None => Ok(()),
        Some(reason) => Err(anyhow::anyhow!("direct upload attempt failed: {reason}")),
    }
}
/// Upload a trace artifact via the queue, falling back to inline upload.
pub(crate) async fn upload_trace_artifact(
    ctx: &PromptTraceContext,
    content: &[u8],
    gcs_path: &str,
    content_type: &str,
    artifact_name: &str,
) {
    let (ok, err_msg) = if let Some(queue) = &ctx.upload_queue {
        let session_id = ctx.session_info.id.0.to_string();
        match queue
            .enqueue(
                content,
                gcs_path,
                content_type,
                artifact_name,
                &session_id,
                ctx.turn_number,
            )
            .await
        {
            Ok(()) => {
                tracing::debug!(
                    artifact = artifact_name,
                    "Artifact enqueued for background upload"
                );
                (true, None)
            }
            Err(e) => {
                tracing::warn!(
                    artifact = artifact_name,
                    error = ?e,
                    "Enqueue failed, inline fallback also failed"
                );
                (false, Some(format!("{e:#}")))
            }
        }
    } else if upload_artifact_to_gcs(ctx, gcs_path, content, content_type, artifact_name)
        .await
        .is_some()
    {
        (true, None)
    } else {
        (false, Some("inline upload failed".to_owned()))
    };
    if let Some(filename) = gcs_path.rsplit('/').next() {
        super::manifest::record_artifact(
            &ctx.artifact_tracker,
            filename,
            if ok {
                super::manifest::ArtifactResult::Succeeded
            } else {
                super::manifest::ArtifactResult::Failed {
                    reason: "upload_failed",
                    error: err_msg.as_deref(),
                }
            },
        );
    }
}
#[cfg(test)]
fn sort_session_files_by_priority(files: &mut [crate::session::persistence::CopiedSessionFile]) {
    files.sort_by_key(|f| match f.name.as_str() {
        "summary.json" => 0,
        "chat_history.jsonl" => 1,
        "events.jsonl" => 2,
        "updates.jsonl" => 3,
        _ => 4,
    });
}
#[cfg(test)]
#[derive(Clone, Copy)]
pub(super) enum ArchiveBuildFault {
    Panic = 1,
    Io = 2,
}
#[cfg(test)]
static ARCHIVE_BUILD_FAULT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
#[cfg(test)]
pub(super) struct ArchiveFaultGuard;
#[cfg(test)]
impl Drop for ArchiveFaultGuard {
    fn drop(&mut self) {
        ARCHIVE_BUILD_FAULT.store(0, std::sync::atomic::Ordering::SeqCst);
    }
}
#[cfg(test)]
pub(super) fn set_archive_build_fault(fault: ArchiveBuildFault) -> ArchiveFaultGuard {
    ARCHIVE_BUILD_FAULT.store(fault as u8, std::sync::atomic::Ordering::SeqCst);
    ArchiveFaultGuard
}
#[cfg(test)]
pub(super) fn apply_test_archive_fault() -> std::io::Result<()> {
    match ARCHIVE_BUILD_FAULT.swap(0, std::sync::atomic::Ordering::SeqCst) {
        1 => panic!("test-forced archive panic"),
        2 => Err(std::io::Error::other("test-forced archive io failure")),
        _ => Ok(()),
    }
}
