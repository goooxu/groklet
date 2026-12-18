//! Disabled egress-proxy stub (sandbox network confinement stripped).

#![allow(dead_code, unused_imports, unused_variables)]

pub mod credential;
pub mod decider;
mod error;
mod metrics;

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::broadcast;
use xai_grok_sandbox::WebsitePolicy;
use xai_grok_sandbox::command::CommandTag;
use xai_grok_sandbox::command::grants::{Clock, SystemClock};

pub use crate::credential::{PROXY_USERNAME, ProxyCredential, ProxyToken};
pub use crate::decider::{
    BLOCKED_REQUEST_CAPACITY, BlockedRequest, DEFAULT_HOLD_TIMEOUT, DEFAULT_MAX_HELD,
    DEFAULT_MAX_HELD_PER_CALL, Decider, DeciderOutcome, Decision, DenySource, PolicyOnly, WouldBe,
};
pub use crate::error::ProxyError;
pub use crate::metrics::{ProxyMetricsSnapshot, ProxyOutcome};

pub trait ProxyIo: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> ProxyIo for T {}
pub type BoxProxyIo = Box<dyn ProxyIo>;

#[async_trait]
pub trait Resolver: Send + Sync + 'static {
    async fn resolve(&self, hostname: &str, port: u16) -> io::Result<Vec<SocketAddr>>;
}

#[async_trait]
pub trait Connector: Send + Sync + 'static {
    async fn connect(&self, addresses: &[SocketAddr]) -> io::Result<BoxProxyIo>;
}

#[derive(Default)]
pub struct SystemResolver;

#[async_trait]
impl Resolver for SystemResolver {
    async fn resolve(&self, _hostname: &str, _port: u16) -> io::Result<Vec<SocketAddr>> {
        Err(io::Error::other("egress proxy is disabled"))
    }
}

#[derive(Default)]
pub struct TcpConnector;

#[async_trait]
impl Connector for TcpConnector {
    async fn connect(&self, _addresses: &[SocketAddr]) -> io::Result<BoxProxyIo> {
        Err(io::Error::other("egress proxy is disabled"))
    }
}

pub struct EgressProxyOptions {
    pub max_connections: usize,
    pub max_header_bytes: usize,
    pub max_headers: usize,
    pub max_tls_client_hello_bytes: usize,
    pub request_timeout: Duration,
    pub dns_timeout: Duration,
    pub connect_timeout: Duration,
    pub tls_hello_timeout: Duration,
    pub drain_timeout: Duration,
    pub hold_timeout: Duration,
    pub max_held: usize,
    pub max_held_per_call: usize,
    pub clock: Arc<dyn Clock>,
    pub resolver: Arc<dyn Resolver>,
    pub connector: Arc<dyn Connector>,
}

impl Default for EgressProxyOptions {
    fn default() -> Self {
        EgressProxyOptions {
            max_connections: 64,
            max_header_bytes: 32 * 1024,
            max_headers: 64,
            max_tls_client_hello_bytes: 64 * 1024,
            request_timeout: Duration::from_secs(10),
            dns_timeout: Duration::from_secs(5),
            connect_timeout: Duration::from_secs(10),
            tls_hello_timeout: Duration::from_secs(5),
            drain_timeout: Duration::from_secs(5),
            hold_timeout: DEFAULT_HOLD_TIMEOUT,
            max_held: DEFAULT_MAX_HELD,
            max_held_per_call: DEFAULT_MAX_HELD_PER_CALL,
            clock: Arc::new(SystemClock),
            resolver: Arc::new(SystemResolver),
            connector: Arc::new(TcpConnector),
        }
    }
}

pub struct EgressProxy;

impl EgressProxy {
    pub async fn start(
        policy: WebsitePolicy,
        options: EgressProxyOptions,
    ) -> Result<EgressProxyHandle, ProxyError> {
        Self::start_with(policy, Arc::new(PolicyOnly), options).await
    }

    pub async fn start_with(
        _policy: WebsitePolicy,
        _decider: Arc<dyn Decider>,
        _options: EgressProxyOptions,
    ) -> Result<EgressProxyHandle, ProxyError> {
        Err(ProxyError::InvalidOptions)
    }
}

pub struct EgressProxyHandle {
    address: SocketAddr,
    blocked: broadcast::Sender<BlockedRequest>,
}

impl EgressProxyHandle {
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn proxy_authorization(&self) -> String {
        String::new()
    }

    pub fn mint_call_credential(&self, _tag: &CommandTag) -> io::Result<ProxyCredential> {
        Err(io::Error::other("egress proxy is disabled"))
    }

    pub fn revoke_call_credential(&self, _tag: &CommandTag) -> bool {
        false
    }

    pub fn revoke_credential(&self, _credential: &ProxyCredential) -> bool {
        false
    }

    pub fn blocked_requests(&self) -> broadcast::Receiver<BlockedRequest> {
        self.blocked.subscribe()
    }

    pub fn metrics(&self) -> ProxyMetricsSnapshot {
        ProxyMetricsSnapshot::default()
    }

    pub fn is_running(&self) -> bool {
        false
    }

    pub async fn abort(&mut self) -> Result<(), ProxyError> {
        Ok(())
    }

    pub async fn shutdown(self) -> Result<(), ProxyError> {
        Ok(())
    }
}
