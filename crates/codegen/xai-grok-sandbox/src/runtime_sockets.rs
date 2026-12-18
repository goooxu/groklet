//! Disabled bwrap runtime socket deny stub (OS sandbox stripped).

use std::io;
use std::path::PathBuf;

pub(crate) const BWRAP_RUNTIME_SOCKET_DENY_ENV_VAR: &str = "__GROK_BWRAP_RUNTIME_SOCKET_DENY";

pub(crate) fn dbus_socket_deny_paths() -> Vec<PathBuf> {
    Vec::new()
}

pub(crate) fn runtime_socket_deny_paths() -> Vec<PathBuf> {
    Vec::new()
}

pub(crate) fn materialize_runtime_socket_deny_paths_from(_raw: &str) -> Vec<PathBuf> {
    Vec::new()
}

pub(crate) fn encode_bwrap_runtime_socket_denies(_paths: &[PathBuf]) -> io::Result<String> {
    Ok(String::new())
}

pub(crate) fn append_socket_denies(
    _deny: &mut Vec<PathBuf>,
    _runtime_socket_denies: &mut Vec<PathBuf>,
    _policy: &[PathBuf],
) -> io::Result<()> {
    Ok(())
}
