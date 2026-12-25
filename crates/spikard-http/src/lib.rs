#![allow(clippy::pedantic, clippy::nursery)]
#![cfg_attr(test, allow(clippy::all))]
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]
//! Spikard HTTP Server
//!
//! Pure Rust HTTP server with language-agnostic handler trait.
//! Language bindings (Python, Node, WASM) implement the Handler trait.
//!
//! # Cargo features
//!
//! - `jwks`, off by default: fetches the public keys of a JWT issuer from the URL in
//!   [`JwtKeySource::Jwks`]. It has no effect when the target is `wasm32`. Without it, a JWKS key
//!   source is an error when the router is built.
//!
//! The server, gRPC, SSE, WebSocket, background task and testing modules are left out only when the
//! target is `wasm32`.

pub mod asyncapi;
pub mod auth;
#[cfg(not(target_arch = "wasm32"))]
pub mod background;
pub mod cors;
pub mod di_handler;
pub mod error;
#[cfg(not(target_arch = "wasm32"))]
pub mod grpc;
pub mod handler_trait;
pub mod jsonrpc;
pub mod lifecycle;
pub(crate) mod middleware;
pub mod openapi;
pub(crate) mod query_parser;
#[cfg(not(target_arch = "wasm32"))]
mod rate_limiter;
pub mod response;
#[cfg(not(target_arch = "wasm32"))]
mod router_builder;
#[cfg(not(target_arch = "wasm32"))]
pub mod server;
#[cfg(not(target_arch = "wasm32"))]
mod service;
#[cfg(not(target_arch = "wasm32"))]
pub mod sse;
#[cfg(not(target_arch = "wasm32"))]
pub mod testing;
#[cfg(not(target_arch = "wasm32"))]
pub mod websocket;

use serde::{Deserialize, Serialize};
use spikard_core::di::{Dependency, DependencyContainer, DependencyError, FactoryDependency, ValueDependency};
#[cfg(not(target_arch = "wasm32"))]
use tokio::runtime::Runtime;

#[cfg(test)]
mod handler_trait_tests;

pub use asyncapi::{
    AsyncApiConfig, ParseResult, ParsedChannel, ParsedMessage, ParsedOperation, ValidateRequest, ValidationResponse,
    parse_asyncapi_value, validate_message,
};
pub use auth::{ApiKeyVerifier, Claims, api_key_auth_middleware, authorization_middleware};
#[cfg(not(target_arch = "wasm32"))]
pub use background::{BackgroundHandle, BackgroundJobError, BackgroundJobMetadata, BackgroundTaskConfig};
pub use di_handler::DependencyInjectingHandler;
#[cfg(not(target_arch = "wasm32"))]
pub use error::ServerError;
pub use error::{BuildError, ConfigError, Error};
#[cfg(not(target_arch = "wasm32"))]
pub use grpc::GrpcConfig;
pub use handler_trait::{
    Handler, HandlerCapabilities, HandlerCapabilitiesBuilder, HandlerResult, RequestData, StaticResponse,
    StaticResponseHandler, ValidatedParams,
};
pub use jsonrpc::JsonRpcConfig;
pub use lifecycle::{
    ErrorContext, ErrorHook, HookError, HookFuture, HookOutcome, LifecycleHookPhase, LifecycleHooks,
    LifecycleHooksBuilder, RequestHook, ResponseHook, error_hook, request_hook, response_hook,
};
pub use openapi::{ContactInfo, LicenseInfo, OpenApiConfig, SecuritySchemeInfo, ServerInfo};
pub use response::Response;
#[cfg(not(target_arch = "wasm32"))]
pub use router_builder::RouterBuilder;
#[cfg(not(target_arch = "wasm32"))]
pub use server::Server;
#[cfg(not(target_arch = "wasm32"))]
pub use server::security_headers::{FrameOptions, HstsConfig, ReferrerPolicy, SecurityHeadersConfig};
#[cfg(not(target_arch = "wasm32"))]
pub use service::AppService;
pub use spikard_core::http::{AuthorizationConfig, LifecycleHookRef, LifecycleHooksConfig, RequestIdConfig};
pub use spikard_core::parameters::ParameterSource;
pub use spikard_core::router::JsonRpcMethodInfo;
pub use spikard_core::{
    ApiKeyConfig, CompressionConfig, CorsConfig, JwtAlgorithm, JwtConfig, JwtKeySource, Method, MultipartConfig,
    ParameterValidator, ProblemCode, ProblemDetails, ProblemFieldError, RateLimitConfig, RateLimitKey, Route,
    RouteMetadata, SchemaRegistry, SchemaValidator, SecretString, ValidationError, ValidationErrorDetail,
};
pub use spikard_core::{
    BodyError, ByteSender, ByteStream, ConnectionClosed, EventSender, EventStream, HttpResponse, InvalidCookie,
    InvalidSseField, RequestDataBuilder, ResponseBody, SameSite, SetCookie, StreamError, TrySendError,
};
#[cfg(not(target_arch = "wasm32"))]
pub use sse::{SseConfig, SseEvent, SseEventProducer, SseState, sse_handler};
#[cfg(not(target_arch = "wasm32"))]
pub use testing::{ResponseSnapshot, SnapshotError, snapshot_response};
#[cfg(not(target_arch = "wasm32"))]
pub use websocket::{WebSocketConfig, WebSocketHandler, WebSocketState, websocket_handler};

