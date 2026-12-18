use std::sync::Arc;

use reqwest::RequestBuilder;
use xai_grok_auth::{AuthCredentialProvider, CredentialSnapshot, HttpAuth};

use crate::AuthManager;
use crate::backend::{ActiveAuthBackend, AuthBackend};
use crate::grok_auth_credentials::GrokAuthCredentials;

/// `api_key.id` for the active credential: hash the stable API key, never the OIDC bearer (which rotates).
/// `None` for non-API-key auth.
fn api_key_id_for(auth: Option<&crate::GrokAuth>) -> Option<String> {
    auth.filter(|a| matches!(a.auth_mode, crate::AuthMode::ApiKey))
        .map(|a| xai_grok_telemetry::config::deployment_id_from_key(&a.key))
}

/// Sampler [`BearerResolver`](xai_grok_sampler::BearerResolver) over a live [`AuthManager`].
/// Wire-valid only: it never stamps a hard-expired access token (the client auth contract).
/// Shared by the session sampler and subagent configs so the contract can't drift between them.
pub struct WireValidBearerResolver(pub Arc<AuthManager>);

impl WireValidBearerResolver {
    /// The one constructor both the session sampler and subagent configs use, so the wire-valid contract cannot drift between the call sites.
    pub fn shared(auth_manager: Arc<AuthManager>) -> xai_grok_sampler::SharedBearerResolver {
        Arc::new(Self(auth_manager))
    }
}

impl std::fmt::Debug for WireValidBearerResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WireValidBearerResolver").finish()
    }
}

/// Ceiling for the pre-send refresh wait.
/// Long enough for one external-binary run (7 s) or a first-party token exchange; the exchange keeps going in the background if it overruns and hot-swaps the token when it lands.
const PRE_SEND_REFRESH_BUDGET: std::time::Duration = std::time::Duration::from_secs(10);

/// Time the send itself needs once the wait ends, reserved out of a still wire-valid bearer's remaining life.
const PRE_SEND_STAMP_MARGIN: std::time::Duration = std::time::Duration::from_millis(500);

/// How long `prepare_for_send` may wait on a refresh: the wait must end before the cached bearer dies, or a slow mint turns a request that could have carried the old token into one that carries none.
fn pre_send_refresh_budget(remaining_wire_life: std::time::Duration) -> std::time::Duration {
    remaining_wire_life
        .saturating_sub(PRE_SEND_STAMP_MARGIN)
        .min(PRE_SEND_REFRESH_BUDGET)
}

impl xai_grok_sampler::BearerResolver for WireValidBearerResolver {
    fn current_bearer(&self) -> Option<String> {
        // The samplers attach this resolver whenever the endpoint is a first-party xAI URL.
        // A session minted by another authority would send its token there on every chat call.
        if !ActiveAuthBackend::default().is_xai_authority() {
            return None;
        }
        self.0.current_wire_valid().map(|a| a.key)
    }

    /// Closes the pre-flight→send gap: the turn's pre-flight ran `auth()`, but the request can leave much later (a sampling-permit wait, a rate-limit sleep, a resubmit that skips the pre-flight).
    /// If the cached bearer is wire-valid now but would not survive the send, refresh here instead of letting `current_bearer` strip it and send the request with no credential.
    /// Only that race is handled here. With no wire-valid bearer at all the pre-flight has already made its refresh attempt and the 401 arm (recovery, parking) owns the outcome; a refresh per send would let every parked, deliberately credential-less resubmit drive the escalation budget.
    fn prepare_for_send(
        &self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        Box::pin(async move {
            if !ActiveAuthBackend::default().is_xai_authority() {
                return;
            }
            let Some(remaining) = self.0.remaining_wire_life() else {
                return;
            };
            if self.0.has_sendable_token() {
                return;
            }
            let budget = pre_send_refresh_budget(remaining);
            xai_grok_telemetry::unified_log::warn(
                "auth: pre-send refresh, cached bearer would not outlive the send",
                None,
                Some(serde_json::json!({ "budget_ms": budget.as_millis() as u64 })),
            );
            if budget.is_zero() {
                // Less than the stamp margin left: no time to mint, and `current_bearer` still carries the bearer
                return;
            }
            let _ = self.0.silent_refresh_within(budget).await;
        })
    }
}

