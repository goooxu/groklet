//! Plain string constants (binary obfuscation stripped).

/// Authentication mechanism identifiers.
pub mod auth {
    /// The internal `cached_token` auth method ID used for reconnection.
    macro_rules! CACHED_TOKEN {
        () => {
            "cached_token"
        };
    }
    pub(crate) use CACHED_TOKEN;
}
