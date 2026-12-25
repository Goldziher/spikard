//! The builder of a [`ServerConfig`].

use super::{ServerConfig, StaticFilesConfig};
use crate::{
    ApiKeyConfig, CompressionConfig, ConfigError, JwtConfig, LifecycleHooks, MultipartConfig, RateLimitConfig,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::{BackgroundTaskConfig, SecurityHeadersConfig};
use spikard_core::di::{Dependency, DependencyContainer, DependencyError, FactoryDependency, ValueDependency};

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
