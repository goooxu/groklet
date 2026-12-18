pub struct GitContext {
    pub is_git_repo: bool,
}

pub fn collect_git_context(cwd: &str) -> GitContext {
    let mut cur = Some(std::path::Path::new(cwd));
    let mut is_git_repo = false;
    while let Some(dir) = cur {
        if dir.join(".git").exists() {
            is_git_repo = true;
            break;
        }
        cur = dir.parent();
    }
    GitContext { is_git_repo }
}
