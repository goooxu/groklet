//! Disabled child-network seccomp filter stub (OS sandbox stripped).

#[cfg(target_os = "linux")]
pub fn prebuilt_child_network_filter() -> &'static [libc::sock_filter] {
    &[]
}

pub fn restrict_child_network(_cmd: &mut tokio::process::Command) {}

pub fn restrict_child_network_std(_cmd: &mut std::process::Command) {}