/// Reexport from spikard_core for convenience
pub use spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON;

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

/// Builder for ServerConfig
///
/// Provides a fluent API for configuring a Spikard server with dependency injection support.
///
/// # Dependency Injection
///
/// The builder provides methods to register dependencies that will be injected into handlers:
///
/// ```ignorerust
/// use spikard_http::ServerConfig;
/// use std::sync::Arc;
///
/// let config = ServerConfig::builder()
///     .port(3000)
///     .provide_value("app_name", "MyApp".to_string())
///     .provide_value("max_connections", 100)
///     .build()?;
/// ```
///
/// For factory dependencies that create values on-demand:
///
/// ```ignorerust
/// use spikard_http::ServerConfig;
///
/// let config = ServerConfig::builder()
///     .port(3000)
///     .provide_value("db_url", "postgresql://localhost/mydb".to_string())
///     .build()?;
/// ```
///
/// The `provide*` methods do not fail. The builder keeps the first registration error, such as a
/// duplicate key, and [`build`](Self::build) returns it.
///
/// A clone of the builder is independent: it starts with the dependencies registered so far, and
/// later calls on one copy do not change the other.
#[derive(Debug, Clone, Default)]
pub struct ServerConfigBuilder {
    config: ServerConfig,
    dependencies: DependencyContainer,
    dependency_error: Option<DependencyError>,
}

impl ServerConfigBuilder {
    /// Set the host address to bind to
    pub fn host(mut self, host: impl Into<String>) -> Self {
        self.config.host = host.into();
        self
    }

    /// Set the port to bind to
    pub fn port(mut self, port: u16) -> Self {
        self.config.port = port;
        self
    }

    /// Set the number of Tokio runtime worker threads
    pub fn workers(mut self, workers: usize) -> Self {
        self.config.workers = workers;
        self
    }

    /// Enable or disable request ID generation and propagation
    pub fn enable_request_id(mut self, enable: bool) -> Self {
        self.config.enable_request_id = enable;
        self
    }

    /// Enable or disable per-request HTTP tracing (tower-http `TraceLayer`)
    #[cfg(not(target_arch = "wasm32"))]
    pub fn enable_http_trace(mut self, enable: bool) -> Self {
        self.config.enable_http_trace = enable;
        self
    }

