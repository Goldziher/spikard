//! The builder of a [`ServerConfig`].

use super::{ResponseValidationMode, ServerConfig, StaticFilesConfig};
use crate::{
    ApiKeyConfig, CompressionConfig, ConfigError, JwtConfig, LifecycleHooks, MultipartConfig, RateLimitConfig,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::{BackgroundTaskConfig, HealthConfig, SecurityHeadersConfig, SseConfig, WebSocketConfig};
use spikard_core::di::{Dependency, DependencyContainer, DependencyError, FactoryDependency, ValueDependency};
use std::time::Duration;

/// Builder for `ServerConfig`
///
/// Provides a fluent API for configuring a Spikard server with dependency injection support.
///
/// # Dependency Injection
///
/// The builder provides methods to register dependencies that will be injected into handlers:
///
/// ```
/// use spikard_http::ServerConfig;
///
/// let config = ServerConfig::builder()
///     .port(3000)
///     .provide_value("app_name", "MyApp".to_string())
///     .provide_value("max_connections", 100)
///     .build()?;
/// # Ok::<(), spikard_http::ConfigError>(())
/// ```
///
/// For factory dependencies that create values on-demand:
///
/// ```
/// use spikard_http::ServerConfig;
///
/// let config = ServerConfig::builder()
///     .port(3000)
///     .provide_value("db_url", "postgresql://localhost/mydb".to_string())
///     .build()?;
/// # Ok::<(), spikard_http::ConfigError>(())
/// ```
///
/// The `provide*` methods do not fail. The builder keeps the first registration error, such as a
/// duplicate key, and [`build`](Self::build) returns it.
///
/// A clone of the builder is independent: it starts with the dependencies registered so far, and
/// later calls on one copy do not change the other.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct ServerConfigBuilder {
    config: ServerConfig,
    dependencies: DependencyContainer,
    dependency_error: Option<DependencyError>,
}

#[allow(
    clippy::missing_const_for_fn,
    reason = "`const` on a public function is a promise to keep it"
)]
impl ServerConfigBuilder {
    /// Set the host address to bind to
    #[must_use]
    pub fn host(mut self, host: impl Into<String>) -> Self {
        self.config.host = host.into();
        self
    }

