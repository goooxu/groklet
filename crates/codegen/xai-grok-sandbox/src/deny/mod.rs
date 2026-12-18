//! Disabled deny-glob expansion stub (OS sandbox stripped).

pub(crate) mod glob {
    use std::path::{Path, PathBuf};

    pub(crate) fn expand_deny_globs(_workspace: &Path, _patterns: &[String]) -> Vec<PathBuf> {
        Vec::new()
    }
}

use std::path::{Path, PathBuf};

pub(crate) fn is_glob(entry: &str) -> bool {
    entry.contains('*') || entry.contains('?') || entry.contains('[')
}

pub(crate) fn ancestors_within_writable_roots(
    _target: &Path,
    _writable_roots: &[PathBuf],
) -> Vec<PathBuf> {
    Vec::new()
}

pub(crate) fn resolve_deny_paths(_workspace: &Path, _deny: &[PathBuf]) -> Vec<PathBuf> {
    Vec::new()
}

pub(crate) fn effective_deny_paths(_workspace: &Path, _deny: &[PathBuf]) -> Vec<PathBuf> {
    Vec::new()
}

pub(crate) fn exact_deny_path_strings(_workspace: &Path, _exact: &[PathBuf]) -> Vec<String> {
    Vec::new()
}

pub(crate) fn deny_path_is_dir(_canonical: &Path) -> bool {
    false
}
