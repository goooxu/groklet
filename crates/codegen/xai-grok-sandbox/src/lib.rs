#![allow(
    unused_imports,
    unused_variables,
    unused_mut,
    unreachable_code,
    dead_code
)]
//! OS-level sandboxing for Grok Build via [nono](https://crates.io/crates/nono).
//!
//! Applied once at process startup. Covers in-process `tokio::fs` calls and child processes.
//! Network is left open at the process level (agent needs LLM API); child network is blocked per-subprocess via seccomp.
//!
//! The `enforce` feature (on by default) pulls in `nono` for kernel-enforced sandboxing (Landlock/Seatbelt).
//! When disabled, the crate still provides lightweight helpers (`log_violation`, `should_restrict_child_network`, `child_net`).
//! Those helpers compile on all targets including musl.
//!
//! ```rust,no_run
//! use xai_grok_sandbox::{SandboxManager, ProfileName};
//! use std::path::Path;
//!
//! let workspace = Path::new("/home/user/project");
//! let mut sandbox = SandboxManager::new(ProfileName::Workspace, workspace);
//! sandbox.apply(workspace).expect("sandbox apply failed");
//! sandbox.install();
//! ```
#![deny(clippy::indexing_slicing)]
mod allow_path;
pub mod child_net;
pub mod command;
mod deny;
mod hook_write_deny;
mod logging;
mod network_policy;
mod paths;
mod profiles;
mod read_deny_verify;
mod runtime_sockets;
#[cfg(test)]
mod test_util;
mod types;
pub use hook_write_deny::{profile_enforces_hook_write_deny, verify_hook_write_deny_enforced};
pub use logging::SandboxLogger;
pub use network_policy::{
    ChildNetworkPolicy, NETWORK_POLICY_SNAPSHOT_VERSION, NetworkPolicySnapshot,
    NetworkPolicySnapshotError, WebsiteAction, WebsiteOrigin, WebsiteOriginError, WebsitePolicy,
};
pub use profiles::{
    ProfileName, SandboxConfig, SandboxProfile, load_sandbox_config, sandbox_profile_conflicts,
};
pub use read_deny_verify::{verify_data_write_deny_enforced, verify_read_deny_enforced};
pub use types::{SandboxEvent, SandboxEventType, SandboxMetrics};
/// Whether this profile requires direct-hook write protection (non-devbox enforcing profiles).
/// Shell fails closed when protection cannot be applied.
pub fn requires_hook_write_deny(profile: &ProfileName, workspace: &Path) -> bool {
    if !profile_enforces_hook_write_deny(profile) || *profile == ProfileName::Off {
        return false;
    }
    let config = profiles::load_sandbox_config(workspace);
    match profile {
        ProfileName::Custom(name) => {
            config.profiles.get(name).and_then(|p| p.extends.as_deref()) != Some("devbox")
        }
        ProfileName::Devbox => false,
        _ => true,
    }
}
#[cfg(all(feature = "enforce", unix))]
use nono::Sandbox;
use std::path::Path;
#[cfg(any(target_os = "linux", test))]
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
static SANDBOX: OnceLock<GlobalSandboxState> = OnceLock::new();
static CONFIGURED_PROFILE: OnceLock<String> = OnceLock::new();
static CONFINEMENT_ROOT: OnceLock<std::path::PathBuf> = OnceLock::new();
static AUTO_ALLOW_BASH: AtomicBool = AtomicBool::new(false);
const BWRAP_ENV_VAR: &str = "__GROK_INSIDE_BWRAP";
pub fn is_inside_bwrap() -> bool {
    std::env::var(BWRAP_ENV_VAR).is_ok()
}
pub fn trust_bwrap_marker_for_devbox() -> bool {
    false
}
struct GlobalSandboxState {
    profile: String,
    logger: SandboxLogger,
    applied: bool,
    restrict_network_at_known_linux_launches: bool,
}
/// The per-spawn seccomp filter is self-contained: it needs neither Landlock nor bwrap, so it keys on the resolved `restrict_network` alone.
/// In the degraded states (Landlock unsupported, or `Sandbox::apply` failing inside bwrap) this filter is the only remaining enforcement.
/// Keying on Landlock success would silently disable that session-long child-network control; keying on the config is the fail-closed direction.
fn restrict_network_at_known_linux_launches(configured: bool) -> bool {
    configured && cfg!(target_os = "linux")
}
/// Whether known Linux child launch paths should install the seccomp network filter.
pub fn should_restrict_child_network() -> bool {
    SANDBOX
        .get()
        .is_some_and(|state| state.restrict_network_at_known_linux_launches)
}
/// Whether bash commands should be auto-approved when the sandbox is active.
pub fn should_auto_allow_bash() -> bool {
    AUTO_ALLOW_BASH.load(Ordering::Relaxed) && is_active()
}
pub fn set_auto_allow_bash(enabled: bool) {
    AUTO_ALLOW_BASH.store(enabled, Ordering::Relaxed);
}
/// Record the resolved sandbox profile at process startup (including `"off"`).
pub fn set_configured_profile(name: impl Into<String>) {
    let _ = CONFIGURED_PROFILE.set(name.into());
}
/// Resolved sandbox profile from startup, or `None` if `set_configured_profile` was never called.
pub fn configured_profile_name() -> Option<&'static str> {
    CONFIGURED_PROFILE.get().map(|s| s.as_str())
}
/// The non-`off` sandbox profile this process was requested with, if any. This is the configured request, not a report
/// that enforcement succeeded. `is_active()` can be false while the process is still confined (e.g. some Linux bwrap
/// paths). A requested-but-unapplied profile already warns the user; keying on the request is the fail-closed choice.
pub fn requested_confinement_profile() -> Option<&'static str> {
    configured_profile_name().filter(|name| profile_confines(name))
}
/// Record the workspace the startup sandbox is scoped to.
pub fn set_confinement_root(workspace: &Path) {
    let _ = CONFINEMENT_ROOT.set(workspace.to_path_buf());
}
/// The workspace that [`requested_confinement_profile`] confines this process to, or `None` without one.
pub fn confinement_root() -> Option<&'static Path> {
    requested_confinement_profile()?;
    CONFINEMENT_ROOT.get().map(std::path::PathBuf::as_path)
}
fn profile_confines(name: &str) -> bool {
    name.parse::<ProfileName>()
        .is_ok_and(|profile| profile != ProfileName::Off)
}
/// Whether the sandbox was successfully applied to this process.
pub fn is_active() -> bool {
    SANDBOX.get().is_some_and(|s| s.applied)
}
/// The active sandbox profile name, or `None` if sandbox is not applied.
pub fn profile_name() -> Option<&'static str> {
    SANDBOX
        .get()
        .filter(|s| s.applied)
        .map(|s| s.profile.as_str())
}
/// The violation is flushed to disk immediately. No-op if sandbox is not active.
pub fn log_violation(target: &str, operation: &str) {
    if let Some(state) = SANDBOX.get() {
        state.logger.log(SandboxEvent::fs_violation(
            &state.profile,
            target,
            operation,
        ));
        let _ = state.logger.flush_to_disk();
    }
}
/// Flush sandbox events to disk. No-op if not initialized.
pub fn flush() {
    if let Some(state) = SANDBOX.get()
        && let Err(e) = state.logger.flush_to_disk()
    {
        tracing::warn!(error = %e, "Failed to flush sandbox events to disk");
    }
}
/// Violation metrics, or `None` if sandbox is not active.
pub fn metrics() -> Option<&'static SandboxMetrics> {
    SANDBOX.get().map(|s| s.logger.metrics())
}
/// Manages the OS-level sandbox. Call `apply()` then `install()`.
pub struct SandboxManager {
    profile: ProfileName,
    logger: SandboxLogger,
    net_restricted: bool,
    applied: bool,
}
impl SandboxManager {
    /// Nothing is applied until `apply()` is called.
    pub fn new(profile: ProfileName, _workspace: &Path) -> Self {
        let net_restricted = profile.restricts_network();
        Self {
            profile,
            logger: SandboxLogger::new(),
            net_restricted,
            applied: false,
        }
    }
    /// Apply the sandbox to the current process. **Irreversible.**
    /// Degrades gracefully if the platform doesn't support it.
    #[cfg(all(feature = "enforce", unix))]
    pub fn apply(&mut self, workspace: &Path) -> anyhow::Result<()> {
        if self.profile == ProfileName::Off {
            tracing::info!("Sandbox disabled (profile: off)");
            return Ok(());
        }
        if requires_hook_write_deny(&self.profile, workspace) {
            xai_grok_config::ensure_grok_hook_slots(paths::grok_home().as_path())
                .map_err(|e| anyhow::anyhow!("hook write-deny ensure failed: {e}"))?;
        }
        hook_write_deny::maybe_install_namespace_lockdown_inside_bwrap(&self.profile, workspace)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let config = profiles::load_sandbox_config(workspace);
        let mut resolved = self.profile.resolve_profile(workspace, &config)?;
        self.net_restricted = resolved.restrict_network;
        let support = Sandbox::support_info();
        if !support.is_supported {
            tracing::warn!(
                details = %support.details,
                "Sandbox not supported on this platform, continuing without sandbox"
            );
            self.logger.log(SandboxEvent::apply_failed(
                &self.profile.to_string(),
                workspace,
                &support.details,
            ));
            return Ok(());
        }
        let caps = ProfileName::capability_set_from_profile(workspace, &resolved)?;
        resolved.deny = deny::effective_deny_paths(workspace, &resolved.deny);
        match Sandbox::apply(&caps) {
            Ok(_) => {
                self.applied = true;
                self.logger.log(SandboxEvent::profile_applied(
                    &self.profile.to_string(),
                    workspace,
                    &resolved,
                ));
                tracing::info!(
                    profile = %self.profile,
                    workspace = %workspace.display(),
                    restrict_network_configured = self.net_restricted,
                    "Sandbox applied (kernel-enforced, irreversible)"
                );
                Ok(())
            }
            Err(e) => {
                tracing::warn!(
                    profile = %self.profile,
                    error = %e,
                    "Sandbox could not be applied, continuing without sandbox"
                );
                self.logger.log(SandboxEvent::apply_failed(
                    &self.profile.to_string(),
                    workspace,
                    &e,
                ));
                Ok(())
            }
        }
    }
    /// Stub when `enforce` feature is disabled; sandbox is not applied.
    #[cfg(not(all(feature = "enforce", unix)))]
    pub fn apply(&mut self, _workspace: &Path) -> anyhow::Result<()> {
        tracing::info!(
            profile = %self.profile,
            "Sandbox enforcement unavailable (built without 'enforce' feature)"
        );
        Ok(())
    }
    /// Store globally for session-lifetime violation logging.
    pub fn install(self) {
        let _ = self.logger.flush_to_disk();
        let _ = SANDBOX.set(GlobalSandboxState {
            profile: self.profile.to_string(),
            logger: self.logger,
            applied: self.applied,
            restrict_network_at_known_linux_launches: restrict_network_at_known_linux_launches(
                self.net_restricted,
            ),
        });
    }
    #[cfg(all(feature = "enforce", unix))]
    pub fn support_info() -> nono::SupportInfo {
        Sandbox::support_info()
    }
    pub fn is_applied(&self) -> bool {
        self.applied
    }
    /// Whether known Linux child launch paths should install the seccomp network filter.
    pub fn restrict_child_network(&self) -> bool {
        restrict_network_at_known_linux_launches(self.net_restricted)
    }
    pub fn profile(&self) -> &ProfileName {
        &self.profile
    }
    /// Access the sandbox event logger (before `install()`).
    pub fn logger(&self) -> &SandboxLogger {
        &self.logger
    }
}
/// Build a bwrap command that re-execs the current process with `deny_write` paths mounted read-only. `deny_read` paths
/// are bound over with an unreadable placeholder (EPERM on read). Returns `None` if already inside bwrap. Caller should
/// `cmd.exec()` the result.
pub fn bwrap_reexec_command(
    deny_write: &[&str],
    deny_read: &[&str],
) -> Option<std::process::Command> {
    #[cfg(target_os = "linux")]
    {
        bwrap_reexec_command_ex(deny_write, None, deny_read, &[])
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (deny_write, deny_read);
        None
    }
}
/// Like [`bwrap_reexec_command`] plus the optional hook and runtime-socket plans.
#[cfg(target_os = "linux")]
pub(crate) fn bwrap_reexec_command_ex(
    deny_write_optional: &[&str],
    hook_plan: Option<&hook_write_deny::HookWriteDenyBwrapPlan>,
    deny_read: &[&str],
    runtime_socket_denies: &[PathBuf],
) -> Option<std::process::Command> {
    if is_inside_bwrap() {
        return None;
    }
    let self_exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            eprintln!("error: could not resolve the current executable for the bwrap re-exec: {e}");
            return None;
        }
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut cmd = std::process::Command::new("bwrap");
    cmd.arg("--cap-drop").arg("ALL");
    cmd.arg("--bind").arg("/").arg("/");
    for path in deny_write_optional {
        if Path::new(path).exists() {
            cmd.arg("--ro-bind").arg(path).arg(path);
        }
    }
    if let Some(plan) = hook_plan
        && let Err(e) = hook_write_deny::append_hook_plan_binds(&mut cmd, plan)
    {
        eprintln!("error: hook write-deny plan materialization failed: {e}");
        return None;
    }
    if !deny_read.is_empty() {
        for path in deny_read {
            let Some(blocked) = bwrap_blocked_source_for_path(Path::new(path)) else {
                eprintln!(
                    "error: could not create bwrap placeholder for read-deny path {path}; \
                     refusing to start with a partial sandbox"
                );
                return None;
            };
            cmd.arg("--ro-bind").arg(&blocked).arg(path);
        }
    }
    let sentinel = match read_deny_verify::ensure_bwrap_sentinel_dir() {
        Ok(path) => path,
        Err(e) => {
            eprintln!("error: could not prepare the bwrap containment sentinel: {e}");
            return None;
        }
    };
    cmd.arg("--ro-bind").arg(&sentinel).arg(&sentinel);
    cmd.arg("--dev-bind").arg("/dev").arg("/dev");
    cmd.arg("--proc").arg("/proc");
    let encoded_runtime_socket_denies =
        match runtime_sockets::encode_bwrap_runtime_socket_denies(runtime_socket_denies) {
            Ok(encoded) => encoded,
            Err(error) => {
                eprintln!("error: runtime-socket deny handoff encoding failed: {error}");
                return None;
            }
        };
    cmd.env(BWRAP_ENV_VAR, "1");
    cmd.env(
        runtime_sockets::BWRAP_RUNTIME_SOCKET_DENY_ENV_VAR,
        encoded_runtime_socket_denies,
    );
    cmd.arg("--").arg(self_exe).args(args);
    Some(cmd)
}
/// Choose file vs directory placeholder for a deny path (existing dirs need a dir bind).
#[cfg(all(feature = "enforce", target_os = "linux"))]
fn bwrap_blocked_source_for_path(path: &Path) -> Option<PathBuf> {
    if deny::deny_path_is_dir(path) {
        bwrap_blocked_placeholder("sandbox-blocked-dir", true)
    } else {
        bwrap_blocked_placeholder("sandbox-blocked", false)
    }
}
/// Without kernel enforcement there are no read-deny placeholders to bind over.
#[cfg(all(not(feature = "enforce"), target_os = "linux"))]
fn bwrap_blocked_source_for_path(_path: &Path) -> Option<PathBuf> {
    None
}
/// chmod a placeholder to mode 000 so a bwrap bind-over yields EPERM on read.
#[cfg(all(feature = "enforce", target_os = "linux"))]
fn chmod_000(path: &Path) -> Option<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = std::fs::metadata(path).ok()?.permissions();
    perms.set_mode(0o000);
    std::fs::set_permissions(path, perms).ok()?;
    Some(())
}
/// Zero-permission placeholder (file or dir) under `grok_home` used by bwrap bind-over. The placeholder name is suffixed
/// with the current PID so concurrent grok processes don't race each other's create/remove/chmod on a shared path. A lost
/// race could yield `None`, silently dropping the bind and failing open.
#[cfg(all(feature = "enforce", target_os = "linux"))]
fn bwrap_blocked_placeholder(name: &str, want_dir: bool) -> Option<PathBuf> {
    use std::fs::OpenOptions;
    let path = paths::grok_home().join(format!("{name}.{}", std::process::id()));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok()?;
    }
    if path.exists() {
        if path.is_dir() == want_dir {
            chmod_000(&path)?;
            return Some(path);
        }
        if path.is_dir() {
            std::fs::remove_dir_all(&path).ok()?;
        } else {
            std::fs::remove_file(&path).ok()?;
        }
    }
    if want_dir {
        std::fs::create_dir(&path).ok()?;
    } else {
        OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&path)
            .ok()?;
    }
    chmod_000(&path)?;
    Some(path)
}
/// Whether a profile write-denies `/data` via the devbox bwrap bind (built-in `devbox` or a custom profile that `extends = "devbox"`).
/// This is a pure mount, so it applies even WITHOUT the `enforce` feature.
#[cfg(target_os = "linux")]
fn is_devbox_based(profile: &ProfileName, config: &SandboxConfig) -> bool {
    match profile {
        ProfileName::Devbox => true,
        ProfileName::Custom(name) => {
            config.profiles.get(name).and_then(|p| p.extends.as_deref()) == Some("devbox")
        }
        _ => false,
    }
}
/// Whether kernel read-deny enforcement is required. This is the single source of truth, so callers (e.g. the shell's
/// fail-closed startup path) cannot drift and silently fail open. Keying "requires" on that empty-on-error result would
/// silently downgrade to fail-open (Linux) when resolution hiccups. This intrinsic check stays fail-closed.
#[cfg(all(feature = "enforce", unix))]
pub fn requires_read_deny(profile: &ProfileName, workspace: &Path) -> bool {
    match profile {
        ProfileName::Custom(name) => {
            let config = profiles::load_sandbox_config(workspace);
            config.profiles.get(name).is_some_and(|p| {
                if !p.deny.is_empty() {
                    return true;
                }
                match p.restrict_network {
                    Some(explicit) => explicit,
                    None => p
                        .extends
                        .as_deref()
                        .and_then(|base| base.parse::<ProfileName>().ok())
                        .is_some_and(|base| base.restricts_network()),
                }
            })
        }
        _ => false,
    }
}
/// Stub when `enforce` is unavailable; nothing is kernel-enforced.
#[cfg(not(all(feature = "enforce", unix)))]
pub fn requires_read_deny(_profile: &ProfileName, _workspace: &Path) -> bool {
    false
}
/// Whether an existing `/data` needs the devbox bwrap read-only bind.
///
/// Filesystem errors other than `NotFound` conservatively require bwrap.
#[cfg(target_os = "linux")]
pub fn requires_data_write_deny(profile: &ProfileName, workspace: &Path) -> bool {
    requires_data_write_deny_for(
        profile,
        &profiles::load_sandbox_config(workspace),
        data_path_requires_bind(Path::new("/data")),
    )
}
#[cfg(target_os = "linux")]
fn requires_data_write_deny_for(
    profile: &ProfileName,
    config: &SandboxConfig,
    is_data_present: bool,
) -> bool {
    is_devbox_based(profile, config) && is_data_present
}
#[cfg(target_os = "linux")]
fn data_path_requires_bind(path: &Path) -> bool {
    path.try_exists().unwrap_or(true)
}
/// Whether a `resolve_profile` failure must refuse startup. Any profile that enforces hook write-deny or its own deny
/// list cannot proceed with an empty plan. Devbox resolution is infallible today, so that arm is defense in depth against
/// a future fallible resolve step.
#[cfg(all(feature = "enforce", target_os = "linux"))]
fn resolve_failure_must_refuse(profile: &ProfileName, workspace: &Path) -> bool {
    requires_hook_write_deny(profile, workspace)
        || requires_read_deny(profile, workspace)
        || requires_data_write_deny(profile, workspace)
}
#[cfg(target_os = "linux")]
struct BwrapDenyPlan {
    deny_write_optional: Vec<String>,
    hook_plan: Option<hook_write_deny::HookWriteDenyBwrapPlan>,
    deny_read: Vec<String>,
    runtime_socket_denies: Vec<PathBuf>,
    requires_read_deny: bool,
}
#[cfg(all(feature = "enforce", target_os = "linux"))]
fn bwrap_deny_plan(profile: &ProfileName, workspace: &Path) -> Option<BwrapDenyPlan> {
    let config = profiles::load_sandbox_config(workspace);
    let requires_read_deny = requires_read_deny(profile, workspace);
    let deny_write_optional: Vec<String> = if requires_data_write_deny(profile, workspace) {
        vec!["/data".to_string()]
    } else {
        Vec::new()
    };
    let resolved = if *profile == ProfileName::Off {
        None
    } else {
        match profile.resolve_profile_with_runtime_sockets(workspace, &config) {
            Ok(resolved) => Some(resolved),
            Err(e) => {
                if resolve_failure_must_refuse(profile, workspace) {
                    eprintln!("error: sandbox profile resolve failed: {e}");
                    return None;
                }
                None
            }
        }
    };
    let entries = resolved
        .as_ref()
        .map(|(profile, _)| profile.deny.clone())
        .unwrap_or_default();
    let runtime_socket_denies = resolved
        .as_ref()
        .map(|(_, sockets)| sockets.clone())
        .unwrap_or_default();
    let needs_hooks = requires_hook_write_deny(profile, workspace);
    let hook_plan = if needs_hooks {
        match hook_write_deny::prepare_hook_write_deny(profile) {
            Ok(hook_write_deny::HookWriteDenyPrepare::NotRequired) => None,
            Ok(hook_write_deny::HookWriteDenyPrepare::Plan(plan)) => Some(plan),
            Err(e) => {
                eprintln!("error: hook write-deny plan failed: {e}");
                return None;
            }
        }
    } else {
        None
    };
    if needs_hooks && hook_plan.is_none() {
        eprintln!("error: hook write-deny is required but no plan was prepared");
        return None;
    }
    let (exact, globs) = deny::partition_deny_entries(&entries);
    let mut deny_read = deny::exact_deny_path_strings(workspace, &exact);
    let has_globs = !globs.is_empty();
    if has_globs {
        tracing::warn!(
            count = globs.len(),
            "sandbox deny globs are enforced best-effort on Linux (expanded at launch); \
             files matching them that are created later are NOT covered"
        );
        match deny::expand_deny_globs(workspace, &globs, deny::DENY_GLOB_CAPS) {
            Ok(paths) => deny_read.extend(paths),
            Err(reason) => {
                tracing::error!(%reason, "sandbox deny-glob expansion failed; refusing to start");
                eprintln!("error: sandbox deny glob could not be enforced on Linux: {reason}");
                return None;
            }
        }
    }
    Some(BwrapDenyPlan {
        deny_write_optional,
        hook_plan,
        deny_read,
        runtime_socket_denies,
        requires_read_deny,
    })
}
/// Without kernel enforcement there is no read-deny; the devbox `/data` write-deny and the hook write-deny plan still apply.
#[cfg(all(not(feature = "enforce"), target_os = "linux"))]
fn bwrap_deny_plan(profile: &ProfileName, workspace: &Path) -> Option<BwrapDenyPlan> {
    let deny_write_optional: Vec<String> = if requires_data_write_deny(profile, workspace) {
        vec!["/data".to_string()]
    } else {
        Vec::new()
    };
    let hook_plan = if requires_hook_write_deny(profile, workspace) {
        match hook_write_deny::prepare_hook_write_deny(profile) {
            Ok(hook_write_deny::HookWriteDenyPrepare::NotRequired) => None,
            Ok(hook_write_deny::HookWriteDenyPrepare::Plan(plan)) => Some(plan),
            Err(e) => {
                eprintln!("error: hook write-deny plan failed: {e}");
                return None;
            }
        }
    } else {
        None
    };
    Some(BwrapDenyPlan {
        deny_write_optional,
        hook_plan,
        deny_read: Vec::new(),
        runtime_socket_denies: Vec::new(),
        requires_read_deny: false,
    })
}
/// Build the bwrap re-exec command a profile needs on Linux.
/// Returns `None` when no re-exec is needed (already inside bwrap, nothing to deny) or the deny plan could not be built.
/// Plan failures print their cause.
#[cfg(target_os = "linux")]
pub fn bwrap_reexec_for_profile(
    profile: &ProfileName,
    workspace: &Path,
) -> Option<std::process::Command> {
    if is_inside_bwrap() {
        return None;
    }
    let BwrapDenyPlan {
        deny_write_optional,
        hook_plan,
        deny_read,
        runtime_socket_denies,
        requires_read_deny,
    } = bwrap_deny_plan(profile, workspace)?;
    if deny_write_optional.is_empty()
        && hook_plan.is_none()
        && deny_read.is_empty()
        && !requires_read_deny
    {
        return None;
    }
    let write_opt: Vec<&str> = deny_write_optional.iter().map(String::as_str).collect();
    let read_refs: Vec<&str> = deny_read.iter().map(String::as_str).collect();
    bwrap_reexec_command_ex(
        &write_opt,
        hook_plan.as_ref(),
        &read_refs,
        &runtime_socket_denies,
    )
}
