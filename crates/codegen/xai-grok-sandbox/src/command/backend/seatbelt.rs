//! Disabled macOS Seatbelt backend stub (OS sandbox stripped).

use std::path::Path;
use crate::command::backend::{
    BackendName, CommandTag, SandboxBackend, SandboxCommandError, WrappedCommand,
};
use crate::command::policy::SandboxPolicy;

pub use crate::command::detect::SANDBOX_EXEC;

#[derive(Debug, Default)]
pub struct SeatbeltBackend;

impl SeatbeltBackend {
    pub fn new() -> SeatbeltBackend {
        SeatbeltBackend
    }
}

impl SandboxBackend for SeatbeltBackend {
    fn name(&self) -> BackendName {
        BackendName::Seatbelt
    }

    fn wrap(
        &self,
        _command: &mut std::process::Command,
        _policy: &SandboxPolicy,
        _cwd: &Path,
        _tag: &CommandTag,
    ) -> Result<WrappedCommand, SandboxCommandError> {
        Err(SandboxCommandError::Unavailable)
    }
}

pub fn probe_sandbox_exec() -> bool {
    false
}
