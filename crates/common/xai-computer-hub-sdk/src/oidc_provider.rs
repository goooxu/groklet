//! Disabled remote Hub OIDC auth provider stub (pure local agent build).

#![allow(dead_code, unused_imports, unused_variables)]

use std::sync::Arc;
use chrono::{DateTime, Utc};

use crate::auth::{AuthCredential, AuthIdentity, AuthProvider, PrincipalKey};

#[derive(Debug, Clone)]
pub struct RefreshEvent {
    pub access_token: String,
    pub new_refresh_token: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
}

pub type OnRefreshCallback = Arc<dyn Fn(&RefreshEvent) + Send + Sync + 'static>;

#[derive(Debug)]
pub struct OidcAuthProviderBuilder {
    access_token: String,
}

impl OidcAuthProviderBuilder {
    pub fn new(
        access_token: impl Into<String>,
        _refresh_token: impl Into<String>,
        _issuer: impl Into<String>,
        _client_id: impl Into<String>,
    ) -> Self {
        Self {
            access_token: access_token.into(),
        }
    }

    pub fn user_id(self, _user_id: impl Into<String>) -> Self { self }
    pub fn principal_type(self, _principal_type: impl Into<String>) -> Self { self }
    pub fn principal_id(self, _principal_id: impl Into<String>) -> Self { self }
    pub fn expires_at(self, _expires_at: DateTime<Utc>) -> Self { self }
    pub fn identity(self, _identity: AuthIdentity) -> Self { self }
    pub fn on_refresh(self, _cb: OnRefreshCallback) -> Self { self }
    pub fn http_client(self, _client: reqwest::Client) -> Self { self }

    pub fn build(self) -> OidcAuthProvider {
        OidcAuthProvider {
            access_token: self.access_token,
        }
    }
}

#[derive(Debug)]
pub struct OidcAuthProvider {
    access_token: String,
}

impl AuthProvider for OidcAuthProvider {
    fn current(&self) -> AuthCredential {
        AuthCredential::Bearer {
            token: self.access_token.clone(),
        }
    }

    fn principal_key(&self) -> PrincipalKey {
        PrincipalKey::opaque("local")
    }
}
