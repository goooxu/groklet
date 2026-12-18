//! Disabled managed-policy refusal stub.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManagedPolicyRefusal {
    Compromised,
    Busy,
    LockUnavailable { home: std::path::PathBuf },
}

impl std::fmt::Display for ManagedPolicyRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "managed policy unavailable: {self:?}")
    }
}

impl std::error::Error for ManagedPolicyRefusal {}
