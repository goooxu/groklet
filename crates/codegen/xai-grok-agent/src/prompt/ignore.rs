//! Gitignore integration stub (git integration disabled).

use ignore::gitignore::Gitignore;
use std::path::Path;

pub fn build_gitignore(_repo_root: Option<&Path>) -> Option<Gitignore> {
    None
}

pub fn is_ignored(_path: &Path, _gitignore: Option<&Gitignore>, _repo_root: Option<&Path>) -> bool {
    false
}