    /// Set the port to bind to
    #[must_use]
    #[allow(
        clippy::missing_const_for_fn,
        reason = "`const` on a public function is a promise to keep it"
    )]
    pub fn port(mut self, port: u16) -> Self {
        self.config.port = port;
        self
    }

    /// Set the number of Tokio runtime worker threads
    #[must_use]
    #[allow(
        clippy::missing_const_for_fn,
        reason = "`const` on a public function is a promise to keep it"
    )]
    pub fn workers(mut self, workers: usize) -> Self {
        self.config.workers = workers;
        self
    }

    /// Enable or disable request ID generation and propagation
    #[must_use]
    pub fn enable_request_id(mut self, enable: bool) -> Self {
        self.config.enable_request_id = enable;
        self
    }

    /// Set the liveness and readiness endpoints; `None` turns them off
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn health(mut self, health: Option<HealthConfig>) -> Self {
        self.config.health = health;
        self
    }

    /// Set the request headers that the span of a request shows; see [`ServerConfig::recorded_headers`]
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn recorded_headers(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.config.recorded_headers = names.into_iter().map(Into::into).collect();
        self
    }

    /// Set the optional security response headers
    ///
    /// The router builder rejects a value that cannot be sent, such as a `frame_ancestors` source
    /// with a space.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn security_headers(mut self, security_headers: SecurityHeadersConfig) -> Self {
        self.config.security_headers = security_headers;
        self
    }

    /// Set the settings of the WebSocket routes that have none of their own
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn websocket(mut self, websocket: WebSocketConfig) -> Self {
        self.config.websocket = websocket;
        self
    }

    /// Set the settings of the routes that send server-sent events and have none of their own
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn sse(mut self, sse: SseConfig) -> Self {
        self.config.sse = sse;
        self
    }

    /// Set the maximum request body size in bytes. `None` is the default of 1 MiB, `Some(0)` turns the limit off
    #[must_use]
    pub fn max_body_size(mut self, size: Option<usize>) -> Self {
        self.config.max_body_size = size;
        self
    }

    /// Set the limits for `multipart/form-data` bodies
    #[must_use]
    pub fn multipart(mut self, multipart: MultipartConfig) -> Self {
        self.config.multipart = multipart;
        self
    }

    /// Set the time a client has to send the head of a request
    #[must_use]
    pub fn header_read_timeout(mut self, timeout: Duration) -> Self {
        self.config.header_read_timeout_ms = Some(limit_in_millis(timeout));
        self
    }

    /// Let a client take any time to send the head of a request
    #[must_use]
    pub fn no_header_read_timeout(mut self) -> Self {
        self.config.header_read_timeout_ms = Some(0);
        self
    }

    /// Set the time from the request to the head of the response
    #[must_use]
    pub fn response_headers_timeout(mut self, timeout: Duration) -> Self {
        self.config.response_headers_timeout_ms = Some(limit_in_millis(timeout));
        self
    }

    /// Let a handler take any time
    #[must_use]
    pub fn no_response_headers_timeout(mut self) -> Self {
        self.config.response_headers_timeout_ms = Some(0);
        self
    }

    /// Set the time that a stream or a WebSocket connection may stay silent
    #[must_use]
    pub fn stream_idle_timeout(mut self, timeout: Duration) -> Self {
        self.config.stream_idle_timeout_ms = Some(limit_in_millis(timeout));
        self
    }

    /// Let a stream or a WebSocket connection stay silent for any time
    #[must_use]
    pub fn no_stream_idle_timeout(mut self) -> Self {
        self.config.stream_idle_timeout_ms = Some(0);
        self
    }

    /// Set the maximum number of open connections (default: 20000); 0 is no limit
    #[must_use]
    pub fn max_connections(mut self, connections: u32) -> Self {
        self.config.max_connections = Some(connections);
        self
    }

    /// Set compression configuration
    #[must_use]
    pub fn compression(mut self, compression: Option<CompressionConfig>) -> Self {
        self.config.compression = compression;
        self
    }

    /// Set rate limiting configuration
    #[must_use]
    #[allow(
        clippy::missing_const_for_fn,
        reason = "`const` on a public function is a promise to keep it"
    )]
    pub fn rate_limit(mut self, rate_limit: Option<RateLimitConfig>) -> Self {
        self.config.rate_limit = rate_limit;
        self
    }

    /// Set the reverse proxies whose `X-Forwarded-For` header is trusted: IP addresses or CIDR blocks
    #[must_use]
    pub fn trusted_proxies(mut self, proxies: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.config.trusted_proxies = proxies.into_iter().map(Into::into).collect();
        self
    }

    /// Set JWT authentication configuration
    #[must_use]
    pub fn jwt_auth(mut self, jwt_auth: Option<JwtConfig>) -> Self {
        self.config.jwt_auth = jwt_auth;
        self
    }

    /// Set API key authentication configuration
    #[must_use]
    pub fn api_key_auth(mut self, api_key_auth: Option<ApiKeyConfig>) -> Self {
        self.config.api_key_auth = api_key_auth;
        self
    }

    /// Set the paths that need no credentials of the server; see [`ServerConfig::public_routes`]
    #[must_use]
    pub fn public_routes(mut self, paths: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.config.public_routes = paths.into_iter().map(Into::into).collect();
        self
    }

    /// Add static file serving configuration
    #[must_use]
    pub fn static_files(mut self, static_files: Vec<StaticFilesConfig>) -> Self {
        self.config.static_files = static_files;
        self
    }

    /// Add a single static file serving configuration
    #[must_use]
    pub fn add_static_files(mut self, static_file: StaticFilesConfig) -> Self {
        self.config.static_files.push(static_file);
        self
    }

    /// Set the time from the stop of the server to its end
    #[must_use]
    pub fn shutdown_timeout(mut self, timeout: Duration) -> Self {
        self.config.shutdown_timeout_ms = Some(limit_in_millis(timeout));
        self
    }

    /// Wait for the last connection and the last background task, whatever time they take
    #[must_use]
    pub fn no_shutdown_timeout(mut self) -> Self {
        self.config.shutdown_timeout_ms = Some(0);
        self
    }

    /// Set the time for which the server still accepts connections after it was stopped
    #[must_use]
    pub fn stop_accept_window(mut self, window: Duration) -> Self {
        self.config.stop_accept_window_ms = Some(millis(window));
        self
    }

    /// Choose whether SIGINT and SIGTERM stop the server
    #[must_use]
    pub fn handle_signals(mut self, enable: bool) -> Self {
        self.config.handle_signals = enable;
        self
    }

    /// Choose whether the client receives the cause of a failure of the server; see
    /// [`ServerConfig::expose_error_details`]
    #[must_use]
    pub fn expose_error_details(mut self, enable: bool) -> Self {
        self.config.expose_error_details = enable;
        self
    }

    /// Choose what happens to a response that does not match its schema
    #[must_use]
    #[allow(
        clippy::missing_const_for_fn,
        reason = "`const` on a public function is a promise to keep it"
    )]
    pub fn response_validation(mut self, mode: ResponseValidationMode) -> Self {
        self.config.response_validation = mode;
        self
    }

    /// Set `AsyncAPI` HTTP endpoint configuration
    #[must_use]
    pub fn asyncapi(mut self, asyncapi: Option<crate::asyncapi::AsyncApiConfig>) -> Self {
        self.config.asyncapi = asyncapi;
        self
    }

    /// Register an `AsyncAPI` spec and enable the /asyncapi.json endpoint
    #[must_use]
    pub fn with_asyncapi_spec(mut self, spec: serde_json::Value) -> Self {
        let config = crate::asyncapi::AsyncApiConfig {
            enabled: true,
            spec: Some(spec),
            ..Default::default()
        };
        self.config.asyncapi = Some(config);
        self
    }

    /// Set `OpenAPI` documentation configuration
    #[must_use]
    pub fn openapi(mut self, openapi: Option<crate::openapi::OpenApiConfig>) -> Self {
        self.config.openapi = openapi;
        self
    }

    /// Set JSON-RPC configuration
    #[must_use]
    pub fn jsonrpc(mut self, jsonrpc: Option<crate::jsonrpc::JsonRpcConfig>) -> Self {
        self.config.jsonrpc = jsonrpc;
        self
    }

    /// Set the MCP endpoint
    #[must_use]
    #[cfg_attr(alef, alef(skip))]
    pub fn mcp(mut self, mcp: Option<crate::mcp::McpConfig>) -> Self {
        self.config.mcp = mcp;
        self
    }

    /// Set lifecycle hooks for request/response processing
    #[must_use]
    pub fn lifecycle_hooks(mut self, hooks: Option<std::sync::Arc<LifecycleHooks>>) -> Self {
        self.config.lifecycle_hooks = hooks;
        self
    }

    /// Set background task executor configuration
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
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
    /// ```
    /// use spikard_http::ServerConfig;
    ///
    /// let config = ServerConfig::builder()
    ///     .provide_value("app_name", "MyApp".to_string())
    ///     .provide_value("version", "1.0.0".to_string())
    ///     .provide_value("max_connections", 100)
    ///     .build()?;
    /// # Ok::<(), spikard_http::ConfigError>(())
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
    /// ```
    /// use spikard_http::{DependencyError, ServerConfig};
    ///
    /// let config = ServerConfig::builder()
    ///     .provide_value("db_url", "postgresql://localhost/mydb".to_string())
    ///     .provide_factory("db_pool", |resolved| {
    ///         // Take what the future needs before it: the future cannot borrow `resolved`
    ///         let url = resolved.get::<String>("db_url");
    ///         async move {
    ///             let url = url.ok_or_else(|| DependencyError::NotFound {
    ///                 key: "db_url".to_string(),
    ///             })?;
    ///             // Create database pool...
    ///             Ok::<_, DependencyError>(format!("Pool: {url}"))
    ///         }
    ///     })
    ///     .build()?;
    /// # Ok::<(), spikard_http::ConfigError>(())
    /// ```
    #[must_use]
    pub fn provide_factory<F, Fut, T>(mut self, key: impl Into<String>, factory: F) -> Self
    where
        F: Fn(&spikard_core::di::ResolvedDependencies) -> Fut + Send + Sync + Clone + 'static,
        Fut: std::future::Future<Output = Result<T, DependencyError>> + Send + 'static,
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
                        let result = factory_result.await?;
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
    /// ```
    /// use spikard_core::di::ValueDependency;
    /// use spikard_http::ServerConfig;
    /// use std::sync::Arc;
    ///
    /// let dep = ValueDependency::new("custom", "value".to_string());
    ///
    /// let config = ServerConfig::builder()
    ///     .provide(Arc::new(dep))
    ///     .build()?;
    /// # Ok::<(), spikard_http::ConfigError>(())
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

    /// Build the `ServerConfig`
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

