//! The settings of a server.
//!
//! `builder.rs` builds a [`ServerConfig`], `resolve.rs` fills in the limits that it leaves out, and `validate.rs`
//! refuses what no server can use.

mod builder;
mod resolve;
mod validate;

pub use builder::ServerConfigBuilder;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use resolve::ServerLimits;

use crate::{ApiKeyConfig, CompressionConfig, JwtConfig, LifecycleHooks, MultipartConfig, RateLimitConfig, middleware};
#[cfg(not(target_arch = "wasm32"))]
use crate::{BackgroundTaskConfig, HealthConfig, SecurityHeadersConfig, SseConfig, WebSocketConfig};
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
#[serde(deny_unknown_fields)]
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

/// What the server does with a response that does not match the response schema of its route.
///
/// It applies to a complete JSON body with a 2xx status. A stream is not validated.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ResponseValidationMode {
    /// Responses are not validated
    #[default]
    Off,
    /// The response is sent and the mismatch is logged
    Log,
    /// The client receives a 500 problem and the mismatch is logged
    Enforce,
}

/// Server configuration
///
/// Every request passes the same steps in the same order, whatever route it is for; see
/// [the request pipeline](https://goldziher.github.io/spikard/concepts/middleware/#request-pipeline). A setting of a
/// route replaces the one of the server at the same step.
///
/// For a size, a timeout or `max_connections`, `None` stands for the documented default and `Some(0)` turns the limit
/// off.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "public settings: each switch is its own field"
)]
pub struct ServerConfig {
    /// Host to bind to
    pub host: String,
    /// Port to bind to
    pub port: u16,
    /// Number of Tokio runtime worker threads used by binding-managed server runtimes
    pub workers: usize,

    /// Enable request ID generation and propagation (default: false)
    ///
    /// When it is off, only the response to a failure of the server has an `x-request-id`, a new one that is also in the
    /// log.
    pub enable_request_id: bool,
    /// Maximum request body size in bytes (default: 1048576, 1 MiB). A larger body answers 413. 0 turns the limit off
    pub max_body_size: Option<usize>,
    /// Milliseconds a client has to send the head of a request (default: 10000). The connection is closed after that. 0
    /// turns the limit off
    ///
    /// It counts from the start of the connection, and after a response from the end of it, so it also ends an idle
    /// connection.
    pub header_read_timeout_ms: Option<u64>,
    /// Milliseconds from the request to the head of the response (default: 30000). A slower one answers 408. 0 turns the
    /// limit off
    ///
    /// It covers the arrival of the request body and does not cover the response body.
    pub response_headers_timeout_ms: Option<u64>,
    /// Milliseconds that a response stream, an SSE stream or a WebSocket connection may stay silent (default: 60000). It
    /// is closed after that. 0 turns the limit off
    ///
    /// Keep-alive comments, pings and pongs do not count as activity. A connection is also closed when its client takes
    /// no data of a response for that long. Over HTTP/2, only the stream of that response is.
    pub stream_idle_timeout_ms: Option<u64>,
    /// Maximum number of open connections (default: 20000). More connections wait until one is closed. 0 turns the
    /// limit off
    ///
    /// A WebSocket and an SSE connection count for as long as they are open.
    pub max_connections: Option<u32>,
    /// Limits for `multipart/form-data` bodies. A route can override them
    pub multipart: MultipartConfig,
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
    /// Milliseconds from the stop of the server to its end (default: 30000). Requests, streams and background tasks that
    /// are still running after that are aborted. 0 turns the limit off
    pub shutdown_timeout_ms: Option<u64>,
    /// Milliseconds for which the server still accepts connections after it was stopped (default: 1000 with `health`, and
    /// 0 without it)
    ///
    /// It gives a load balancer the time to notice, from the readiness endpoint if there is one. The time is part of
    /// `shutdown_timeout_ms`.
    pub stop_accept_window_ms: Option<u64>,
    /// Stop the server on SIGINT and SIGTERM (default: true). Turn it off when the application handles signals itself
    pub handle_signals: bool,
    /// `AsyncAPI` HTTP endpoint configuration
    pub asyncapi: Option<crate::asyncapi::AsyncApiConfig>,
    /// `OpenAPI` documentation configuration
    pub openapi: Option<crate::openapi::OpenApiConfig>,
    /// JSON-RPC configuration
    pub jsonrpc: Option<crate::jsonrpc::JsonRpcConfig>,
    /// MCP endpoint, which serves the routes with tool metadata as tools (default: none). It needs the cargo feature
    /// `mcp`. It is set in code: a serialized configuration cannot name it.
    #[serde(skip)]
    #[cfg_attr(alef, alef(skip))]
    pub mcp: Option<crate::mcp::McpConfig>,
    /// Lifecycle hooks for request/response processing
    #[serde(skip)]
    #[cfg_attr(alef, alef(skip))]
    pub lifecycle_hooks: Option<std::sync::Arc<LifecycleHooks>>,
    /// Background task executor configuration
    #[cfg(not(target_arch = "wasm32"))]
    pub background_tasks: BackgroundTaskConfig,
    /// Liveness and readiness endpoints (default: none)
    ///
    /// A client reaches them without credentials, as if `public_routes` listed their paths.
    #[cfg(not(target_arch = "wasm32"))]
    pub health: Option<HealthConfig>,
    /// Names of the request headers that the span of a request shows (default: `accept`, `content-length`,
    /// `content-type`, `host` and `user-agent`). An empty list shows none
    ///
    /// The names of `authorization`, `proxy-authorization`, `cookie`, `set-cookie` and of a header that carries an API key
    /// are errors.
    #[cfg(not(target_arch = "wasm32"))]
    pub recorded_headers: Vec<String>,
    /// Send the cause of a failure of the server to the client (default: false)
    ///
    /// The cause can hold file paths, queries or other internal data. The server logs a warning when this is on.
    pub expose_error_details: bool,
    /// Marks a configuration for local development (default: false); see `ServerConfig::development`
    ///
    /// The server logs a warning when this is on. The field changes no other setting.
    pub development: bool,
    /// What happens to a response that does not match the response schema of its route (default: `Off`)
    pub response_validation: ResponseValidationMode,
    /// Optional security response headers. `X-Content-Type-Options: nosniff` is always sent.
    #[cfg(not(target_arch = "wasm32"))]
    pub security_headers: SecurityHeadersConfig,
    /// Settings of the WebSocket routes. A route with settings of its own uses none of these.
    #[cfg(not(target_arch = "wasm32"))]
    pub websocket: WebSocketConfig,
    /// Settings of the routes that send server-sent events. A route with settings of its own uses none of these.
    #[cfg(not(target_arch = "wasm32"))]
    pub sse: SseConfig,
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
            max_body_size: Some(1024 * 1024),
            header_read_timeout_ms: Some(10_000),
            response_headers_timeout_ms: Some(30_000),
            stream_idle_timeout_ms: Some(60_000),
            max_connections: None,
            multipart: middleware::multipart::default(),
            compression: None,
            rate_limit: None,
            trusted_proxies: Vec::new(),
            jwt_auth: None,
            api_key_auth: None,
            public_routes: Vec::new(),
            static_files: Vec::new(),
            shutdown_timeout_ms: Some(30_000),
            stop_accept_window_ms: None,
            handle_signals: true,
            asyncapi: None,
            openapi: None,
            jsonrpc: None,
            mcp: None,
            lifecycle_hooks: None,
            #[cfg(not(target_arch = "wasm32"))]
            background_tasks: BackgroundTaskConfig::default(),
            #[cfg(not(target_arch = "wasm32"))]
            health: None,
            #[cfg(not(target_arch = "wasm32"))]
            recorded_headers: vec![
                "accept".to_string(),
                "content-length".to_string(),
                "content-type".to_string(),
                "host".to_string(),
                "user-agent".to_string(),
            ],
            expose_error_details: false,
            development: false,
            response_validation: ResponseValidationMode::Off,
            #[cfg(not(target_arch = "wasm32"))]
            security_headers: SecurityHeadersConfig::default(),
            #[cfg(not(target_arch = "wasm32"))]
            websocket: WebSocketConfig::default(),
            #[cfg(not(target_arch = "wasm32"))]
            sse: SseConfig::default(),
            di_container: None,
        }
    }
}

