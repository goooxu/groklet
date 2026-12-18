use crate::types::requirements::{Expr, ToolRequirement};

use crate::types::tool::{ToolKind, ToolNamespace};

use super::interval::{interval_to_human, parse_interval};
use super::types::{ScheduledTask, SchedulerCommand, SchedulerHandle, scheduler_tool_error};

// Canonical /loop wording lives in the light API crate so other consumers can
// link it without the tools implementation crate; re-exported to keep paths stable.
pub use xai_grok_tools_api::slash_commands::{
    SCHEDULER_CREATE_TOOL_NAME, loop_schedule_instruction, loop_usage_message,
};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct SchedulerCreateInput {
    #[serde(default)]
    #[schemars(
        description = "Id of an existing task to update in place: provided fields replace old \
                       values, omitted ones are unchanged, the schedule keeps its phase, and an \
                       unknown id errors. Omit to create a task."
    )]
    pub task_id: Option<String>,

    #[serde(default)]
    #[schemars(
        description = "Interval between executions, e.g. \"5m\", \"2h\", \"1d\". \
                       Required to create; optional with task_id"
    )]
    pub interval: Option<String>,

    #[serde(default)]
    #[schemars(description = "The prompt text to execute on each scheduled fire. \
                       Required to create; optional with task_id")]
    pub prompt: Option<String>,

    #[serde(
        default = "default_true",
        deserialize_with = "crate::types::schema::deserialize_lenient_bool"
    )]
    #[schemars(skip)]
    pub recurring: bool,

    /// Whether the task persists across sessions. Default false (session-only).
    #[serde(
        default,
        deserialize_with = "crate::types::schema::deserialize_lenient_option_bool"
    )]
    #[schemars(
        description = "Whether the task persists across sessions. Default: false. \
                       Create-only: ignored with task_id"
    )]
    pub durable: Option<bool>,

    /// Whether to fire immediately on creation. Default false (wait for the
    /// first interval — a "scheduled" task should not run on creation unless
    /// explicitly asked to).
    #[serde(
        default,
        deserialize_with = "crate::types::schema::deserialize_lenient_bool"
    )]
    #[schemars(
        description = "Whether to fire immediately on creation (true) or wait for the first \
                       interval (false). Default: false. Create-only: ignored with task_id"
    )]
    pub fire_immediately: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SchedulerCreateOutput {
    pub id: String,
    pub human_schedule: String,
    #[serde(default)]
    pub updated: bool,
}

impl xai_tool_runtime::ToolOutput for SchedulerCreateOutput {}

#[derive(Debug, Default)]
pub struct SchedulerCreateTool;

impl crate::types::tool_metadata::ToolMetadata for SchedulerCreateTool {
    fn kind(&self) -> ToolKind {
        ToolKind::Other
    }

    fn tool_namespace(&self) -> ToolNamespace {
        ToolNamespace::GrokBuild
    }

    fn description_template(&self) -> &str {
        // Formatted once so the TTL copy is derived from RECURRING_TASK_TTL_DAYS instead of
        // being pinned by a duplicate literal.
        static DESCRIPTION: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
            format!(
                r#"Create a scheduled task that runs a prompt on a recurring interval, or update an existing one in place.

Use this tool when a user asks you to loop, repeat, or schedule a prompt or a task.

Set fire_immediately: true to also fire once on creation; by default the first run waits for the interval.

To change an existing task, pass its task_id: provided fields replace old values, omitted ones are unchanged, and the schedule keeps its phase. An unknown id errors.

Usage notes:
- Interval format: "5m" (minutes), "2h" (hours), "1d" (days), "60s" (seconds, min 60)
- Maximum 50 scheduled tasks at once
- Tasks auto-expire after {} days
- For one-time delayed work, run a background terminal command (e.g. `sleep 1800 && <command>`) instead; its completion notifies you"#,
                super::types::RECURRING_TASK_TTL_DAYS
            )
        });
        &DESCRIPTION
        // TODO: scheduler tools share ToolKind::Other so they can't be template-ized
        // via ${{ tools.by_kind.* }}. If tool name randomization is needed, add
        // dedicated ToolKind variants (SchedulerCreate, SchedulerDelete, SchedulerList).
    }

    fn emitted_notifications(&self) -> &'static [&'static str] {
        &["ScheduledTaskCreated"]
    }

    fn requires_expr(&self) -> Expr<ToolRequirement> {
        super::scheduler_bundle_requires_expr()
    }
}

