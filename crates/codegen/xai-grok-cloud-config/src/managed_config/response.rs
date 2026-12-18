//! Disabled managed-config error types.

#[derive(Debug, thiserror::Error)]
pub enum ManagedConfigError {
    #[error("Managed configuration is disabled in this lightweight build.")]
    Disabled,
    #[error("Network error: {0}")]
    Network(String),
    #[error("Signature rejected")]
    SignatureRejected,
}