impl ServerConfig {
    /// Create a new builder for `ServerConfig`
    ///
    /// # Example
    ///
    /// ```
    /// use spikard_http::ServerConfig;
    ///
    /// let config = ServerConfig::builder()
    ///     .port(3000)
    ///     .host("0.0.0.0")
    ///     .build()?;
    /// assert_eq!(config.port, 3000);
    /// # Ok::<(), spikard_http::ConfigError>(())
    /// ```
    #[must_use]
    pub fn builder() -> ServerConfigBuilder {
        ServerConfigBuilder::default()
    }

    /// The settings for local development: larger limits, and failures that explain themselves.
    ///
    /// Compared with the default, a body can have 64 MiB and 1000 multipart parts, a response can take five minutes and
    /// a stream can stay silent for an hour. The client receives the cause of a failure, and a response that does not
    /// match its schema is logged. The address, the authentication and every other setting are those of the default.
    ///
    /// GraphQL introspection stays off: build the schema with `SchemaConfig::development()` to turn it on.
    ///
    /// Do not use it for a server that others can reach. The server logs a warning when it is built with it.
    #[must_use]
    pub fn development() -> Self {
        Self {
            max_body_size: Some(64 * 1024 * 1024),
            multipart: MultipartConfig {
                max_parts: Some(1000),
                ..middleware::multipart::default()
            },
            response_headers_timeout_ms: Some(5 * 60 * 1000),
            stream_idle_timeout_ms: Some(60 * 60 * 1000),
            expose_error_details: true,
            development: true,
            response_validation: ResponseValidationMode::Log,
            ..Self::default()
        }
    }
}

/// Build a Tokio runtime for serving HTTP requests with the configured worker count.
///
/// `workers == 1` uses a current-thread runtime to minimize scheduling overhead.
/// `workers > 1` uses a multi-thread runtime with an explicit worker thread count.
///
/// Not available on `wasm32-unknown-unknown` — the host runtime drives execution there.
///
/// # Errors
///
/// Returns the I/O error of Tokio when the runtime cannot be built.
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