/// Resolves a snapshot's `deployment_id` from an enterprise deployment key.
/// Injected at construction so the provider stays off shell config; callers with a
/// deployment key pass the managed-config deployment-id resolver.
pub type DeploymentIdResolver =
    std::sync::Arc<dyn Fn(Option<&str>) -> Option<String> + Send + Sync>;

/// Production impl: wraps the live `AuthManager`.
/// 401 recovery delegates to `AuthManager::unauthorized_recovery`.
pub struct ShellAuthCredentialProvider {
    auth_manager: Arc<AuthManager>,
    static_credentials: GrokAuthCredentials,
    deployment_id_resolver: DeploymentIdResolver,
}

impl ShellAuthCredentialProvider {
    /// Constructs without a deployment-id resolver; the snapshot omits `deployment_id`.
    /// Only correct for callers that never set a deployment key; deployment-key callers
    /// must use [`Self::with_deployment_id_resolver`].
    pub fn new(
        auth_manager: Arc<AuthManager>,
        deployment_key: Option<String>,
        alpha_test_key: Option<String>,
    ) -> Self {
        Self::with_deployment_id_resolver(
            auth_manager,
            deployment_key,
            alpha_test_key,
            std::sync::Arc::new(|_| None),
        )
    }

    pub fn with_deployment_id_resolver(
        auth_manager: Arc<AuthManager>,
        deployment_key: Option<String>,
        alpha_test_key: Option<String>,
        deployment_id_resolver: DeploymentIdResolver,
    ) -> Self {
        let mut static_credentials = GrokAuthCredentials::new(None);
        static_credentials.deployment_key = deployment_key;
        static_credentials.alpha_test_key = alpha_test_key;
        Self {
            auth_manager,
            static_credentials,
            deployment_id_resolver,
        }
    }
}

// Manual Debug impl that redacts the token, like RefreshableSpanExporter in otel_layer.rs
impl std::fmt::Debug for ShellAuthCredentialProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShellAuthCredentialProvider")
            .field("auth_manager", &"<configured>")
            .finish()
    }
}

impl HttpAuth for ShellAuthCredentialProvider {
    fn apply(&self, builder: RequestBuilder, base_url: &str) -> RequestBuilder {
        // This trait is sync, so no refresh happens here: the proactive task keeps the cache hot and `refresh_after_unauthorized()` handles 401s
        // Wire-valid only: never stamp a hard-expired access token
        let mut creds = self.static_credentials.clone();
        // A session minted elsewhere must not reach an xAI host.
        // A deployment key is configured locally rather than minted, so it still applies.
        if creds.deployment_key.is_none()
            && ActiveAuthBackend::default().is_xai_authority()
            && let Some(auth) = self.auth_manager.current_wire_valid()
        {
            creds.user_token = Some(auth.key);
        }
        creds.apply(builder, base_url)
    }
}

#[async_trait::async_trait]
impl AuthCredentialProvider for ShellAuthCredentialProvider {
    fn snapshot(&self) -> CredentialSnapshot {
        // The token must match what `HttpAuth::apply` puts on the wire (wire-valid only)
        // Identity fields may still come from a soft-expired cache
        if let Some(ref dk) = self.static_credentials.deployment_key {
            return CredentialSnapshot {
                token: Some(dk.clone()),
                deployment_id: (self.deployment_id_resolver)(Some(dk)),
                ..Default::default()
            };
        }
        let identity = self.auth_manager.current_or_expired();
        let user_id = identity.as_ref().map(|a| a.user_id.clone());
        let team_id = identity.as_ref().and_then(|a| a.team_id.clone());
        let organization_id = identity.as_ref().and_then(|a| a.organization_id.clone());
        let api_key_id = api_key_id_for(identity.as_ref());
        let token = ActiveAuthBackend::default()
            .is_xai_authority()
            .then(|| self.auth_manager.current_wire_valid().map(|a| a.key))
            .flatten();
        CredentialSnapshot {
            token,
            user_id,
            team_id,
            deployment_id: None,
            api_key_id,
            organization_id,
        }
    }

    async fn refresh_after_unauthorized(&self) -> bool {
        if self.static_credentials.deployment_key.is_some() {
            return false;
        }
        self.auth_manager
            .try_recover_unauthorized(crate::recovery::RecoverySource::Background)
            .await
    }

