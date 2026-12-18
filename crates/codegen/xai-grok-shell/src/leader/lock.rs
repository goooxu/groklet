//! Disabled leader lock stub (standalone single-process mode).

use std::io;
use std::path::{Path, PathBuf};

pub use xai_grok_file_lock::{LockError, SLOT_DIR_ENV};

pub const LEADER_SOCKET_ENV: &str = "GROK_LEADER_SOCKET";

pub fn compute_ws_url_suffix(ws_url: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in ws_url.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn lock_path_for_ws_url_in(root: &Path, ws_url: &str) -> PathBuf {
    root.join(format!("leader-{}.lock", compute_ws_url_suffix(ws_url)))
}

pub fn lock_path_for_ws_url(ws_url: &str) -> PathBuf {
    lock_path_for_ws_url_in(&crate::util::grok_home::grok_home(), ws_url)
}

pub fn socket_path_for_ws_url_in(root: &Path, ws_url: &str) -> PathBuf {
    root.join(format!("leader-{}.sock", compute_ws_url_suffix(ws_url)))
}

pub fn socket_path_for_ws_url(ws_url: &str) -> PathBuf {
    socket_path_for_ws_url_in(&crate::util::grok_home::grok_home(), ws_url)
}

pub fn ws_url_suffix_from_paths(_lock_path: &Path, _socket_path: &Path) -> Option<String> {
    None
}

pub struct LeaderLock {
    socket_path: PathBuf,
    lock_path: PathBuf,
}

impl LeaderLock {
    pub fn new(ws_url: &str) -> Self {
        Self {
            socket_path: socket_path_for_ws_url(ws_url),
            lock_path: lock_path_for_ws_url(ws_url),
        }
    }

    pub fn socket_path(&self) -> &PathBuf {
        &self.socket_path
    }

    pub fn lock_path(&self) -> &PathBuf {
        &self.lock_path
    }

    pub fn try_acquire(&mut self) -> Result<bool, LockError> {
        Ok(false)
    }

    pub async fn acquire_reopen_timeout(
        &mut self,
        _timeout: std::time::Duration,
    ) -> Result<(), LockError> {
        Err(LockError::Contended {
            path: self.lock_path.clone(),
        })
    }

    pub fn cleanup_socket(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn read_pid_from_path(_path: &Path) -> Option<u32> {
        None
    }

    pub fn write_pid(&mut self) -> io::Result<()> {
        Ok(())
    }

    pub fn read_pid(&self) -> Option<u32> {
        None
    }

    pub fn release(&mut self) -> io::Result<()> {
        Ok(())
    }

    pub fn is_held(&self) -> bool {
        false
    }
}