    /// Set the optional security response headers
    ///
    /// The router builder rejects a value that cannot be sent, such as a `frame_ancestors` source
    /// with a space.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn security_headers(mut self, security_headers: SecurityHeadersConfig) -> Self {
        self.config.security_headers = security_headers;
        self
    }

    /// Set maximum request body size in bytes (None = unlimited, not recommended)
    pub fn max_body_size(mut self, size: Option<usize>) -> Self {
        self.config.max_body_size = size;
        self
    }

    /// Set the limits for `multipart/form-data` bodies
    pub fn multipart(mut self, multipart: MultipartConfig) -> Self {
        self.config.multipart = multipart;
        self
    }

    /// Set request timeout in seconds (None = no timeout)
    pub fn request_timeout(mut self, timeout: Option<u64>) -> Self {
        self.config.request_timeout = timeout;
        self
    }

    /// Set compression configuration
    pub fn compression(mut self, compression: Option<CompressionConfig>) -> Self {
        self.config.compression = compression;
        self
    }

    /// Set rate limiting configuration
    pub fn rate_limit(mut self, rate_limit: Option<RateLimitConfig>) -> Self {
        self.config.rate_limit = rate_limit;
        self
    }

    /// Set the reverse proxies whose `X-Forwarded-For` header is trusted: IP addresses or CIDR blocks
    pub fn trusted_proxies(mut self, proxies: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.config.trusted_proxies = proxies.into_iter().map(Into::into).collect();
        self
    }

    /// Set JWT authentication configuration
    pub fn jwt_auth(mut self, jwt_auth: Option<JwtConfig>) -> Self {
        self.config.jwt_auth = jwt_auth;
        self
    }

    /// Set API key authentication configuration
    pub fn api_key_auth(mut self, api_key_auth: Option<ApiKeyConfig>) -> Self {
        self.config.api_key_auth = api_key_auth;
        self
    }

    /// Set the paths that need no credentials of the server; see [`ServerConfig::public_routes`]
    pub fn public_routes(mut self, paths: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.config.public_routes = paths.into_iter().map(Into::into).collect();
        self
    }

    /// Add static file serving configuration
    pub fn static_files(mut self, static_files: Vec<StaticFilesConfig>) -> Self {
        self.config.static_files = static_files;
        self
    }

    /// Add a single static file serving configuration
    pub fn add_static_files(mut self, static_file: StaticFilesConfig) -> Self {
        self.config.static_files.push(static_file);
        self
    }

    /// Enable or disable graceful shutdown on SIGTERM/SIGINT
    pub fn graceful_shutdown(mut self, enable: bool) -> Self {
        self.config.graceful_shutdown = enable;
        self
    }

    /// Set graceful shutdown timeout in seconds
    pub fn shutdown_timeout(mut self, timeout: u64) -> Self {
        self.config.shutdown_timeout = timeout;
        self
    }

    /// Set AsyncAPI HTTP endpoint configuration
    pub fn asyncapi(mut self, asyncapi: Option<crate::asyncapi::AsyncApiConfig>) -> Self {
        self.config.asyncapi = asyncapi;
        self
    }

    /// Register an AsyncAPI spec and enable the /asyncapi.json endpoint
    pub fn with_asyncapi_spec(mut self, spec: serde_json::Value) -> Self {
        let config = crate::asyncapi::AsyncApiConfig {
            enabled: true,
            spec: Some(spec),
            ..Default::default()
        };
        self.config.asyncapi = Some(config);
        self
    }

    /// Set OpenAPI documentation configuration
    pub fn openapi(mut self, openapi: Option<crate::openapi::OpenApiConfig>) -> Self {
        self.config.openapi = openapi;
        self
    }

    /// Set JSON-RPC configuration
    pub fn jsonrpc(mut self, jsonrpc: Option<crate::jsonrpc::JsonRpcConfig>) -> Self {
        self.config.jsonrpc = jsonrpc;
        self
    }

    /// Set gRPC configuration
    #[cfg(not(target_arch = "wasm32"))]
    pub fn grpc(mut self, grpc: Option<crate::grpc::GrpcConfig>) -> Self {
        self.config.grpc = grpc;
        self
    }

    /// Set lifecycle hooks for request/response processing
    pub fn lifecycle_hooks(mut self, hooks: Option<std::sync::Arc<LifecycleHooks>>) -> Self {
        self.config.lifecycle_hooks = hooks;
        self
    }

    /// Set background task executor configuration
    #[cfg(not(target_arch = "wasm32"))]
    pub fn background_tasks(mut self, config: BackgroundTaskConfig) -> Self {
        self.config.background_tasks = config;
        self
    }

    /// Register a value dependency (like Fastify decorate)
    ///
    /// Value dependencies are static values that are cloned when injected into handlers.
    /// Use this for configuration objects, constants, or small shared state.
    ///
    /// # Example
    ///
    /// ```ignorerust
    /// use spikard_http::ServerConfig;
    ///
    /// let config = ServerConfig::builder()
    ///     .provide_value("app_name", "MyApp".to_string())
    ///     .provide_value("version", "1.0.0".to_string())
    ///     .provide_value("max_connections", 100)
    ///     .build()?;
    /// ```
    #[must_use]
    pub fn provide_value<T: Clone + Send + Sync + 'static>(self, key: impl Into<String>, value: T) -> Self {
        let key = key.into();
        let dependency = ValueDependency::new(key.clone(), value);
        self.register(key, std::sync::Arc::new(dependency))
    }

    /// Register a factory dependency (like Litestar Provide)
    ///
    /// Factory dependencies create values on-demand, optionally depending on other
    /// registered dependencies. Factories are async and have access to resolved dependencies.
    ///
    /// # Type Parameters
    ///
    /// * `F` - Factory function type
    /// * `Fut` - Future returned by the factory
    /// * `T` - Type of value produced by the factory
    ///
    /// # Arguments
    ///
    /// * `key` - Unique identifier for this dependency
    /// * `factory` - Async function that creates the dependency value
    ///
    /// # Example
    ///
    /// ```ignorerust
    /// use spikard_http::ServerConfig;
    /// use std::sync::Arc;
    ///
    /// let config = ServerConfig::builder()
    ///     .provide_value("db_url", "postgresql://localhost/mydb".to_string())
    ///     .provide_factory("db_pool", |resolved| async move {
    ///         let url: Arc<String> = resolved.get("db_url").ok_or("Missing db_url")?;
    ///         // Create database pool...
    ///         Ok(format!("Pool: {}", url))
    ///     })
    ///     .build()?;
    /// ```
    #[must_use]
    pub fn provide_factory<F, Fut, T>(mut self, key: impl Into<String>, factory: F) -> Self
    where
        F: Fn(&spikard_core::di::ResolvedDependencies) -> Fut + Send + Sync + Clone + 'static,
        Fut: std::future::Future<Output = Result<T, String>> + Send + 'static,
        T: Send + Sync + 'static,
    {
        use futures::future::BoxFuture;
        use std::sync::Arc;

        let key = key.into();

        let dependency = FactoryDependency::builder(key.clone())
            .factory(
                move |_request: &spikard_core::RequestData, resolved: &spikard_core::di::ResolvedDependencies| {
                    let factory_result = factory(resolved);
                    Box::pin(async move {
                        let result = factory_result
                            .await
                            .map_err(|e| DependencyError::ResolutionFailed { message: e })?;
                        Ok(Arc::new(result) as Arc<dyn std::any::Any + Send + Sync>)
                    })
                        as BoxFuture<'static, Result<Arc<dyn std::any::Any + Send + Sync>, DependencyError>>
                },
            )
            .build();

        match dependency {
            Ok(dependency) => self.register(key, Arc::new(dependency)),
            Err(error) => {
                self.keep_first_error(error);
                self
            }
        }
    }

    /// Register a dependency with full control (advanced API)
    ///
    /// This method allows you to register custom dependency implementations
    /// that implement the `Dependency` trait. Use this for advanced use cases
    /// where you need fine-grained control over dependency resolution.
    ///
    /// # Example
    ///
    /// ```ignorerust
    /// use spikard_http::ServerConfig;
    /// use spikard_core::di::ValueDependency;
    /// use std::sync::Arc;
    ///
    /// let dep = ValueDependency::new("custom", "value".to_string());
    ///
    /// let config = ServerConfig::builder()
    ///     .provide(Arc::new(dep))
    ///     .build()?;
    /// ```
    #[must_use]
    pub fn provide(self, dependency: std::sync::Arc<dyn Dependency>) -> Self {
        let key = dependency.key().to_string();
        self.register(key, dependency)
    }

    fn register(mut self, key: String, dependency: std::sync::Arc<dyn Dependency>) -> Self {
        if let Err(error) = self.dependencies.register(key, dependency).map(|_| ()) {
            self.keep_first_error(error);
        }
        self
    }

    fn keep_first_error(&mut self, error: DependencyError) {
        if self.dependency_error.is_none() {
            self.dependency_error = Some(error);
        }
    }

    /// Build the ServerConfig
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::Dependency`] with the first error of the `provide*` calls, for
    /// example [`DependencyError::DuplicateKey`].
    pub fn build(self) -> Result<ServerConfig, ConfigError> {
        if let Some(error) = self.dependency_error {
            return Err(error.into());
        }

        let mut config = self.config;
        if !self.dependencies.is_empty() {
            config.di_container = Some(std::sync::Arc::new(self.dependencies));
        }
        Ok(config)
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