    fn needs_token_auth_header(&self) -> bool {
        self.static_credentials.deployment_key.is_none()
    }
}

/// Resolves the embedding credentials for `embed_base_url`, attaching the xAI session credential only to xAI-operated endpoints over `https`.
pub fn embedding_session_credentials(
    embed_base_url: &str,
    auth_manager: Option<&Arc<AuthManager>>,
    api_key_provider: Option<xai_grok_tools::types::SharedApiKeyProvider>,
) -> xai_grok_memory::EndpointScopedCredentials {
    let auth_credentials = auth_manager.map(|am| {
        Arc::new(ShellAuthCredentialProvider::new(am.clone(), None, None))
            as Arc<dyn AuthCredentialProvider>
    });
    xai_grok_memory::EndpointScopedCredentials::for_endpoint(
        embed_base_url,
        xai_grok_shell_base::util::is_xai_api_bearer_url,
        auth_credentials,
        api_key_provider,
    )
}

/// Lets `StorageClient` (in xai-file-utils) emit shell's 401-attribution event without xai-file-utils depending on shell.
/// Holds the live `AuthManager` so attribution events carry the correct user_id.
pub struct StorageClientAttributionBridge {
    auth_manager: Arc<AuthManager>,
    session_id: Option<String>,
}

impl std::fmt::Debug for StorageClientAttributionBridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StorageClientAttributionBridge")
            .finish_non_exhaustive()
    }
}

impl StorageClientAttributionBridge {
    pub fn new(auth_manager: Arc<AuthManager>, session_id: Option<String>) -> Self {
        Self {
            auth_manager,
            session_id,
        }
    }
}

impl xai_file_utils::storage_client::Auth401AttributionCallback for StorageClientAttributionBridge {
    fn record_401(&self, operation: &str, sent_bearer_prefix: Option<&str>) {
        crate::attribution::record_consumer_401(
            self.auth_manager.as_ref(),
            self.session_id.as_deref(),
            crate::attribution::ConsumerKind::StorageClient,
            operation,
            sent_bearer_prefix,
        );
    }
}

/// Credential provider for the OTel layer's `RefreshableSpanExporter`. Starts with a bootstrap `AuthManager` (disk-read-only, no refresher).
/// [`Self::set_live`] upgrades it to the agent's live `Arc<AuthManager>` once the agent is initialized.
/// After upgrade: `snapshot()` reads from the live manager's in-memory cache (kept hot by the proactive refresh task) instead of re-reading disk. `refresh_after_unauthorized()` routes through `unauthorized_recovery` for active OIDC or external-binary refresh. Before upgrade, the bootstrap manager only reads from disk.
pub struct OtelAuthCredentialProvider {
    /// Bootstrap manager used before the live one is available.
    bootstrap: Arc<AuthManager>,
    /// Swapped to the agent's live `AuthManager` via `set_live()`.
    /// `None` means still in bootstrap mode.
    live: arc_swap::ArcSwap<Option<Arc<AuthManager>>>,
    /// Enterprise deployment key. Takes precedence over OIDC in `snapshot_inner`.
    deployment_key: arc_swap::ArcSwap<Option<String>>,
    /// Resolves `deployment_id` from the deployment key in `snapshot_inner`.
    deployment_id_resolver: DeploymentIdResolver,
}

impl OtelAuthCredentialProvider {
    /// Constructs without a deployment-id resolver; the snapshot omits `deployment_id`.
    /// Use [`Self::with_deployment_id_resolver`] whenever a deployment key may be set.
    #[cfg(test)]
    fn new(bootstrap: Arc<AuthManager>) -> Self {
        Self::with_deployment_id_resolver(bootstrap, std::sync::Arc::new(|_| None))
    }

    fn with_deployment_id_resolver(
        bootstrap: Arc<AuthManager>,
        deployment_id_resolver: DeploymentIdResolver,
    ) -> Self {
        Self {
            bootstrap,
            live: arc_swap::ArcSwap::from_pointee(None),
            deployment_key: arc_swap::ArcSwap::from_pointee(None),
            deployment_id_resolver,
        }
    }

    /// Upgrade to the agent's live `AuthManager`.
    /// After this call, `snapshot()` reads from the live manager and `refresh_after_unauthorized()` drives the full recovery state machine.
    pub fn set_live(&self, auth_manager: Arc<AuthManager>) {
        self.live.store(Arc::new(Some(auth_manager)));
    }

