//! Git content filter inspection stub (git integration disabled).

use std::path::Path;

pub(crate) fn read_local_git_config_entries(_cwd: &Path) -> Option<Vec<(String, String)>> {
    Some(Vec::new())
}

pub fn filter_command_driver(_name: &str) -> Option<&'static str> {
    None
}
