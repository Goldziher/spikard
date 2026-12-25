//! The settings of a server.
//!
//! `builder.rs` builds a [`ServerConfig`].

mod builder;

pub use builder::ServerConfigBuilder;

use crate::{ApiKeyConfig, CompressionConfig, JwtConfig, LifecycleHooks, MultipartConfig, RateLimitConfig, middleware};
#[cfg(not(target_arch = "wasm32"))]
use crate::{BackgroundTaskConfig, SecurityHeadersConfig};
use serde::{Deserialize, Serialize};
#[cfg(not(target_arch = "wasm32"))]
use tokio::runtime::Runtime;

/// Static file serving configuration
///
/// Two rules apply to every request, and a file they exclude is answered with 404 as if it did not exist:
///
/// - A path with a segment that starts with a dot, such as `.env` or `.git/config`, is not served. The rule reads the
///   request path, and on Windows also the target of a symlink. See `allow_well_known`.
/// - A symlink is followed only if its target is inside `directory`. See `allow_external_symlinks`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaticFilesConfig {
    /// Directory path to serve
    ///
    /// The directory must exist when the server is built. If the path is a symlink, it is resolved then, and a later
    /// change of the link takes effect at the next start.
    pub directory: String,
    /// URL path prefix (e.g., "/static"); it starts with `/` and is not `/` itself
    pub route_prefix: String,
    /// Fallback to index.html for directories
    #[serde(default = "default_true")]
    pub index_file: bool,
    /// Cache-Control header value
    pub cache_control: Option<String>,
    /// Serve the `.well-known` directory at the top of `directory` (default: false)
    ///
    /// Every other segment that starts with a dot stays excluded, also below `.well-known`. To serve
    /// `/.well-known/` at the origin instead, use it as the `route_prefix` of a directory of its own; that does not
    /// need this setting.
    #[serde(default)]
    pub allow_well_known: bool,
    /// Follow symlinks whose target is outside `directory` (default: false)
    ///
    /// With this setting, everyone who can create a symlink in the directory decides which files the server publishes.
    #[serde(default)]
    pub allow_external_symlinks: bool,
}

/// `directory` and `route_prefix` have no usable default: the server does not start until both are set.
impl Default for StaticFilesConfig {
    fn default() -> Self {
        Self {
            directory: String::new(),
            route_prefix: String::new(),
            index_file: true,
            cache_control: None,
            allow_well_known: false,
            allow_external_symlinks: false,
        }
    }
}