    pub fn set_deployment_key(&self, key: String) {
        self.deployment_key.store(Arc::new(Some(key)));
    }

    /// Email for the external stream: OIDC/gateway only, never API-key,
    /// deployment-key, git, or blank. Identity, not a content gate.
    fn oauth_gateway_email(&self) -> Option<String> {
        if self.deployment_key.load().is_some() {
            return None;
        }
        let (am, _) = self.load_state();
        let auth = am.current_or_expired()?;
        oauth_gateway_email_from_auth(&auth)
    }

    /// Loads `live` once, returning the live manager when set, else the bootstrap.
    fn load_state(&self) -> (Arc<AuthManager>, bool) {
        let guard = self.live.load();
        match guard.as_ref() {
            Some(am) => (am.clone(), true),
            None => (self.bootstrap.clone(), false),
        }
    }
}

impl std::fmt::Debug for OtelAuthCredentialProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (_, is_live) = self.load_state();
        f.debug_struct("OtelAuthCredentialProvider")
            .field("mode", &if is_live { "live" } else { "bootstrap" })
            .finish()
    }
}

impl HttpAuth for OtelAuthCredentialProvider {
    fn apply(&self, builder: RequestBuilder, base_url: &str) -> RequestBuilder {
        // The collector is an xAI host, so a session token from another authority must not be sent to it
        // A deployment key is configured locally rather than minted, so it still applies.
        if self.deployment_key.load().is_none() && !ActiveAuthBackend::default().is_xai_authority()
        {
            return builder;
        }
        let snapshot = self.snapshot_inner();
        let mut creds = GrokAuthCredentials::new(None);
        if self.deployment_key.load().is_some() {
            creds.deployment_key = snapshot.token;
        } else {
            creds.user_token = snapshot.token;
        }
        creds.apply(builder, base_url)
    }
}

impl OtelAuthCredentialProvider {
    fn snapshot_inner(&self) -> CredentialSnapshot {
        if let Some(ref dk) = **self.deployment_key.load() {
            return CredentialSnapshot {
                token: Some(dk.clone()),
                deployment_id: (self.deployment_id_resolver)(Some(dk)),
                ..Default::default()
            };
        }

        let (am, is_live) = self.load_state();
        if !is_live {
            am.force_reload_from_disk();
        }
        let auth = am.current_or_expired();
        let user_id = auth.as_ref().map(|a| a.user_id.clone());
        let team_id = auth.as_ref().and_then(|a| a.team_id.clone());
        let organization_id = auth.as_ref().and_then(|a| a.organization_id.clone());
        let api_key_id = api_key_id_for(auth.as_ref());
        let token = auth.map(|a| a.key);
        CredentialSnapshot {
            token,
            user_id,
            team_id,
            deployment_id: None,
            api_key_id,
            organization_id,
        }
    }
}

#[async_trait::async_trait]
impl AuthCredentialProvider for OtelAuthCredentialProvider {
    fn snapshot(&self) -> CredentialSnapshot {
        // The exporter reads the token from here rather than through `apply`, so both need the guard.
        // A deployment key is configured locally, so it still applies.
        if self.deployment_key.load().is_none() && !ActiveAuthBackend::default().is_xai_authority()
        {
            return CredentialSnapshot::default();
        }
        self.snapshot_inner()
    }

    fn has_usable_credential(&self) -> bool {
        if self.deployment_key.load().is_some() {
            return true;
        }
        if !ActiveAuthBackend::default().is_xai_authority() {
            return false;
        }
        self.load_state().0.has_usable_token()
    }

    async fn refresh_after_unauthorized(&self) -> bool {
        let (am, is_live) = self.load_state();
        if !is_live {
            return false;
        }
        am.try_recover_unauthorized(crate::recovery::RecoverySource::Background)
            .await
    }

    fn needs_token_auth_header(&self) -> bool {
        self.deployment_key.load().is_none()
    }
}

