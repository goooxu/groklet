//! CLI helpers for `sessions` and `export` subcommands under `--freehand`.
//!
//! Interactive sessions and headless (`-p`) runs both use Prong's unified Minimal TUI
//! and ACP pipeline via `xai_grok_shell::freehand::acp_bridge`.

use crate::export_cmd::ExportArgs;
use anyhow::{Context, Result};
use std::io::{self, Write};
use std::path::PathBuf;
use xai_grok_shell::freehand::store::{delete_session, export_markdown, find_session, list_sessions};

pub fn run_sessions_list(limit: usize, all_cwds: bool) -> Result<()> {
    let cwd = std::env::current_dir().ok();
    let filter = if all_cwds { None } else { cwd.as_deref() };
    let sessions = list_sessions(filter, limit);
    print_freehand_sessions(&sessions);
    Ok(())
}

pub fn run_sessions_delete(id: &str) -> Result<()> {
    let removed = delete_session(id)?;
    println!("Deleted FreeHand session {removed}");
    Ok(())
}

pub fn run_export(args: ExportArgs) -> Result<()> {
    let dir = find_session(&args.session_id, None)?;
    let md = export_markdown(&dir)?;
    if let Some(path) = args.output {
        let expanded = PathBuf::from(shellexpand::tilde(&path.to_string_lossy()).as_ref());
        if let Some(parent) = expanded.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create {}", parent.display()))?;
        }
        std::fs::write(&expanded, &md)
            .with_context(|| format!("Failed to write {}", expanded.display()))?;
        eprintln!("FreeHand conversation exported to {}", expanded.display());
    } else if args.clipboard {
        let _ = crate::clipboard::copy_text(&md);
        eprintln!(
            "FreeHand conversation copied to clipboard ({} chars)",
            md.len()
        );
    } else {
        io::stdout().write_all(md.as_bytes())?;
    }
    Ok(())
}

fn print_freehand_sessions(sessions: &[xai_grok_shell::freehand::store::SessionSummary]) {
    if sessions.is_empty() {
        println!("No FreeHand sessions found.");
        return;
    }
    println!(
        "{:<24}  {:<10}  {:<6}  {}",
        "SESSION ID", "CREATED", "TURNS", "TITLE"
    );
    for s in sessions {
        let created = s.created.get(..s.created.len().min(10)).unwrap_or(&s.created);
        let title = if s.title.trim().is_empty() {
            "(untitled)"
        } else {
            s.title.as_str()
        };
        let short: String = title.chars().take(54).collect();
        println!("{:<24}  {:<10}  {:<6}  {}", s.id, created, s.turns, short);
    }
}