/// The whole milliseconds of a limit: rounded up, and never 0, which would turn the limit off.
fn limit_in_millis(duration: Duration) -> u64 {
    millis(duration).max(1)
}

/// The whole milliseconds of a duration, rounded up.
fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos().div_ceil(1_000_000)).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duration_is_rounded_up_to_whole_milliseconds() {
        for (duration, millis) in [
            (Duration::from_secs(2), 2_000),
            (Duration::from_micros(1_500), 2),
            (Duration::from_nanos(1), 1),
            (Duration::ZERO, 1),
            (Duration::MAX, u64::MAX),
        ] {
            let config = ServerConfig::builder()
                .header_read_timeout(duration)
                .response_headers_timeout(duration)
                .stream_idle_timeout(duration)
                .shutdown_timeout(duration)
                .build()
                .expect("a valid configuration");

            assert_eq!(config.header_read_timeout_ms, Some(millis), "{duration:?}");
            assert_eq!(config.response_headers_timeout_ms, Some(millis), "{duration:?}");
            assert_eq!(config.stream_idle_timeout_ms, Some(millis), "{duration:?}");
            assert_eq!(config.shutdown_timeout_ms, Some(millis), "{duration:?}");
        }
    }

    #[test]
    fn a_limit_is_turned_off_by_name_only() {
        let config = ServerConfig::builder()
            .no_header_read_timeout()
            .no_response_headers_timeout()
            .no_stream_idle_timeout()
            .no_shutdown_timeout()
            .stop_accept_window(Duration::ZERO)
            .build()
            .expect("a valid configuration");

        assert_eq!(config.header_read_timeout_ms, Some(0));
        assert_eq!(config.response_headers_timeout_ms, Some(0));
        assert_eq!(config.stream_idle_timeout_ms, Some(0));
        assert_eq!(config.shutdown_timeout_ms, Some(0));
        assert_eq!(config.stop_accept_window_ms, Some(0));
    }
}