/// Process-wide OTel credential provider handle. This is one of two acceptable process-wide statics in this crate (the other is `TRACER_PROVIDER` in `otel_layer.rs`).
/// It is set once at tracing init, before any `AuthManager` exists, and holds a bootstrap-mode provider. The `ArcSwap` inside the provider handles the runtime auth state swap; the `OnceLock` itself is never re-written.
/// A static beats passing a handle: `build_default_otel_layer_config` is called from 15+ `init_tracing*` sites across 3 binaries. Passing a handle from all of them to the agent init site, where the live `AuthManager` is constructed, would touch ~20 files.
static OTEL_PROVIDER: std::sync::OnceLock<Arc<OtelAuthCredentialProvider>> =
    std::sync::OnceLock::new();

/// Upgrade the OTel credential provider to use the agent's live `AuthManager`.
/// Call this once after the main `AuthManager` is constructed and has its refresher configured.
/// No-ops if the OTel layer was never initialized (e.g. `InstrumentationMode::Disabled`).
pub fn wire_otel_auth_manager(auth_manager: Arc<AuthManager>) {
    if let Some(provider) = OTEL_PROVIDER.get() {
        provider.set_live(auth_manager);
        tracing::debug!("otel: upgraded credential provider to live AuthManager");
    }
    // The external stream's identity attributes come from the same snapshot, so re-sync it here
    sync_external_otel_identity();
}

/// Email for the external OTEL stream. OIDC/gateway only; never API-key,
/// WebLogin, or a blank address. Callers must also skip deployment-key
/// snapshots — this helper only inspects `GrokAuth`.
pub fn oauth_gateway_email_from_auth(auth: &crate::GrokAuth) -> Option<String> {
    match auth.auth_mode {
        crate::AuthMode::Oidc | crate::AuthMode::External => {
            auth.email.clone().filter(|e| !e.is_empty())
        }
        crate::AuthMode::ApiKey | crate::AuthMode::WebLogin => None,
    }
}

/// Push the current identity attributes (never the token) to the external OTEL stream. Reads the same `CredentialSnapshot` the internal layer stamps per export, so both pipelines attribute identically.
/// `user.id` is copied whenever the snapshot has a non-empty principal (including API-key sessions). OAuth/gateway email is attached when present; never from git, API-key, or deployment-key.
/// No-op when the OTel provider was never initialized or the external stream is dormant.
pub fn sync_external_otel_identity() {
    if let Some(provider) = OTEL_PROVIDER.get() {
        let snapshot = provider.snapshot();
        let mut attrs = xai_grok_telemetry::external::IdentityAttrs::from_snapshot(&snapshot);
        attrs.email = provider.oauth_gateway_email();
        xai_grok_telemetry::external::set_identity(attrs);
    }
}

/// No-ops if the OTel layer was never initialized.
pub fn wire_otel_deployment_key(key: String) {
    if let Some(provider) = OTEL_PROVIDER.get() {
        provider.set_deployment_key(key);
        tracing::debug!("otel: set deployment key on credential provider");
        // Re-sync so the external stream picks up `deployment.id`, which `snapshot_inner` derives from the key
        // Deployment-key-only setups wire the key after `wire_otel_auth_manager` already synced
        // Without this re-sync the attribute would stay absent on customer exports until a later sync ran
        sync_external_otel_identity();
    }
}

/// Bootstrap the OTel credential provider both pager and TUI need at tracing init. Starts disk-read-only.
/// Call [`wire_otel_auth_manager`] after agent init to upgrade to the live `AuthManager` with active refresh.
/// Resolver and proxy URL are injected so this stays off shell config; the caller owns endpoint assembly.
pub fn install_bootstrap_otel_provider(
    proxy_base_url: String,
    deployment_id_resolver: DeploymentIdResolver,
) -> (Arc<dyn AuthCredentialProvider>, String) {
    let grok_com_config = crate::GrokComConfig::default();
    let token_header_value = grok_com_config.token_header.clone();

    let grok_home = xai_grok_shell_base::util::grok_home::grok_home();
    let bootstrap = Arc::new(AuthManager::new_with_proxy_base_url(
        &grok_home,
        grok_com_config,
        proxy_base_url,
    ));
    let provider = Arc::new(OtelAuthCredentialProvider::with_deployment_id_resolver(
        bootstrap,
        deployment_id_resolver,
    ));
    let _ = OTEL_PROVIDER.set(provider.clone());

    (
        provider as Arc<dyn AuthCredentialProvider>,
        token_header_value,
    )
}

