//! `/hooks` and `/skills`: open the local Hooks/Skills modal.

use crate::app::actions::Action;
use crate::slash::command::{CommandExecCtx, CommandResult, SlashCommand, slash_meta};
use crate::views::extensions_modal::ExtensionsTab;
use xai_grok_telemetry::events::ExtensionsModalTrigger;

/// Open the extensions modal on the local Hooks tab.
pub struct HooksCommand;

impl SlashCommand for HooksCommand {
    slash_meta! {
        name: "hooks",
        description: "View local hooks",
        usage: "/hooks",
    }

    fn run(&self, _ctx: &mut CommandExecCtx, _args: &str) -> CommandResult {
        CommandResult::Action(Action::OpenExtensionsModal {
            tab: ExtensionsTab::Hooks,
            trigger: ExtensionsModalTrigger::SlashCommand,
        })
    }
}

/// Open the extensions modal on the local Skills tab.
pub struct SkillsCommand;

impl SlashCommand for SkillsCommand {
    slash_meta! {
        name: "skills",
        description: "View local skills",
        usage: "/skills",
    }

    fn run(&self, _ctx: &mut CommandExecCtx, _args: &str) -> CommandResult {
        CommandResult::Action(Action::OpenExtensionsModal {
            tab: ExtensionsTab::Skills,
            trigger: ExtensionsModalTrigger::SlashCommand,
        })
    }
}
