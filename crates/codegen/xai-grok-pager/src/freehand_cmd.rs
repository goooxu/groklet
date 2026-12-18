//! CLI helpers for `sessions` and `export` subcommands under `--session-mode freehand`.
//!
//! Interactive sessions and headless (`-p`) runs both use Groklet's unified Minimal TUI
//! and ACP pipeline via `xai_grok_shell::freehand::acp_bridge`.

use crate::export_cmd::ExportArgs;
use anyhow::{Context, Result};
use std::io::{self, Write};
use std::path::PathBuf;
use xai_grok_shell::freehand::store::{
    export_markdown, find_session, list_sessions, list_trashed_sessions, purge_session,
    restore_session, trash_session,
};

pub fn run_sessions_list(limit: usize, all_cwds: bool) -> Result<()> {
    let cwd = std::env::current_dir().ok();
    let filter = if all_cwds { None } else { cwd.as_deref() };
    let sessions = list_sessions(filter, limit);
    print_freehand_sessions(&sessions);
    Ok(())
}

pub fn run_sessions_trash_list(limit: usize) -> Result<()> {
    let trashed = list_trashed_sessions(limit);
    if trashed.is_empty() {
        println!("Trash is empty.");
        return Ok(());
    }
    print_freehand_sessions(&trashed);
    Ok(())
}

pub fn run_sessions_delete(id: &str, purge: bool) -> Result<()> {
    if purge {
        let removed = purge_session(id)?;
        println!("Permanently deleted FreeHand session {removed}");
    } else {
        let dst = trash_session(id)?;
        println!(
            "Moved FreeHand session '{}' to trash ({}). Use `groklet --session-mode freehand sessions restore {}` to recover.",
            id,
            dst.display(),
            dst.file_name().and_then(|n| n.to_str()).unwrap_or(id)
        );
    }
    Ok(())
}

pub fn run_sessions_restore(id: &str) -> Result<()> {
    let restored = restore_session(id)?;
    println!(
        "Restored FreeHand session {}",
        restored.file_name().and_then(|n| n.to_str()).unwrap_or(id)
    );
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
