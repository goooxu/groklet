//! Core worktree lifecycle logic lives in [`xai_grok_workspace::worktree`].
//! This module re-exports everything from there and adds session-aware functions.
//! Those functions depend on shell-specific infrastructure (persistence, auth, registry client, storage client, session restore).
use crate::session::worktree_cleanup::cleanup_worktree_on_failure;
use crate::util::config::WorktreeType as ShellWorktreeType;
use anyhow::{Context, Result};
use std::path::Path;
use xai_grok_telemetry::region;
use xai_grok_telemetry::region::Parent;
pub use xai_grok_workspace::worktree::*;
const WORKTREE_LOG: &str = "xai_worktree";
impl From<ShellWorktreeType> for WorktreeType {
    fn from(t: ShellWorktreeType) -> Self {
        match t {
            ShellWorktreeType::Linked => WorktreeType::Linked,
            ShellWorktreeType::Standalone => WorktreeType::Standalone,
            ShellWorktreeType::Git => WorktreeType::Git,
        }
    }
}
impl From<WorktreeType> for ShellWorktreeType {
    fn from(t: WorktreeType) -> Self {
        match t {
            WorktreeType::Linked => ShellWorktreeType::Linked,
            WorktreeType::Standalone => ShellWorktreeType::Standalone,
            WorktreeType::Git => ShellWorktreeType::Git,
        }
    }
}
/// Create a worktree for the resume-session flow, detecting jj vs git automatically.
///
/// When `git_ref` is set, forces a clean checkout of that ref (same as the manual `create_from_worktree_sync` path used by `grok -w --ref`).
#[tracing::instrument(skip_all)]
async fn create_worktree_for_resume(
    source_cwd: &str,
    copy_mode: WorktreeCopyMode,
    worktree_type: ShellWorktreeType,
    git_ref: Option<String>,
    grove_worktree: bool,
    grove_gate_source: &'static str,
) -> Result<CreateWorktreeFromWorktreeResponse> {
    let copy_mode = if git_ref.is_some() {
        WorktreeCopyMode::Clean
    } else {
        copy_mode
    };
    let wt_req = CreateWorktreeFromWorktreeRequest {
        source_worktree_path: source_cwd.to_owned(),
        new_session_id: uuid::Uuid::now_v7().to_string(),
        copy_mode,
        git_ref,
        worktree_type: Some(WorktreeType::from(worktree_type)),
        label: None,
        grove_worktree: Some(grove_worktree),
        grove_gate_source: Some(grove_gate_source.into()),
        cancellation_token: None,
        resolved_dest_path: None,
        resolved_source_git_root: None,
    };
    let source = std::path::Path::new(source_cwd);
    if git_or_grove_is_jj_async(source, grove_worktree).await {
        create_jj_workspace(&wt_req).await
    } else {
        create_worktree_from_worktree_sync(&wt_req).await
    }
}
/// Check out a persisted HEAD commit in a worktree, with fetch fallback.
/// Always stashes any dirty state before invoking `git checkout`, so the caller can show the stash ref to the user.
/// (Under `copy_mode: dirty` the worktree may carry copies of the source's uncommitted changes.).
pub(crate) async fn checkout_persisted_head_in_worktree(
    worktree_path: &str,
    head_commit: Option<&str>,
    session_id: &str,
) -> xai_grok_workspace::session::git::CheckoutSessionOutcome {
    let sha = match head_commit {
        Some(s) if !s.is_empty() => s,
        _ => return xai_grok_workspace::session::git::CheckoutSessionOutcome::default(),
    };
    let _checkout = region!("worktree.checkout", Parent::Inherit);
    xai_grok_workspace::session::git::checkout_session_commit(
        Path::new(worktree_path),
        sha,
        true,
        session_id,
    )
    .await
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct WorktreeRestoreDecision {
    pub code_restored: bool,
    pub restore_summary: Option<String>,
    pub restore_degree: Option<xai_grok_workspace::session::git::RestoreDegree>,
}
/// Thin wire-format adapter over the shared [`xai_grok_workspace::session::git::build_restore_decision`] helper.
pub(crate) fn build_worktree_restore_outcome(
    head_commit: Option<&str>,
    outcome: &xai_grok_workspace::session::git::CheckoutSessionOutcome,
    kind: xai_grok_workspace::session::git::RestoreKind,
) -> WorktreeRestoreDecision {
    let d = xai_grok_workspace::session::git::build_restore_decision(head_commit, outcome, kind);
    WorktreeRestoreDecision {
        code_restored: d.restored,
        restore_summary: d.summary,
        restore_degree: d.degree,
    }
}
use crate::session::persistence::{ResolvedLocalSession, resolve_local_session_for_repo};
/// Resolve a session across all worktree roots belonging to the same repo as `current_cwd`.
pub(crate) fn resolve_session_repo_wide(
    session_id: &str,
    current_cwd: &std::path::Path,
) -> Result<Option<ResolvedLocalSession>> {
    let candidates = candidate_worktree_cwds_for_same_repo(current_cwd)?;
    let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
    Ok(resolve_local_session_for_repo(session_id, &refs))
}
pub(crate) fn remote_worktree_restores_codebase(
    restore_code: Option<bool>,
    restore_code_default: bool,
) -> bool {
    restore_code.unwrap_or(restore_code_default)
}
/// The shell composes client ops (session persistence, auth, registry) with server ops (worktree creation, git, fetch and extract).
/// Server ops are dispatched through `WorkspaceOps`.
pub(crate) async fn resume_session_in_worktree(
    req: &ResumeSessionInWorktreeRequest,
    ops: &xai_grok_workspace::WorkspaceOps,
    worktree_type_default: ShellWorktreeType,
    restore_code_default: bool,
    registry_client: Option<&crate::agent::session_registry_client::SessionRegistryClient>,
    auth_manager: Option<std::sync::Arc<xai_grok_login::AuthManager>>,
    agent_id: &str,
    grove_worktree: bool,
    grove_gate_source: &'static str,
) -> Result<ResumeSessionInWorktreeResponse> {
    tracing::info!(
        target: WORKTREE_LOG,
        session_id = %req.session_id,
        restore_code = ?req.restore_code,
        restore_code_default,
        effective_restore_code = req.restore_code.unwrap_or(restore_code_default),
        "RESTORE_CODE_DEBUG: resume_session_in_worktree entry"
    );
    let cwd_path = std::path::Path::new(req.source_cwd.as_str());
    let local_resolution = resolve_session_repo_wide(&req.session_id, cwd_path);
    if let Ok(Some(resolved)) = local_resolution {
        tracing::info!(
            target: WORKTREE_LOG,
            session_id = %req.session_id,
            resolved_cwd = %resolved.cwd,
            kind = ?resolved.resolution_kind,
            "RESUME_LOCAL_RESOLVED: session found via repo-wide lookup"
        );
        return resume_local_session_in_worktree(
            req,
            ops,
            &resolved.session_id,
            &resolved.cwd,
            worktree_type_default,
            restore_code_default,
            registry_client,
            auth_manager,
            agent_id,
            grove_worktree,
            grove_gate_source,
        )
        .await;
    }
    let client = registry_client.ok_or_else(|| {
        anyhow::anyhow!(
            "Session {} not found locally and session registry is not available \
             (auth may be missing or registry is disabled)",
            req.session_id,
        )
    })?;
    let record = client
        .get_session(&req.session_id)
        .await
        .context("fetching session record for remote restore")?;
    let turn = crate::session::restore::resolve_restore_turn(&record, None);
    tracing::info!(
        session_id = %req.session_id,
        "Restoring remote session: creating worktree after registry lookup"
    );
    let worktree_type = req
        .worktree_type
        .map(ShellWorktreeType::from)
        .unwrap_or(worktree_type_default);
    let wt_resp = create_worktree_for_resume(
        &req.source_cwd,
        req.copy_mode,
        worktree_type,
        req.git_ref.clone(),
        grove_worktree,
        grove_gate_source,
    )
    .await?;
    let dest = wt_resp.worktree_path.clone();
    let source_cwd = req.source_cwd.clone();
    match restore_remote_session_into_worktree(
        req,
        ops,
        client,
        restore_code_default,
        turn,
        wt_resp,
    )
    .await
    {
        Ok(resp) => Ok(resp),
        Err(e) => {
            cleanup_worktree_on_failure(&source_cwd, &dest).await;
            Err(e)
        }
    }
}
async fn restore_remote_session_into_worktree(
    req: &ResumeSessionInWorktreeRequest,
    #[allow(unused_variables)] ops: &xai_grok_workspace::WorkspaceOps,
    client: &crate::agent::session_registry_client::SessionRegistryClient,
    restore_code_default: bool,
    turn: i32,
    wt_resp: CreateWorktreeFromWorktreeResponse,
) -> Result<ResumeSessionInWorktreeResponse> {
    use xai_grok_workspace::session::git::effective_worktree_path;
    let restore_code = remote_worktree_restores_codebase(req.restore_code, restore_code_default);
    let memory_dl_future = crate::session::restore::download_to_tempfile(
        client,
        &req.session_id,
        "memory.tar.gz",
        turn,
    );
    let state_dl_future = async {
        Err(anyhow::anyhow!(
            "session-state archive restore unavailable in this build"
        ))
    };
    let (memory_dl, state_dl) = {
        let _ = restore_code;
        tokio::join!(memory_dl_future, state_dl_future)
    };
    let codebase_ok = false;
    let _memory_result =
        crate::session::restore::apply_memory_download(memory_dl, &wt_resp.worktree_path).await;
    let (session_state_result, local_session_id) =
        crate::session::restore::apply_session_state_download(
            state_dl,
            &req.session_id,
            &wt_resp.worktree_path,
        )
        .await;
    if session_state_result.is_skipped() {
        anyhow::bail!(
            "Session {} session-state archive was unavailable -- \
             conversation history cannot be recovered. Retry in a few moments.",
            req.session_id,
        );
    }
    let worktree_root = std::path::Path::new(&wt_resp.worktree_path);
    let source_path = std::path::Path::new(&req.source_cwd);
    let source_git_root = wt_resp.source_git_root.as_deref().map(std::path::Path::new);
    let effective_cwd = effective_worktree_path(worktree_root, source_path, source_git_root)
        .to_string_lossy()
        .to_string();
    let restore_summary = None;
    let restore_degree = if codebase_ok {
        Some(xai_grok_workspace::session::git::RestoreDegree::Full)
    } else {
        None
    };
    Ok(ResumeSessionInWorktreeResponse {
        session_id: local_session_id,
        worktree_path: wt_resp.worktree_path,
        effective_cwd,
        remote_restored: true,
        parent_session_id: req.session_id.clone(),
        chat_messages_copied: session_state_result.files_copied as usize,
        updates_copied: if session_state_result.updates_restored {
            1
        } else {
            0
        },
        code_restored: codebase_ok,
        restore_summary,
        restore_degree,
        strategy: wt_resp.strategy,
    })
}
/// Local-session resume: create worktree from source, fork session into it.
async fn resume_local_session_in_worktree(
    req: &ResumeSessionInWorktreeRequest,
    #[allow(unused_variables)] ops: &xai_grok_workspace::WorkspaceOps,
    resolved_session_id: &str,
    resolved_source_cwd: &str,
    worktree_type_default: ShellWorktreeType,
    restore_code_default: bool,
    registry_client: Option<&crate::agent::session_registry_client::SessionRegistryClient>,
    auth_manager: Option<std::sync::Arc<xai_grok_login::AuthManager>>,
    agent_id: &str,
    grove_worktree: bool,
    grove_gate_source: &'static str,
) -> Result<ResumeSessionInWorktreeResponse> {
    use crate::session::fork::{ForkSessionRequest, fork_session};
    use xai_grok_workspace::session::git::effective_worktree_path;
    let worktree_type = req
        .worktree_type
        .map(ShellWorktreeType::from)
        .unwrap_or(worktree_type_default);
    let wt_resp = create_worktree_for_resume(
        resolved_source_cwd,
        req.copy_mode,
        worktree_type,
        req.git_ref.clone(),
        grove_worktree,
        grove_gate_source,
    )
    .await?;
    tracing::info!(
        target: WORKTREE_LOG,
        restore_code = ?req.restore_code,
        restore_code_default,
        effective = req.restore_code.unwrap_or(restore_code_default),
        git_ref = req.git_ref.as_deref(),
        resolved_session_id,
        worktree_path = %wt_resp.worktree_path,
        "RESTORE_CODE_DEBUG: resume_local_session_in_worktree, about to check restore_code"
    );
    let mut decision = WorktreeRestoreDecision {
        code_restored: false,
        restore_summary: None,
        restore_degree: None,
    };
    if req.restore_code.unwrap_or(restore_code_default) {
        let is_jj =
            git_or_grove_is_jj_async(std::path::Path::new(resolved_source_cwd), grove_worktree)
                .await;
        if !is_jj {
            if xai_grok_workspace::session::git::should_warn_registry_disabled(
                is_jj,
                registry_client.is_some(),
            ) {
                xai_grok_workspace::session::git::warn_registry_disabled_restore(
                    resolved_session_id,
                );
            }
            let info = crate::session::info::Info {
                id: agent_client_protocol::SessionId::new(resolved_session_id.to_owned()),
                cwd: resolved_source_cwd.to_owned(),
            };
            let summary_path = crate::session::persistence::session_dir(&info).join("summary.json");
            let head_commit = std::fs::read_to_string(&summary_path)
                .ok()
                .and_then(|raw| {
                    serde_json::from_str::<crate::session::persistence::Summary>(&raw).ok()
                })
                .and_then(|s| s.head_commit);
            tracing::info!(
                target: WORKTREE_LOG,
                head_commit = ?head_commit,
                summary_path = %summary_path.display(),
                "RESTORE_CODE_DEBUG: loaded head_commit from summary"
            );
            let outcome = checkout_persisted_head_in_worktree(
                &wt_resp.worktree_path,
                head_commit.as_deref(),
                resolved_session_id,
            )
            .await;
            use xai_grok_workspace::session::git::RestoreKind;
            let kind = if !outcome.checked_out {
                RestoreKind::CheckoutFailed
            } else {
                match registry_client {
                    None => RestoreKind::RegistryOff,
                    Some(client) => {
                        let _ = (client, ops);
                        RestoreKind::RegistryOff
                    }
                }
            };
            decision = build_worktree_restore_outcome(head_commit.as_deref(), &outcome, kind);
        }
    }
    let WorktreeRestoreDecision {
        code_restored,
        restore_summary,
        restore_degree,
    } = decision;
    let worktree_root = std::path::Path::new(&wt_resp.worktree_path);
    let source_path = std::path::Path::new(resolved_source_cwd);
    let source_git_root = wt_resp.source_git_root.as_deref().map(std::path::Path::new);
    let effective_cwd = effective_worktree_path(worktree_root, source_path, source_git_root)
        .to_string_lossy()
        .to_string();
    let fork_req = ForkSessionRequest {
        source_session_id: resolved_session_id.to_owned(),
        source_cwd: resolved_source_cwd.to_owned(),
        new_cwd: effective_cwd.clone(),
        session_kind: Some("worktree".to_string()),
        source_workspace_dir: Some(resolved_source_cwd.to_owned()),
        ..Default::default()
    };
    let fork_resp = match fork_session(fork_req, agent_id, auth_manager).await {
        Ok(r) => r,
        Err(e) => {
            cleanup_worktree_on_failure(resolved_source_cwd, &wt_resp.worktree_path).await;
            return Err(anyhow::anyhow!("Failed to fork session into worktree: {e}"));
        }
    };
    Ok(ResumeSessionInWorktreeResponse {
        session_id: fork_resp.new_session_id,
        worktree_path: wt_resp.worktree_path,
        effective_cwd,
        remote_restored: false,
        parent_session_id: resolved_session_id.to_owned(),
        chat_messages_copied: fork_resp.chat_messages_copied,
        updates_copied: fork_resp.updates_copied,
        code_restored,
        restore_summary,
        restore_degree,
        strategy: wt_resp.strategy,
    })
}
/// Run session rehydration: recreate the git worktree at the exact path and restore all session state using the original session ID.
pub(crate) async fn rehydrate_session_in_worktree(
    req: &RehydrateSessionRequest,
    #[allow(unused_variables)] ops: &xai_grok_workspace::WorkspaceOps,
    registry_client: Option<&crate::agent::session_registry_client::SessionRegistryClient>,
    grove_worktree: bool,
    grove_gate_source: &'static str,
) -> Result<RehydrateSessionResponse> {
    let worktree_path_str = req.worktree_path.as_deref().unwrap_or(&req.source_cwd);
    let repo_root = Path::new(&req.repo_root);
    let worktree_path = Path::new(worktree_path_str);
    if !repo_root.exists() {
        anyhow::bail!(
            "Repository root '{}' does not exist. \
             Ensure the repo is cloned before calling rehydrate.",
            req.repo_root
        );
    }
    let session_summary_exists = crate::util::grok_home::sessions_cwd_dir(&req.source_cwd)
        .join(&req.session_id)
        .join("summary.json")
        .exists();
    if worktree_path.exists() && session_summary_exists {
        tracing::info!(
            session_id = %req.session_id,
            worktree_path = %worktree_path_str,
            "rehydrate: worktree and session state already exist, skipping"
        );
        return Ok(RehydrateSessionResponse {
            session_id: req.session_id.clone(),
            worktree_path: worktree_path_str.to_string(),
            effective_cwd: req.source_cwd.clone(),
            codebase_restored: false,
            session_state_restored: false,
            memory_restored: false,
            warnings: vec![],
        });
    }
    if !worktree_path.exists() {
        tracing::info!(session_id = %req.session_id, %worktree_path_str, "rehydrate: creating worktree");
        if let Some(parent) = worktree_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let source = req.repo_root.clone();
        let dest = worktree_path_str.to_string();
        let session_id = req.session_id.clone();
        let btrfs_delegate = btrfs_delegate_from_env();
        let _recreate = region!("worktree.cwd_recreate", Parent::Inherit);
        let created = tokio::task::spawn_blocking(move || {
            use xai_fast_worktree::{
                CreationMode, IgnoredFilesMode, WorkingTreeMode, WorktreeBuilder,
            };
            let mut builder = WorktreeBuilder::new(&source, &dest)
                .working_tree_mode(WorkingTreeMode::CleanAll)
                .ignored_files_mode(IgnoredFilesMode::Skip)
                .creation_mode(CreationMode::Linked)
                .worktree_kind(xai_fast_worktree::WorktreeKind::Fork)
                .session_id(session_id);
            if let Some(opts) = crate::util::config::grove_worktree_opts_if_enabled(grove_worktree)
            {
                builder = builder.grove_worktree(opts);
            }
            if let Some(delegate) = btrfs_delegate {
                builder = builder.btrfs_delegate(delegate);
            }
            builder.create()
        })
        .await
        .map_err(|e| anyhow::anyhow!("worktree creation task failed: {e}"))?;
        let report = created?;
        tracing::info!(
            session_id = %req.session_id,
            worktree_path = %report.worktree_path.display(),
            resolved_strategy = report.resolved_strategy,
            skipped = %xai_fast_worktree::render_arm_skips(&report.skipped),
            grove_worktree,
            grove_gate_source,
            "rehydrate: created worktree"
        );
    }
    let client = registry_client.ok_or_else(|| {
        anyhow::anyhow!(
            "Session registry client is required for rehydration \
             (auth may be missing or registry is disabled)"
        )
    })?;
    let record = client
        .get_session(&req.session_id)
        .await
        .context("fetching session record for rehydration")?;
    let turn = crate::session::restore::resolve_restore_turn(&record, None);
    let memory_dl_future = crate::session::restore::download_to_tempfile(
        client,
        &req.session_id,
        "memory.tar.gz",
        turn,
    );
    let state_dl_future = async {
        Err(anyhow::anyhow!(
            "session-state archive restore unavailable in this build"
        ))
    };
    let (memory_dl, state_dl) = tokio::join!(memory_dl_future, state_dl_future);
    let _ = ops;
    let mut warnings: Vec<String> = Vec::new();
    let codebase_restored = false;
    let memory_result =
        crate::session::restore::apply_memory_download(memory_dl, &req.source_cwd).await;
    let session_state_result = crate::session::restore::apply_session_state_in_place(
        state_dl,
        &req.session_id,
        &req.source_cwd,
    )
    .await;
    if session_state_result.is_skipped() {
        warnings.push(
            "Session state archive was unavailable; conversation history not restored.".to_string(),
        );
    }
    Ok(RehydrateSessionResponse {
        session_id: req.session_id.clone(),
        worktree_path: worktree_path_str.to_string(),
        effective_cwd: req.source_cwd.clone(),
        codebase_restored,
        session_state_restored: !session_state_result.is_skipped(),
        memory_restored: memory_result.sessions_copied > 0,
        warnings,
    })
}
