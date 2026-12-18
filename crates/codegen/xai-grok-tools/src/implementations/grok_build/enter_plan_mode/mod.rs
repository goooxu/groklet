//! `EnterPlanMode` tool — new architecture (`Tool` trait).
//!
//! Gateway tool that the agent calls when it decides a task is complex enough
//! to warrant a planning phase before writing code. This is the
//! **agent-initiated** entry path into plan mode.
//!
//! On success it notifies orchestration (`PlanModeEntered`) and seeds an empty
//! session plan file if missing (never truncating existing content), so the
//! model can read it before writing. Read-only enforcement and plan-file gating
//! stay in orchestration.
//!
//! ## User Consent
//!
//! This tool requires user approval before executing. The UI should present a
//! confirmation dialog. If the user declines, the tool result is rejected and
//! the model receives `"User declined to enter plan mode."`.

use crate::computer::types::AsyncFileSystem;
use crate::notification::types::PlanModeEntered;
use crate::types::output::{
    EnterPlanModeOutput, EnterPlanModeToolHints, PlanFileSeedFailure, PlanFileSeedStatus,
};
use crate::types::requirements::{Expr, ToolRequirement};
use crate::types::resources::{FileSystem, NotificationHandle, resolve_plan_file_path};
use crate::types::template_renderer::TemplateRenderer;
use crate::types::tool::{ToolKind, ToolNamespace};
use std::path::Path;
use std::sync::Arc;

/// Input for the `EnterPlanMode` tool. Empty object — no parameters. The decision to enter plan
/// mode is a binary gate. All configuration (workflow variant, explore agent count, etc.) comes
/// from feature flags and environment variables, not from the tool call.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct EnterPlanModeInput {}

/// `EnterPlanMode` tool: signals plan mode entry and seeds the session plan file, returning a
/// [`PlanFileSeedStatus`]. Params: `()` — no per-tool configuration.
#[derive(Debug, Default)]
pub struct EnterPlanModeTool;

impl crate::types::tool_metadata::ToolMetadata for EnterPlanModeTool {
    fn kind(&self) -> ToolKind {
        ToolKind::EnterPlan
    }

    fn tool_namespace(&self) -> ToolNamespace {
        ToolNamespace::GrokBuild
    }

    fn emitted_notifications(&self) -> &'static [&'static str] {
        &["PlanModeEntered"]
    }

    fn description_template(&self) -> &str {
        r#"Use this tool when a task has ambiguity about the right approach or when the user asks you to write a plan. This tool enables a read-only plan mode where you explore the codebase and create an implementation plan for the user."#
    }

    fn requires_expr(&self) -> Expr<ToolRequirement> {
        // EnterPlanMode can only exist if ExitPlanMode is also registered —
        // entering plan mode without the ability to exit would be a dead-end.
        use crate::implementations::grok_build::exit_plan_mode::ExitPlanModeTool;
        Expr::Value(ToolRequirement::Tool {
            namespace: crate::types::tool_metadata::ToolMetadata::tool_namespace(&ExitPlanModeTool)
                .to_string(),
            id: xai_tool_runtime::Tool::id(&ExitPlanModeTool).to_string(),
            if_params: None,
        })
    }
}

impl xai_tool_runtime::Tool for EnterPlanModeTool {
    type Args = EnterPlanModeInput;
    type Output = EnterPlanModeOutput;

    fn id(&self) -> xai_tool_protocol::ToolId {
        xai_tool_protocol::ToolId::new("enter_plan_mode").expect("valid tool id")
    }

    fn description(
        &self,
        _ctx: &::xai_tool_runtime::ListToolsContext,
    ) -> xai_tool_types::ToolDescription {
        xai_tool_types::ToolDescription::new(
            "enter_plan_mode",
            crate::types::tool_metadata::ToolMetadata::sanitized_description_template(self),
        )
    }

    fn capabilities(&self) -> xai_tool_protocol::ToolCapabilities {
        // Read-only for permission UX; only FS write is seeding the session plan file.
        xai_tool_protocol::ToolCapabilities {
            is_read_only: true,
            tool_scope: Some(xai_tool_protocol::ToolScope::Read),
            ..Default::default()
        }
    }