impl xai_tool_runtime::Tool for SchedulerCreateTool {
    type Args = SchedulerCreateInput;
    type Output = SchedulerCreateOutput;

    fn id(&self) -> xai_tool_protocol::ToolId {
        xai_tool_protocol::ToolId::new(SCHEDULER_CREATE_TOOL_NAME).expect("valid tool id")
    }

    fn description(
        &self,
        _ctx: &::xai_tool_runtime::ListToolsContext,
    ) -> xai_tool_types::ToolDescription {
        xai_tool_types::ToolDescription::new(
            "scheduler_create",
            crate::types::tool_metadata::ToolMetadata::sanitized_description_template(self),
        )
    }

    fn capabilities(&self) -> xai_tool_protocol::ToolCapabilities {
        xai_tool_protocol::ToolCapabilities {
            is_read_only: false,
            tool_scope: Some(xai_tool_protocol::ToolScope::Write),
            ..Default::default()
        }
    }

    #[tracing::instrument(
        name = "tool.scheduler_create",
        skip_all,
        fields(interval = input.interval.as_deref().unwrap_or(""), task_id = input.task_id.as_deref().unwrap_or(""))
    )]
    async fn run(
        &self,
        ctx: xai_tool_runtime::ToolCallContext,
        input: SchedulerCreateInput,
    ) -> Result<SchedulerCreateOutput, xai_tool_runtime::ToolError> {
        use crate::types::tool_metadata::shared_resources;
        let resources = shared_resources(&ctx)?;

        let interval_secs = input
            .interval
            .as_deref()
            .map(parse_interval)
            .transpose()
            .map_err(|e| xai_tool_runtime::ToolError::invalid_arguments(e.to_string()))?;

        let sender = {
            let res = resources.lock().await;
            res.get::<SchedulerHandle>()
                .ok_or_else(|| {
                    xai_tool_runtime::ToolError::custom("missing_resource", "SchedulerHandle")
                })?
                .0
                .clone()
        };

        let send_and_wait = |cmd: SchedulerCommand,
                             reply_rx: tokio::sync::oneshot::Receiver<
            Result<ScheduledTask, super::types::SchedulerError>,
        >| async move {
            sender.send(cmd).map_err(|_| {
                xai_tool_runtime::ToolError::custom("process_manager", "Scheduler actor stopped")
            })?;
            reply_rx
                .await
                .map_err(|_| {
                    xai_tool_runtime::ToolError::custom(
                        "process_manager",
                        "Scheduler actor dropped reply",
                    )
                })?
                .map_err(scheduler_tool_error)
        };

        if let Some(task_id) = input.task_id {
            if input.prompt.is_none() && interval_secs.is_none() {
                return Err(xai_tool_runtime::ToolError::invalid_arguments(
                    "nothing to update: provide interval and/or prompt alongside task_id",
                ));
            }
            let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
            let updated = send_and_wait(
                SchedulerCommand::Update {
                    id: task_id,
                    prompt: input.prompt,
                    interval_secs,
                    reply: reply_tx,
                },
                reply_rx,
            )
            .await?;

            return Ok(SchedulerCreateOutput {
                id: updated.id,
                human_schedule: interval_to_human(updated.interval_secs),
                updated: true,
            });
        }

        if !input.recurring {
            return Err(xai_tool_runtime::ToolError::invalid_arguments(
                "one-shot tasks are not supported; run a background terminal command instead \
                 (`sleep <secs> && <command>`, background: true) or do the work now",
            ));
        }

        let interval_secs = interval_secs.ok_or_else(|| {
            xai_tool_runtime::ToolError::invalid_arguments(
                "interval is required when creating a task",
            )
        })?;
        let prompt = input.prompt.ok_or_else(|| {
            xai_tool_runtime::ToolError::invalid_arguments(
                "prompt is required when creating a task",
            )
        })?;

        let durable = input.durable.unwrap_or(false);
        let task = ScheduledTask::with_fire_immediately(
            interval_secs,
            prompt,
            true,
            durable,
            input.fire_immediately,
        );

        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        let created = send_and_wait(
            SchedulerCommand::Create {
                task,
                reply: reply_tx,
            },
            reply_rx,
        )
        .await?;

        Ok(SchedulerCreateOutput {
            id: created.id,
            human_schedule: interval_to_human(interval_secs),
            updated: false,
        })
    }
}

