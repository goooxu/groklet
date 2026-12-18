use anyhow::Result;
use clap::Subcommand;
use xai_grok_login::AuthManager;
use xai_grok_shell::agent::config::Config as AgentConfig;
use xai_grok_shell::session::merge::MergedSession;
use xai_grok_shell::util::grok_home::grok_home;

#[derive(Debug, clap::Args, Clone)]
pub struct SessionsArgs {
    #[command(subcommand)]
    command: SessionsCommand,
}

#[derive(Debug, Subcommand, Clone)]
enum SessionsCommand {
    /// List recent local sessions
    List {
        /// Maximum number of sessions to show
        #[arg(short = 'n', long, default_value = "20")]
        limit: usize,
        /// Show sessions from all working directories (FreeHand mode)
        #[arg(long)]
        all: bool,
    },
    /// Delete a session from local history (moves to trash in FreeHand mode unless --purge is set)
    Delete {
        /// Session id (or unique prefix/title in FreeHand mode) to delete.
        id: String,
        /// Permanently delete instead of moving to trash (FreeHand mode)
        #[arg(long)]
        purge: bool,
    },
    /// Restore a soft-deleted session from trash (FreeHand mode)
    Restore {
        /// Trashed session id or unique prefix
        id: String,
    },
    /// List soft-deleted sessions in trash (FreeHand mode)
    Trash {
        /// Maximum number of trashed sessions to show
        #[arg(short = 'n', long, default_value = "20")]
        limit: usize,
    },
}

pub async fn run(
    args: SessionsArgs,
    agent_config: &AgentConfig,
    session_mode: xai_grok_shell::freehand::SessionMode,
) -> Result<()> {
    if session_mode == xai_grok_shell::freehand::SessionMode::Freehand {
        return match args.command {
            SessionsCommand::List { limit, all } => {
                crate::freehand_cmd::run_sessions_list(limit, all)
            }
            SessionsCommand::Delete { id, purge } => {
                crate::freehand_cmd::run_sessions_delete(&id, purge)
            }
            SessionsCommand::Restore { id } => crate::freehand_cmd::run_sessions_restore(&id),
            SessionsCommand::Trash { limit } => crate::freehand_cmd::run_sessions_trash_list(limit),
        };
    }

    let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());

    match args.command {
        SessionsCommand::List { limit, .. } => {
            let sessions = xai_grok_shell::session::merge::fetch_merged(
                None,
                cwd.to_str(),
                xai_grok_shell::session::merge::CwdScope::WithSiblings,
                None,
                limit,
                xai_grok_shell::session::visibility::HeadlessPolicy::Include,
            )
            .await;
            print_sessions_grouped(&sessions);
        }
        SessionsCommand::Delete { id, .. } => {
            let auth_manager = std::sync::Arc::new(AuthManager::new_with_proxy_base_url(
                &grok_home(),
                agent_config.grok_com_config.clone(),
                agent_config.endpoints.proxy_url(),
            ));
            let deletion = xai_grok_shell::session::persistence::delete_session_history(
                &id,
                None,
                false,
                auth_manager,
                None,
            )
            .await?;

            if deletion.any_removed() {
                println!("Deleted session {id}");
            } else {
                println!("No session found with id {id}.");
            }
        }
        SessionsCommand::Restore { .. } | SessionsCommand::Trash { .. } => {
            anyhow::bail!(
                "Soft-delete trash/restore is only available in FreeHand mode (pass `--session-mode freehand`)."
            );
        }
    }

    Ok(())
}

/// The placeholder every session listing shows for a blank title
pub(crate) fn summary_or_untitled(title: &str) -> &str {
    if title.trim().is_empty() {
        "(untitled)"
    } else {
        title
    }
}

fn print_sessions_grouped(sessions: &[MergedSession]) {
    if sessions.is_empty() {
        println!("No sessions found.");
        return;
    }

    let header = format!(
        "{:<36}  {:<10}  {:<10}  {}",
        "SESSION ID", "CREATED", "UPDATED", "SUMMARY"
    );
    println!("{header}");
    for s in sessions {
        let first_line;
        let summary: &str = if !s.summary.is_empty() {
            &s.summary
        } else if let Some(ref fp) = s.first_prompt
            && let Some(line) = fp.lines().find(|l| !l.trim().is_empty())
        {
            first_line = line.trim().to_string();
            &first_line
        } else {
            "(no summary)"
        };
        let truncated: String = summary.chars().take(50).collect();
        let created = s
            .created_at
            .get(..s.created_at.len().min(10))
            .unwrap_or(s.created_at.as_str());
        let updated = s
            .updated_at
            .get(..s.updated_at.len().min(10))
            .unwrap_or(s.updated_at.as_str());
        println!("{}  {}  {}  {}", s.session_id, created, updated, truncated);
    }
}