    #[tracing::instrument(name = "tool.enter_plan_mode", skip_all)]
    async fn run(
        &self,
        ctx: xai_tool_runtime::ToolCallContext,
        _input: EnterPlanModeInput,
    ) -> Result<EnterPlanModeOutput, xai_tool_runtime::ToolError> {
        use crate::types::tool_metadata::shared_resources;
        let resources = shared_resources(&ctx)?;

        let (seed_target, plan_file_path, tool_hints, fs) = {
            let res = resources.lock().await;

            // Send notification first.
            if let Some(handle) = res.get::<NotificationHandle>() {
                handle.0.send_plan_mode_entered(PlanModeEntered {
                    tool_call_id: ctx.call_id.as_str().to_owned(),
                });
            }

            let (seed_target, plan_file_path) = resolve_plan_file_path(&res);

            // Resolve client-facing tool names via TemplateRenderer.
            // Presence-aware lookups (not template renders): a missing kind
            // renders as empty-`Ok`, so a `Result` fallback never fires.
            let hints = if let Some(renderer) = res.get::<TemplateRenderer>() {
                EnterPlanModeToolHints {
                    ask_user: renderer
                        .tool_for_kind(crate::types::tool::ToolKind::AskUser)
                        .unwrap_or("ask_user_question")
                        .to_owned(),
                    exit_plan: renderer
                        .tool_for_kind(crate::types::tool::ToolKind::ExitPlan)
                        .unwrap_or("exit_plan_mode")
                        .to_owned(),
                    task: renderer
                        .tool_for_kind(crate::types::tool::ToolKind::Task)
                        .unwrap_or_default()
                        .to_owned(),
                }
            } else {
                EnterPlanModeToolHints::default()
            };

            let fs = res.get::<FileSystem>().map(|f| Arc::clone(&f.0));

            (seed_target, plan_file_path, hints, fs)
        };

        // Seed only with both an FS and an absolute target; never write a relative path or truncate.
        let plan_file_seed = match (fs.as_ref(), seed_target.as_deref()) {
            (Some(fs), Some(target)) => probe_or_create_empty_plan_file(fs.as_ref(), target).await,
            _ => {
                tracing::warn!(
                    %plan_file_path,
                    "No FileSystem resource or no absolute plan path; not seeding plan file"
                );
                PlanFileSeedStatus::Missing(PlanFileSeedFailure::Unavailable)
            }
        };

        tracing::info!(
            %plan_file_path,
            ?plan_file_seed,
            "Entered plan mode"
        );

        Ok(EnterPlanModeOutput::Entered {
            message: "You have entered plan mode. You should now focus on exploring the codebase \
                      and creating an implementation plan."
                .to_string(),
            plan_file_path,
            tool_hints,
            plan_file_seed,
        })
    }
}

/// Probe the plan file; create an empty one only on not-found. Never truncates existing content.
/// Non-NotFound read errors fail closed as [`PlanFileSeedStatus::Missing`] without calling
/// `write_file`.
async fn probe_or_create_empty_plan_file(
    fs: &dyn AsyncFileSystem,
    path: &Path,
) -> PlanFileSeedStatus {
    match fs.read_file(path).await {
        Ok(bytes) if bytes.is_empty() => PlanFileSeedStatus::Empty,
        Ok(_) => PlanFileSeedStatus::NonEmpty,
        Err(e) if e.io_error_kind() == Some(std::io::ErrorKind::NotFound) => {
            match fs.write_file(path, b"").await {
                Ok(()) => PlanFileSeedStatus::Empty,
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        path = %path.display(),
                        "Failed to create empty plan file"
                    );
                    PlanFileSeedStatus::Missing(PlanFileSeedFailure::NotCreated)
                }
            }
        }
        Err(e) => {
            // Non-NotFound read error: a directory at the path reads as IsADirectory;
            // anything else is treated as inaccessible. Never write (avoid truncate risk).
            let reason = match e.io_error_kind() {
                Some(std::io::ErrorKind::IsADirectory) => PlanFileSeedFailure::NotAFile,
                _ => PlanFileSeedFailure::Inaccessible,
            };
            tracing::warn!(
                error = %e,
                ?reason,
                path = %path.display(),
                "Failed to probe plan file; not creating (avoid truncate risk)"
            );
            PlanFileSeedStatus::Missing(reason)
        }
    }
}

