//! Pure renderer over [`DiskUsageReport`].
//! `xai_grok_config::grok_home()`, whose first call creates the home, must stay out of this module.

use std::borrow::Cow;
use std::io::Write;
use std::path::Path;

use unicode_width::UnicodeWidthStr;
use xai_fast_worktree::WorktreeStatus;

use super::{DiskUsageReport, Registration, RegistryState, WorktreeUsage};
use crate::util::{format_age, format_bytes, pad_to_width, truncate_to_width};

const SIZE_WIDTH: usize = 10;
const AGE_WIDTH: usize = 10;
const TYPE_HEADER: &str = "TYPE";
const LABEL_HEADER: &str = "LABEL";
const LABEL_WIDTH_MAX: usize = 24;

pub fn print_report(
    report: &DiskUsageReport,
    now: i64,
    out: &mut impl Write,
) -> std::io::Result<()> {
    let home_label = home_prefix_label(&report.grok_home);
    writeln!(out, "Disk usage for {home_label}")?;
    for entry in &report.top_level_dirs {
        writeln!(
            out,
            "  {:>SIZE_WIDTH$}  {}",
            size_cell(entry.bytes),
            entry.name
        )?;
    }
    if report.root_files_bytes > 0 {
        writeln!(
            out,
            "  {:>SIZE_WIDTH$}  (top-level files)",
            format_bytes(report.root_files_bytes)
        )?;
    }
    writeln!(
        out,
        "  {:>SIZE_WIDTH$}  total",
        format_bytes(report.total_bytes)
    )?;
    print_redirect_rows(report, out)?;
    print_skip_notes(report, out)?;
    // The proven statement replaces the general note rather than joining it.
    if report.total_exceeds_volume_used() {
        writeln!(
            out,
            "  Total exceeds the used space on this volume, so shared blocks are counted once per path."
        )?;
    }

    let _ = now;
    Ok(())
}

pub(crate) fn print_redirect_rows(
    report: &DiskUsageReport,
    out: &mut impl Write,
) -> std::io::Result<()> {
    if report.redirections_bytes == 0
        && report.orphaned_redirections.is_empty()
        && report.unattributed_redirect_dirs.is_empty()
    {
        return Ok(());
    }
    writeln!(out)?;
    writeln!(out, "Redirections")?;
    writeln!(
        out,
        "  {:>SIZE_WIDTH$}  Redirections",
        format_bytes(report.redirections_bytes)
    )?;
    let orphaned_bytes = report
        .orphaned_redirections
        .iter()
        .map(|row| row.bytes)
        .fold(0, u64::saturating_add);
    if !report.orphaned_redirections.is_empty() {
        writeln!(
            out,
            "  {:>SIZE_WIDTH$}  Orphaned redirections",
            format_bytes(orphaned_bytes)
        )?;
        for row in &report.orphaned_redirections {
            writeln!(
                out,
                "  {:>SIZE_WIDTH$}  {}",
                format_bytes(row.bytes),
                row.id
            )?;
        }
    }
    let unattributed_bytes = report
        .unattributed_redirect_dirs
        .iter()
        .map(|row| row.bytes)
        .fold(0, u64::saturating_add);
    if !report.unattributed_redirect_dirs.is_empty() {
        writeln!(
            out,
            "  {:>SIZE_WIDTH$}  Unattributed redirect directories",
            format_bytes(unattributed_bytes)
        )?;
        for row in &report.unattributed_redirect_dirs {
            writeln!(
                out,
                "  {:>SIZE_WIDTH$}  {}",
                format_bytes(row.bytes),
                row.path
            )?;
        }
    }
    Ok(())
}

pub fn print_missing_home(grok_home: &str, out: &mut impl Write) -> std::io::Result<()> {
    writeln!(
        out,
        "Nothing on disk yet at {}.",
        home_prefix_label(grok_home)
    )
}

pub(crate) fn print_missing_home_report(
    report: &DiskUsageReport,
    out: &mut impl Write,
) -> std::io::Result<()> {
    print_missing_home(&report.grok_home, out)?;
    print_redirect_rows(report, out)?;
    print_skip_notes(report, out)
}

fn print_skip_notes(report: &DiskUsageReport, out: &mut impl Write) -> std::io::Result<()> {
    if report.skips.unreadable_dirs > 0 {
        let (noun, pronoun) = if report.skips.unreadable_dirs == 1 {
            ("directory", "it")
        } else {
            ("directories", "them")
        };
        writeln!(
            out,
            "  {} {noun} could not be read; what is under {pronoun} may be missing from the total. RUST_LOG=debug names {pronoun}.",
            report.skips.unreadable_dirs,
        )?;
    }
    if report.skips.unstatable_entries > 0 {
        writeln!(
            out,
            "  {} {} could not be read and {} not counted.",
            report.skips.unstatable_entries,
            count_noun(report.skips.unstatable_entries, "entry", "entries"),
            count_verb(report.skips.unstatable_entries)
        )?;
    }
    if report.skips.other_filesystem_dirs > 0 {
        writeln!(
            out,
            "  {} {} on another filesystem and {} not counted, here or in any row.",
            report.skips.other_filesystem_dirs,
            count_noun(
                report.skips.other_filesystem_dirs,
                "directory is",
                "directories are"
            ),
            count_verb(report.skips.other_filesystem_dirs),
        )?;
    }
    if report.unfollowed_dir_symlinks > 0 {
        let (noun, pronoun) = if report.unfollowed_dir_symlinks == 1 {
            ("symlink to a directory is", "its")
        } else {
            ("symlinks to directories are", "their")
        };
        writeln!(
            out,
            "  {} top-level {noun} not followed, so {pronoun} contents are missing from the total.",
            report.unfollowed_dir_symlinks,
        )?;
    }
    Ok(())
}

/// A dash where nothing was measured, which is not zero bytes.
fn size_cell(bytes: Option<u64>) -> String {
    bytes.map_or_else(|| "-".to_owned(), format_bytes)
}

fn count_noun(n: u64, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 { one } else { many }
}

fn count_verb(n: u64) -> &'static str {
    if n == 1 { "is" } else { "are" }
}

fn kind_cell(wt: &WorktreeUsage) -> Cow<'static, str> {
    match &wt.registration {
        Registration::Untracked => Cow::Owned(format!("untracked ({})", wt.kind.as_ref())),
        Registration::Tracked(rec) => match rec.status {
            WorktreeStatus::Dead => Cow::Owned(format!("{} (dead)", wt.kind.as_ref())),
            WorktreeStatus::Alive => Cow::Borrowed(wt.kind.into()),
        },
    }
}

fn abbreviate(path: &str, home: &str, label: &str) -> String {
    match Path::new(path).strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => label.to_owned(),
        Ok(rest) => format!("{label}/{}", rest.display()),
        Err(_) => path.to_owned(),
    }
}

fn home_prefix_label(grok_home: &str) -> String {
    crate::util::display_grok_home_prefix_for(Path::new(grok_home))
}
