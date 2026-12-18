//! Directory-chain primitive (git discovery disabled; uses `cwd` directly).

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct RepoDirChain {
    /// Always `None` (git integration disabled).
    pub git_root: Option<PathBuf>,
    /// Always `[cwd]`.
    pub dirs: Vec<PathBuf>,
}

impl RepoDirChain {
    pub fn resolve(cwd: &Path) -> Self {
        Self::resolve_under_home(cwd, xai_dirs::home_dir().as_deref())
    }

    pub fn resolve_under_home(cwd: &Path, _home: Option<&Path>) -> Self {
        Self {
            git_root: None,
            dirs: vec![cwd.to_path_buf()],
        }
    }
}

pub fn canonical_or_raw(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}