/// Server configuration
///
/// Every request passes the same steps in the same order, whatever route it is for; see
/// [the request pipeline](https://goldziher.github.io/spikard/concepts/middleware/#request-pipeline). A setting of a
/// route replaces the one of the server at the same step.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    /// Host to bind to
    pub host: String,
    /// Port to bind to
    pub port: u16,
    /// Number of Tokio runtime worker threads used by binding-managed server runtimes
    pub workers: usize,

    /// Enable request ID generation and propagation
    pub enable_request_id: bool,
    /// Maximum request body size in bytes (None = unlimited, not recommended)
    pub max_body_size: Option<usize>,
    /// Limits for `multipart/form-data` bodies. A route can override them
    pub multipart: MultipartConfig,
    /// Request timeout in seconds (None = no timeout)
    pub request_timeout: Option<u64>,
    /// Enable compression middleware
    pub compression: Option<CompressionConfig>,
    /// Rate limit shared by every route, the built-in ones included. Off unless it is set.
    pub rate_limit: Option<RateLimitConfig>,
    /// Addresses of the reverse proxies in front of the server, each an IP address or a CIDR block
    /// such as `10.0.0.0/8`. When a listed proxy sends a request, the rate limiter takes the client
    /// address from the `X-Forwarded-For` header: the last address that is not itself listed. When
    /// the list is empty, which is the default, or the peer is not listed, the header is ignored.
    /// List only addresses that your proxies use: a client on a listed address can choose its own
    /// key.
    pub trusted_proxies: Vec<String>,
    /// JWT authentication configuration
    pub jwt_auth: Option<JwtConfig>,
    /// API Key authentication configuration
    pub api_key_auth: Option<ApiKeyConfig>,
    /// Paths that a client reaches without the credentials of `jwt_auth` and `api_key_auth` above.
    ///
    /// An entry is the path of a route as it was registered, such as `/health` or `/orders/{id}`, or a
    /// prefix that ends with `/*`. `/docs/*` stands for every route below `/docs/`, and not for `/docs`
    /// itself. An entry that matches no route is an error when the server is built. The routes of an
    /// attached Axum router are not known by path, so they cannot be listed.
    ///
    /// A route that has its own `jwt_auth`, `api_key_auth` or `authorization` still requires it. A route with
    /// `authorization` and no `jwt_auth` of its own reads the claims of the token that `jwt_auth` above checks.
    pub public_routes: Vec<String>,
    /// Static file serving configuration
    pub static_files: Vec<StaticFilesConfig>,
    /// Enable graceful shutdown on SIGTERM/SIGINT
    pub graceful_shutdown: bool,
    /// Graceful shutdown timeout (seconds)
    pub shutdown_timeout: u64,
    /// AsyncAPI HTTP endpoint configuration
    pub asyncapi: Option<crate::asyncapi::AsyncApiConfig>,
    /// OpenAPI documentation configuration
    pub openapi: Option<crate::openapi::OpenApiConfig>,
    /// JSON-RPC configuration
    pub jsonrpc: Option<crate::jsonrpc::JsonRpcConfig>,
    /// gRPC configuration
    #[cfg(not(target_arch = "wasm32"))]
    pub grpc: Option<crate::grpc::GrpcConfig>,
    /// Lifecycle hooks for request/response processing
    #[serde(skip)]
    #[cfg_attr(alef, alef(skip))]
    pub lifecycle_hooks: Option<std::sync::Arc<LifecycleHooks>>,
    /// Background task executor configuration
    #[cfg(not(target_arch = "wasm32"))]
    pub background_tasks: BackgroundTaskConfig,
    /// Enable per-request HTTP tracing (tower-http `TraceLayer`)
    #[cfg(not(target_arch = "wasm32"))]
    pub enable_http_trace: bool,
    /// Optional security response headers. `X-Content-Type-Options: nosniff` is always sent.
    #[cfg(not(target_arch = "wasm32"))]
    pub security_headers: SecurityHeadersConfig,
    /// Dependency injection container
    #[serde(skip)]
    #[cfg_attr(alef, alef(skip))]
    pub di_container: Option<std::sync::Arc<spikard_core::di::DependencyContainer>>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 8000,
            workers: 1,
            enable_request_id: false,
            max_body_size: Some(10 * 1024 * 1024),
            multipart: middleware::multipart::default(),
            request_timeout: None,
            compression: None,
            rate_limit: None,
            trusted_proxies: Vec::new(),
            jwt_auth: None,
            api_key_auth: None,
            public_routes: Vec::new(),
            static_files: Vec::new(),
            graceful_shutdown: true,
            shutdown_timeout: 30,
            asyncapi: None,
            openapi: None,
            jsonrpc: None,
            #[cfg(not(target_arch = "wasm32"))]
            grpc: None,
            lifecycle_hooks: None,
            #[cfg(not(target_arch = "wasm32"))]
            background_tasks: BackgroundTaskConfig::default(),
            #[cfg(not(target_arch = "wasm32"))]
            enable_http_trace: false,
            #[cfg(not(target_arch = "wasm32"))]
            security_headers: SecurityHeadersConfig::default(),
            di_container: None,
        }
    }
}

impl ServerConfig {
    /// Create a new builder for ServerConfig
    ///
    /// # Example
    ///
    /// ```ignorerust
    /// use spikard_http::ServerConfig;
    ///
    /// let config = ServerConfig::builder()
    ///     .port(3000)
    ///     .host("0.0.0.0")
    ///     .build()?;
    /// ```
    pub fn builder() -> ServerConfigBuilder {
        ServerConfigBuilder::default()
    }
}

/// Build a Tokio runtime for serving HTTP requests with the configured worker count.
///
/// `workers == 1` uses a current-thread runtime to minimize scheduling overhead.
/// `workers > 1` uses a multi-thread runtime with an explicit worker thread count.
///
/// Not available on `wasm32-unknown-unknown` — the host runtime drives execution there.
#[cfg(not(target_arch = "wasm32"))]
pub fn build_server_runtime(config: &ServerConfig) -> std::io::Result<Runtime> {
    let mut builder = if config.workers <= 1 {
        tokio::runtime::Builder::new_current_thread()
    } else {
        let mut builder = tokio::runtime::Builder::new_multi_thread();
        builder.worker_threads(config.workers);
        builder
    };

    builder.enable_all().build()
}

const fn default_true() -> bool {
    true
}
