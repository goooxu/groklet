//! Disabled third-party plugin git installer stub.

#![allow(dead_code, unused_variables)]

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub enum InstallSource {
    Git {
        url: String,
        git_ref: Option<String>,
        subpath: Option<String>,
    },
    Local {
        path: PathBuf,
    },
}

pub fn parse_install_source(source: &str, cwd: &Path) -> InstallSource {
    let p = Path::new(source);
    if p.is_absolute() || source.starts_with('.') || source.starts_with('/') {
        InstallSource::Local {
            path: if p.is_absolute() { p.to_path_buf() } else { cwd.join(p) },
        }
    } else {
        InstallSource::Git {
            url: source.to_string(),
            git_ref: None,
            subpath: None,
        }
    }
}
