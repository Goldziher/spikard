//! High-level Rust API for Spikard.
//!
//! This crate provides the ergonomic `App` interface that mirrors the
//! batteries-included experience available in the Python/Node/Ruby bindings.
//! Routes, DTO schemas, and advanced transports (WebSocket/SSE) are all backed
//! by the shared `spikard-http` runtime, ensuring identical validation and
//! middleware behaviour across languages.
//!
//! # Cargo features
//!
//! - `jwks`, on by default: enables `spikard-http/jwks`, which fetches the public keys of a JWT
//!   issuer from the URL in [`JwtKeySource::Jwks`]. Without it, a JWKS key source is an error when
//!   the router is built.
//!
//! - `unstable-grpc`, off by default: adds the module `grpc` and `App::grpc_service`, which serve gRPC
//!   services. This is a preview: it can change in any release.
//!
//! - `unstable-axum`, off by default: adds the items that name axum types, such as `App::merge_axum_router`
//!   and `AppService::into_router`. It is outside the stability policy (ADR 0027): these items change when axum does,
//!   in any release.
//!
//! - `unstable-schemars`, off by default: adds `RouteBuilder::request_body`, `response_body` and `params`, which
//!   derive a JSON schema from a type that implements `schemars::JsonSchema`. It is outside the stability policy.
//!
//! `jwks` does not add or remove an item of this crate.

#![warn(missing_docs)]

pub mod upload;
pub mod validation;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::Router as AxumRouter;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
/// The body of a request to [`testing::TestServer::call`].
pub use bytes::Bytes as Body;
pub use http::Request;
#[cfg(feature = "unstable-schemars")]
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use spikard_core::{RouteTool, ToolError, di, tool_definitions};
pub use spikard_core::{ToolAnnotations, ToolDefinition, ToolInfo};

/// The path under which the generated bindings name [`SecretString`] (xberg-io/alef#1429).
#[doc(hidden)]
pub mod secret {
    pub use super::SecretString;
}
pub use spikard_graphql::{
    FullSchemaConfig, GraphQLRouteConfig, QueryMutationConfig, QueryOnlyConfig, SchemaConfig, schema_full,
    schema_query_mutation, schema_query_only,
};
#[cfg(not(target_arch = "wasm32"))]
use spikard_http::__private::RouterBuilder;
#[cfg(not(target_arch = "wasm32"))]
pub use spikard_http::AppService;
use spikard_http::SchemaRegistry;
#[cfg(not(target_arch = "wasm32"))]
use spikard_http::ServerError;
#[cfg(feature = "unstable-axum")]
pub use spikard_http::cors::{handle_preflight, validate_cors_request};
#[cfg(feature = "unstable-grpc")]
pub use spikard_http::grpc;
#[cfg(not(target_arch = "wasm32"))]
use spikard_http::server::Server;
pub use spikard_http::{
    ApiKeyConfig, AsyncApiConfig, AuthorizationConfig, BackgroundJobError, BackgroundJobMetadata, BackgroundTaskConfig,
    CompressionConfig, ConfigError, CorsConfig, Error as HandlerError, JsonRpcConfig, JwtAlgorithm, JwtConfig,
    JwtKeySource, LifecycleHookRef, LifecycleHooks, LifecycleHooksBuilder, LifecycleHooksConfig, Method,
    MultipartConfig, OpenApiConfig, RateLimitConfig, RateLimitKey, RequestIdConfig, Response, ResponseValidationMode,
    Route, RouteMetadata, SecretString, ServerConfig, SseEvent, StaticFilesConfig,
    cors::add_cors_headers,
    handler_trait::HandlerResult,
    lifecycle::{
        ErrorContext, ErrorHook, HookError, HookFuture, HookOutcome, RequestHook, ResponseHook, error_hook,
        request_hook, response_hook,
    },
};
pub use spikard_http::{
    AsyncApiError, Cancellation, ChannelSchemas, CloseFrame, CloseReason, ConnectionId, InvalidCloseFrame,
    MessageFormat, SseConfig, SseContext, SseEventProducer, SseProducerFactory, SseRoute, WebSocketConfig,
    WebSocketContext, WebSocketHandler, WebSocketHandlerFactory, WebSocketPayload, WebSocketRoute, WebSocketSendError,
    WebSocketSender,
};
pub use spikard_http::{
    BodyError, ByteSender, ByteStream, Claims, ConnectionClosed, EventSender, EventStream, HandlerCapabilities,
    HandlerCapabilitiesBuilder, HttpResponse, InvalidCookie, InvalidSseField, RequestDataBuilder, ResponseBody,
    SameSite, SetCookie, StreamError, TraceContext, TrySendError,
};
pub use spikard_http::{CoreError, DependencyError};
pub use spikard_http::{FrameOptions, HstsConfig, ReferrerPolicy, SecurityHeadersConfig};
#[cfg(not(target_arch = "wasm32"))]
pub use spikard_http::{HealthConfig, ReadinessCheck, ServerHandle, ServerState};
pub use spikard_http::{JsonRpcMethodInfo, ProblemCode, ProblemDetails, ProblemFieldError};
pub use spikard_http::{RequestData, handler_trait::Handler};

pub use upload::UploadFile;

/// Convert a binding-side handler outcome into the framework's `HandlerResult`.
///
/// Binding handler bridges return `Result<Response, BoxError>` after invoking
/// the host-language callable; this adapter folds the result into the
/// `HandlerResult` shape the trait dispatch expects.
///
/// Every failure becomes [`HandlerError::Internal`], so the client receives a 500 without the cause. A
/// binding that boxes a `spikard_core::HostException` also records the type name of the exception. A status
/// or a header that HTTP does not allow is a failure as well: the response is not sent without it.
#[doc(hidden)]
pub fn handler_result_from_response(
    outcome: Result<Response, Box<dyn std::error::Error + Send + Sync>>,
) -> HandlerResult {
    let response = outcome.map_err(HandlerError::internal)?;
    http_response(response).map_err(HandlerError::internal)
}

/// Why the response of a host-language handler cannot be sent.
///
/// The message goes to the log. It leaves out the value of a header, which can be a credential.
#[derive(Debug, thiserror::Error)]
enum InvalidResponse {
    #[error("the handler returned {0}, which is not an HTTP status")]
    Status(u16),
    #[error("the handler returned a header with the invalid name {0:?}")]
    HeaderName(String),
    #[error("the handler returned an invalid value for the header `{0}`")]
    HeaderValue(HeaderName),
    #[error("the handler returned more headers than a response can carry")]
    TooManyHeaders,
}

fn http_response(response: Response) -> Result<HttpResponse, InvalidResponse> {
    let status =
        StatusCode::from_u16(response.status_code).map_err(|_| InvalidResponse::Status(response.status_code))?;
    let mut http_response = HttpResponse::new(status);
    for (name, value) in response.headers {
        let name = HeaderName::try_from(&name).map_err(|_| InvalidResponse::HeaderName(name))?;
        let value = HeaderValue::try_from(value).map_err(|_| InvalidResponse::HeaderValue(name.clone()))?;
        // ~keep `append` panics when the map is full.
        http_response
            .headers_mut()
            .try_append(name, value)
            .map_err(|_| InvalidResponse::TooManyHeaders)?;
    }

    // ~keep After the headers: `with_body` adds a content type only when the handler set none.
    Ok(match response.content {
        Some(serde_json::Value::String(text)) => http_response.with_body(ResponseBody::Text(text)),
        Some(value) => http_response.with_body(ResponseBody::Json(value)),
        None => http_response,
    })
}

pub mod testing;
pub use testing::{
    GraphQLSubscriptionSnapshot, ResponseSnapshot, SnapshotError, TestClient, WebSocketConnection, WebSocketMessage,
};

/// Adds one SSE or WebSocket route or one readiness check to the builder. The factory or the check has a type of its
/// own, so it stays in here.
type Registration = Box<dyn FnOnce(&mut RouterBuilder) + Send + Sync>;

/// Spikard application builder.
#[non_exhaustive]
pub struct App {
    config: ServerConfig,
    registry: SchemaRegistry,
    routes: Vec<(Route, Arc<dyn Handler>)>,
    metadata: Vec<RouteMetadata>,
    connections: Vec<Registration>,
    readiness_checks: Vec<(String, Registration)>,
    attached_routers: Vec<AxumRouter>,
    #[cfg(feature = "unstable-grpc")]
    grpc_services: Vec<(grpc::GrpcService, grpc::GrpcConfig)>,
    hooks: LifecycleHooks,
}

impl App {
    /// Create a new application with the default server configuration.
    #[must_use]
    pub fn new() -> Self {
        Self {
            config: ServerConfig::default(),
            registry: SchemaRegistry::new(),
            routes: Vec::new(),
            metadata: Vec::new(),
            connections: Vec::new(),
            readiness_checks: Vec::new(),
            attached_routers: Vec::new(),
            #[cfg(feature = "unstable-grpc")]
            grpc_services: Vec::new(),
            hooks: LifecycleHooks::new(),
        }
    }

    /// Set the server configuration, which replaces the one that the application had.
    ///
    /// The hooks registered on the application stay. They run after those of [`ServerConfig::lifecycle_hooks`].
    #[must_use]
    pub fn config(mut self, config: ServerConfig) -> Self {
        self.config = config;
        self
    }

    /// Register an `on_request` hook, which runs before authentication.
    ///
    /// Like every hook of the application, it runs on each route, in the order of registration. The body has not been
    /// read yet.
    pub fn on_request(&mut self, hook: Arc<dyn RequestHook>) -> &mut Self {
        self.hooks.add_on_request(hook);
        self
    }

    /// Register a `pre_validation` hook, which runs after the body has been read and before validation.
    pub fn pre_validation(&mut self, hook: Arc<dyn RequestHook>) -> &mut Self {
        self.hooks.add_pre_validation(hook);
        self
    }

    /// Register a `pre_handler` hook, which runs after validation and before the handler.
    pub fn pre_handler(&mut self, hook: Arc<dyn RequestHook>) -> &mut Self {
        self.hooks.add_pre_handler(hook);
        self
    }

    /// Register an `on_response` hook, which runs after the handler or a hook that answered.
    ///
    /// It also runs for a response without a handler, such as a static file or one of an attached router. The body is
    /// a stream there, and may be compressed.
    pub fn on_response(&mut self, hook: Arc<dyn ResponseHook>) -> &mut Self {
        self.hooks.add_on_response(hook);
        self
    }

    /// Register an `on_error` hook, which runs when a request or a JSON-RPC call fails.
    pub fn on_error(&mut self, hook: Arc<dyn ErrorHook>) -> &mut Self {
        self.hooks.add_on_error(hook);
        self
    }

    /// Register a route using the provided builder and handler function.
    ///
    /// # Errors
    ///
    /// Returns an error if route construction fails, if a schema of the builder cannot be serialized to JSON,
    /// or if the route has tool metadata that is not valid or that the route cannot carry. Two routes with the same
    /// tool name are an error when the router is built.
    pub fn route<H>(&mut self, builder: RouteBuilder, handler: H) -> std::result::Result<&mut Self, AppError>
    where
        H: IntoHandler + 'static,
    {
        let mut metadata = builder.into_metadata()?;
        let route = Route::from_metadata(metadata.clone(), &self.registry)
            .map_err(|error| AppError::Route(error.to_string()))?;
        check_tool(&route)?;
        // ~keep The OpenAPI document shows what the route validates, which includes the placeholders of its path.
        metadata.parameter_schema = route
            .parameter_validator
            .as_ref()
            .map(|validator| validator.schema().clone());
        let handler = handler.into_handler();
        self.routes.push((route, handler));
        self.metadata.push(metadata);
        Ok(self)
    }

    /// Register a WebSocket route with the settings of [`ServerConfig::websocket`].
    ///
    /// The factory creates one handler for each connection, so two clients never share the state of a handler.
    /// [`websocket_route`](Self::websocket_route) registers a route with settings or schemas of its own.
    ///
    /// # Errors
    ///
    /// Returns an error if the route cannot be registered. The path and the settings are checked when the application
    /// is built, for example by [`into_router`](Self::into_router).
    ///
    /// # Example
    ///
    /// ```
    /// use spikard::{App, HandlerError, WebSocketContext, WebSocketHandler, WebSocketPayload, WebSocketSender};
    ///
    /// struct Counter {
    ///     received: u32,
    /// }
    ///
    /// impl WebSocketHandler for Counter {
    ///     async fn on_message(
    ///         &mut self,
    ///         socket: &WebSocketSender,
    ///         _message: WebSocketPayload,
    ///     ) -> Result<(), HandlerError> {
    ///         self.received += 1;
    ///         socket.send_json(&self.received).await.map_err(HandlerError::internal)
    ///     }
    /// }
    ///
    /// # fn main() -> Result<(), spikard::AppError> {
    /// let mut app = App::new();
    /// app.websocket("/count", |_: WebSocketContext| async { Ok(Counter { received: 0 }) })?;
    /// # app.into_router()?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn websocket<F>(&mut self, path: impl Into<String>, factory: F) -> std::result::Result<&mut Self, AppError>
    where
        F: WebSocketHandlerFactory,
    {
        self.websocket_route(WebSocketRoute::new(path, factory))
    }

    /// Register a WebSocket route that has settings, a CORS policy, a message format or schemas of its own.
    ///
    /// # Errors
    ///
    /// Returns an error if the route cannot be registered. The path and the settings are checked when the application
    /// is built, for example by [`into_router`](Self::into_router).
    pub fn websocket_route<F>(&mut self, route: WebSocketRoute<F>) -> std::result::Result<&mut Self, AppError>
    where
        F: WebSocketHandlerFactory,
    {
        self.connections.push(Box::new(move |builder: &mut RouterBuilder| {
            builder.websocket(route);
        }));
        Ok(self)
    }

    /// Register a route that sends server-sent events, with the settings of [`ServerConfig::sse`].
    ///
    /// The factory creates one producer for each connection, so every client gets all events. It can read the ID of the
    /// last event that a returning client got from [`SseContext::last_event_id`]. [`sse_route`](Self::sse_route)
    /// registers a route with settings or schemas of its own.
    ///
    /// # Errors
    ///
    /// Returns an error if the route cannot be registered. The path and the settings are checked when the application
    /// is built, for example by [`into_router`](Self::into_router).
    ///
    /// # Example
    ///
    /// ```
    /// use spikard::{App, SseContext, SseEvent, SseEventProducer};
    /// use serde_json::json;
    ///
    /// struct Countdown(u32);
    ///
    /// impl SseEventProducer for Countdown {
    ///     async fn next_event(&mut self) -> Option<SseEvent> {
    ///         self.0 = self.0.checked_sub(1)?;
    ///         Some(SseEvent::new(json!({"left": self.0})))
    ///     }
    /// }
    ///
    /// # fn main() -> Result<(), spikard::AppError> {
    /// let mut app = App::new();
    /// app.sse("/countdown", |_: SseContext| async { Ok(Countdown(3)) })?;
    /// # app.into_router()?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn sse<F>(&mut self, path: impl Into<String>, factory: F) -> std::result::Result<&mut Self, AppError>
    where
        F: SseProducerFactory,
    {
        self.sse_route(SseRoute::new(path, factory))
    }

    /// Register a route that sends server-sent events and has settings or schemas of its own.
    ///
    /// # Errors
    ///
    /// Returns an error if the route cannot be registered. The path and the settings are checked when the application
    /// is built, for example by [`into_router`](Self::into_router).
    pub fn sse_route<F>(&mut self, route: SseRoute<F>) -> std::result::Result<&mut Self, AppError>
    where
        F: SseProducerFactory,
    {
        self.connections.push(Box::new(move |builder: &mut RouterBuilder| {
            builder.sse(route);
        }));
        Ok(self)
    }

    /// Register a gRPC service. This is a preview, which can change in any release.
    ///
    /// The settings and hooks of the server apply to its calls, authentication and rate limits included. The stream
    /// limit and the keep-alive settings of `config` belong to the connection, so every service needs the same ones.
    ///
    /// # Errors
    ///
    /// Returns an error if a service with this name is registered already. The settings are checked when the application
    /// is built, for example by [`start`](Self::start).
    #[cfg(feature = "unstable-grpc")]
    #[cfg_attr(alef, alef(skip))]
    pub fn grpc_service(
        &mut self,
        service: grpc::GrpcService,
        config: grpc::GrpcConfig,
    ) -> std::result::Result<&mut Self, AppError> {
        if self
            .grpc_services
            .iter()
            .any(|(known, _)| known.name() == service.name())
        {
            return Err(AppError::Route(format!(
                "the gRPC service {} is registered twice",
                service.name()
            )));
        }
        self.grpc_services.push((service, config));
        Ok(self)
    }

    /// Register a check that the readiness endpoint runs. It answers 503 when a check fails or takes too long.
    ///
    /// The endpoint exists only with [`ServerConfig::health`]. The client gets the name of a check that failed, and the
    /// log gets the error. The checks run at the same time, on every request for the endpoint, so a check has to be
    /// cheap.
    ///
    /// # Errors
    ///
    /// Returns an error if a check with this name is registered already.
    ///
    /// # Example
    ///
    /// ```
    /// use spikard::{App, HandlerError, HealthConfig, ServerConfig};
    ///
    /// async fn database_answers() -> Result<(), HandlerError> {
    ///     Ok(())
    /// }
    ///
    /// # fn main() -> Result<(), spikard::AppError> {
    /// let mut app = App::new().config(ServerConfig {
    ///     health: Some(HealthConfig::default()),
    ///     ..ServerConfig::default()
    /// });
    /// app.readiness_check("database", database_answers)?;
    /// # app.into_router()?;
    /// # Ok(())
    /// # }
    /// ```
    #[cfg_attr(alef, alef(skip))]
    pub fn readiness_check(
        &mut self,
        name: impl Into<String>,
        check: impl ReadinessCheck,
    ) -> std::result::Result<&mut Self, AppError> {
        let name = name.into();
        if self.readiness_checks.iter().any(|(known, _)| *known == name) {
            return Err(AppError::Server(format!(
                "the readiness check {name:?} is registered twice"
            )));
        }
        let registered_name = name.clone();
        let add_to: Registration = Box::new(move |builder: &mut RouterBuilder| {
            builder.readiness_check(registered_name, check);
        });
        self.readiness_checks.push((name, add_to));
        Ok(self)
    }

    /// Attach an existing Axum router to this application, returning ownership.
    ///
    /// The settings and hooks of the server apply to its routes, authentication and rate limits included. The routes
    /// cannot be listed in [`ServerConfig::public_routes`], because their paths are not known.
    ///
    /// The fallback of `router` is not used: the server answers an unknown path with a 404 problem. To serve
    /// another response there, for example the index of a single-page application, attach a wildcard route such
    /// as `/{*path}`.
    ///
    /// Needs the feature `unstable-axum`.
    #[cfg(feature = "unstable-axum")]
    #[must_use]
    pub fn merge_axum_router(mut self, router: AxumRouter) -> Self {
        self.attached_routers.push(router);
        self
    }

    /// Attach an Axum router using a mutable reference for incremental configuration.
    ///
    /// The settings and hooks of the server apply to its routes, authentication and rate limits included. The routes
    /// cannot be listed in [`ServerConfig::public_routes`], because their paths are not known.
    ///
    /// The fallback of `router` is not used: the server answers an unknown path with a 404 problem. To serve
    /// another response there, for example the index of a single-page application, attach a wildcard route such
    /// as `/{*path}`.
    ///
    /// Needs the feature `unstable-axum`.
    #[cfg(feature = "unstable-axum")]
    pub fn attach_axum_router(&mut self, router: AxumRouter) -> &mut Self {
        self.attached_routers.push(router);
        self
    }

    /// Build the application, with every route inside the request pipeline, without serving it.
    ///
    /// With the feature `unstable-axum`, `AppService::into_router` gives the axum router of the result.
    ///
    /// # Errors
    ///
    /// Returns an error if server or router construction fails, or if two routes have the same tool name.
    pub fn into_router(self) -> std::result::Result<AppService, AppError> {
        self.into_service().map(|(service, _)| service)
    }

    /// Decompose the application into its Axum router and server configuration.
    ///
    /// Needs the feature `unstable-axum`.
    ///
    /// # Errors
    ///
    /// Returns an error if router construction fails, or if two routes have the same tool name.
    #[cfg(feature = "unstable-axum")]
    pub fn into_router_and_config(self) -> std::result::Result<(axum::Router, ServerConfig), AppError> {
        let (service, config) = self.into_service()?;
        Ok((service.into_router(), config))
    }

    /// Run the HTTP server using the configured routes.
    ///
    /// Emits one `info` event, `server started`, with the bound address, the port and
    /// `route_count`. An SSE route, a WebSocket route and an attached Axum router count as one
    /// route each. The application installs the `tracing` subscriber; without one the event is
    /// discarded.
    ///
    /// SIGINT and SIGTERM stop the server, unless [`ServerConfig::handle_signals`] is off.
    ///
    /// # Errors
    ///
    /// Returns an error if server construction or execution fails, or if two routes have the same tool name.
    pub async fn run(self) -> std::result::Result<(), AppError> {
        let (service, _) = self.into_service()?;
        Server::run(service).await.map_err(|error| server_error(&error))
    }

    /// Start the server and return its handle once it listens.
    ///
    /// The server runs in a task of its own until the handle stops it. It does not react to signals. It logs like
    /// [`App::run`].
    ///
    /// # Errors
    ///
    /// Returns an error if server construction fails, if two routes have the same tool name, or if the server cannot
    /// listen on the configured address.
    ///
    /// # Example
    ///
    /// ```
    /// use spikard::{App, ServerConfig};
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// let config = ServerConfig::builder().port(0).build()?;
    /// let server = App::new().config(config).start().await?;
    ///
    /// assert_ne!(server.local_addr().port(), 0, "the system assigned a port");
    /// server.shutdown().await?;
    /// # Ok(())
    /// # }
    /// ```
    #[cfg_attr(alef, alef(skip))]
    pub async fn start(self) -> std::result::Result<ServerHandle, AppError> {
        let (service, _) = self.into_service()?;
        Server::start(service).await.map_err(|error| server_error(&error))
    }

    /// Hand every route to one builder, so that the whole pipeline applies to each of them.
    fn into_service(self) -> std::result::Result<(AppService, ServerConfig), AppError> {
        let Self {
            mut config,
            routes,
            metadata,
            connections,
            readiness_checks,
            attached_routers,
            #[cfg(feature = "unstable-grpc")]
            grpc_services,
            hooks,
            ..
        } = self;
        check_tools(&config, &routes)?;
        if !hooks.is_empty() {
            append_hooks(Arc::make_mut(config.lifecycle_hooks.get_or_insert_default()), &hooks);
        }

        let mut builder = RouterBuilder::new(config.clone());
        for ((route, handler), metadata) in routes.into_iter().zip(metadata) {
            builder
                .route(route, metadata, handler)
                .map_err(|error| AppError::Server(error.to_string()))?;
        }
        for add_to in connections {
            add_to(&mut builder);
        }
        for (_, add_to) in readiness_checks {
            add_to(&mut builder);
        }
        for router in attached_routers {
            builder.attach(router);
        }
        #[cfg(feature = "unstable-grpc")]
        for (service, config) in grpc_services {
            builder.grpc(service, config);
        }
        let service = builder.build().map_err(|error| AppError::Server(error.to_string()))?;
        Ok((service, config))
    }
}

/// Keep the cause, such as an address that is in use, because [`AppError`] holds text only.
fn server_error(error: &ServerError) -> AppError {
    AppError::Server(
        std::error::Error::source(error).map_or_else(|| error.to_string(), |cause| format!("{error}: {cause}")),
    )
}

/// Add the hooks of `added` after those that `hooks` already has.
fn append_hooks(hooks: &mut LifecycleHooks, added: &LifecycleHooks) {
    for hook in added.on_request_hooks() {
        hooks.add_on_request(Arc::clone(hook));
    }
    for hook in added.pre_validation_hooks() {
        hooks.add_pre_validation(Arc::clone(hook));
    }
    for hook in added.pre_handler_hooks() {
        hooks.add_pre_handler(Arc::clone(hook));
    }
    for hook in added.on_response_hooks() {
        hooks.add_on_response(Arc::clone(hook));
    }
    for hook in added.on_error_hooks() {
        hooks.add_on_error(Arc::clone(hook));
    }
}

/// Derive the tool of `route`. `None` if the route is not a tool.
fn route_tool(
    route: &Route,
    server_api_key: Option<&ApiKeyConfig>,
) -> Option<std::result::Result<RouteTool, ToolError>> {
    let info = route.tool.as_ref()?;
    let api_keys: Vec<&ApiKeyConfig> = server_api_key.into_iter().chain(route.api_key_auth.as_ref()).collect();
    let headers: Vec<String> = api_keys
        .iter()
        .map(|config| config.effective_header_name().to_ascii_lowercase())
        .collect();
    let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
    let query: Vec<&str> = api_keys
        .iter()
        .filter_map(|config| config.query_parameter.as_deref())
        .collect();
    Some(RouteTool::from_route(route, info, &headers, &query))
}

/// Check the tool metadata of a route on its own.
///
/// The API key names of the server are not known yet, because [`App::config`] can follow the route.
/// [`check_tools`] repeats the check with them.
fn check_tool(route: &Route) -> std::result::Result<(), AppError> {
    route_tool(route, None)
        .transpose()
        .map(drop)
        .map_err(|error| AppError::Route(error.to_string()))
}

/// Check the tools of all routes together: each one with the API key names of the server, and that no two have the
/// same name.
fn check_tools(config: &ServerConfig, routes: &[(Route, Arc<dyn Handler>)]) -> std::result::Result<(), AppError> {
    let failure = |error: ToolError| AppError::Server(error.to_string());
    let tools = routes
        .iter()
        .filter_map(|(route, _)| route_tool(route, config.api_key_auth.as_ref()))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(failure)?;
    tool_definitions(&tools).map(drop).map_err(failure)
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

/// Builder for defining a route.
#[derive(Clone)]
#[non_exhaustive]
pub struct RouteBuilder {
    method: Method,
    path: String,
    handler_name: String,
    request_schema: Option<serde_json::Value>,
    response_schema: Option<serde_json::Value>,
    parameter_schema: Option<serde_json::Value>,
    file_params: Option<serde_json::Value>,
    cors: Option<CorsConfig>,
    compression: Option<CompressionConfig>,
    body_limit: Option<usize>,
    multipart: Option<MultipartConfig>,
    request_timeout_secs: Option<u64>,
    stream_idle_timeout_ms: Option<u64>,
    rate_limit: Option<RateLimitConfig>,
    request_id: Option<bool>,
    jwt_auth: Option<JwtConfig>,
    api_key_auth: Option<ApiKeyConfig>,
    authorization: Option<AuthorizationConfig>,
    lifecycle_hooks: Option<LifecycleHooksConfig>,
    jsonrpc_method: Option<JsonRpcMethodInfo>,
    openrpc_spec: Option<serde_json::Value>,
    tool: Option<ToolInfo>,
    is_async: bool,
    handler_dependencies: Option<Vec<String>>,
    /// The first schema that could not be serialized. [`App::route`] returns it.
    schema_error: Option<String>,
}

impl RouteBuilder {
    /// Create a new builder for the provided HTTP method and path.
    #[must_use]
    pub fn new(method: Method, path: impl Into<String>) -> Self {
        let path = path.into();
        let handler_name = default_handler_name(&method, &path);
        Self {
            method,
            path,
            handler_name,
            request_schema: None,
            response_schema: None,
            parameter_schema: None,
            file_params: None,
            cors: None,
            compression: None,
            body_limit: None,
            multipart: None,
            request_timeout_secs: None,
            stream_idle_timeout_ms: None,
            rate_limit: None,
            request_id: None,
            jwt_auth: None,
            api_key_auth: None,
            authorization: None,
            lifecycle_hooks: None,
            jsonrpc_method: None,
            openrpc_spec: None,
            tool: None,
            is_async: true,
            handler_dependencies: None,
            schema_error: None,
        }
    }

    /// Assign an explicit handler name.
    #[must_use]
    pub fn handler_name(mut self, name: impl Into<String>) -> Self {
        self.handler_name = name.into();
        self
    }

    /// Attach a request body schema derived from the provided DTO type.
    ///
    /// A schema that cannot be serialized to JSON is an error of [`App::route`].
    ///
    /// Needs the feature `unstable-schemars`.
    #[cfg(feature = "unstable-schemars")]
    #[must_use]
    pub fn request_body<T: JsonSchema>(mut self) -> Self {
        self.request_schema = self.serialized("request body", schema_for::<T>());
        self
    }

    /// Attach a response body schema derived from the provided DTO type.
    ///
    /// A schema that cannot be serialized to JSON is an error of [`App::route`].
    ///
    /// Needs the feature `unstable-schemars`.
    #[cfg(feature = "unstable-schemars")]
    #[must_use]
    pub fn response_body<T: JsonSchema>(mut self) -> Self {
        self.response_schema = self.serialized("response body", schema_for::<T>());
        self
    }

    /// Attach request parameter schema derived from the provided DTO type.
    ///
    /// A schema that cannot be serialized to JSON is an error of [`App::route`].
    ///
    /// Needs the feature `unstable-schemars`.
    #[cfg(feature = "unstable-schemars")]
    #[must_use]
    pub fn params<T: JsonSchema>(mut self) -> Self {
        self.parameter_schema = self.serialized("request parameters", schema_for::<T>());
        self
    }

    /// Provide a raw JSON schema for the request body.
    #[must_use]
    pub fn request_schema_json(mut self, schema: serde_json::Value) -> Self {
        self.request_schema = Some(schema);
        self
    }

    /// Provide a raw JSON schema for the response body.
    #[must_use]
    pub fn response_schema_json(mut self, schema: serde_json::Value) -> Self {
        self.response_schema = Some(schema);
        self
    }

    /// Provide a raw JSON schema for request parameters.
    #[must_use]
    pub fn params_schema_json(mut self, schema: serde_json::Value) -> Self {
        self.parameter_schema = Some(schema);
        self
    }

    /// Provide multipart file parameter configuration.
    #[must_use]
    pub fn file_params_json(mut self, schema: serde_json::Value) -> Self {
        self.file_params = Some(schema);
        self
    }

    /// Attach a CORS configuration for this route.
    #[must_use]
    pub fn cors(mut self, cors: CorsConfig) -> Self {
        self.cors = Some(cors);
        self
    }

    /// Attach a compression configuration for this route.
    #[must_use]
    pub const fn compression(mut self, compression: CompressionConfig) -> Self {
        self.compression = Some(compression);
        self
    }

    /// Attach a per-route maximum request body size in bytes, overriding the server-global default. 0 turns the limit off.
    #[must_use]
    pub const fn body_limit(mut self, max_bytes: usize) -> Self {
        self.body_limit = Some(max_bytes);
        self
    }

    /// Attach per-route limits for `multipart/form-data` bodies. A limit that is `None` inherits the
    /// server-global one.
    #[must_use]
    pub const fn multipart(mut self, multipart: MultipartConfig) -> Self {
        self.multipart = Some(multipart);
        self
    }

    /// Attach a per-route request timeout in seconds, overriding the server-global default. 0 turns the limit off.
    #[must_use]
    pub const fn request_timeout(mut self, seconds: u64) -> Self {
        self.request_timeout_secs = Some(seconds);
        self
    }

    /// Attach the milliseconds that a response stream of this route may stay silent, overriding the server-global
    /// default. 0 turns the limit off.
    #[must_use]
    pub const fn stream_idle_timeout_ms(mut self, millis: u64) -> Self {
        self.stream_idle_timeout_ms = Some(millis);
        self
    }

    /// Attach a per-route rate limiting configuration, overriding the server-global default.
    #[must_use]
    pub const fn rate_limit(mut self, rate_limit: RateLimitConfig) -> Self {
        self.rate_limit = Some(rate_limit);
        self
    }

    /// Force per-route request-id generation on or off, overriding the server-global default.
    ///
    /// Takes a plain `bool` rather than [`RequestIdConfig`] directly: the wire/metadata type had
    /// to become a struct to represent `{"enabled": false}` (see `RequestIdConfig`'s docs), but
    /// this builder is the ergonomic call site (`.request_id(true)`), so it keeps accepting a bool
    /// and wraps it into `RequestIdConfig` internally in `into_metadata`.
    #[must_use]
    pub const fn request_id(mut self, enabled: bool) -> Self {
        self.request_id = Some(enabled);
        self
    }

    /// Require JWT authentication for this route.
    #[must_use]
    pub fn jwt_auth(mut self, config: JwtConfig) -> Self {
        self.jwt_auth = Some(config);
        self
    }

    /// Require API key authentication for this route.
    #[must_use]
    pub fn api_key_auth(mut self, config: ApiKeyConfig) -> Self {
        self.api_key_auth = Some(config);
        self
    }

    /// Attach a roles/scopes/permissions authorization requirement for this route.
    #[must_use]
    pub fn authorization(mut self, config: AuthorizationConfig) -> Self {
        self.authorization = Some(config);
        self
    }

    /// Name hooks of the server that this route relies on.
    ///
    /// The hooks of the server run on every route, in the order of registration, and a hook that is named here still
    /// runs once. A name that is not registered for its phase is an error when the router is built.
    #[must_use]
    pub fn lifecycle_hooks(mut self, hooks: LifecycleHooksConfig) -> Self {
        self.lifecycle_hooks = Some(hooks);
        self
    }

    /// Expose this route as a JSON-RPC method.
    #[must_use]
    pub fn jsonrpc_method(mut self, info: JsonRpcMethodInfo) -> Self {
        self.jsonrpc_method = Some(info);
        self
    }

    /// Attach a literal `OpenRPC` method spec document for this route, overriding
    /// auto-derivation from the [`Self::jsonrpc_method`] metadata when present.
    #[must_use]
    pub fn openrpc_spec(mut self, spec: serde_json::Value) -> Self {
        self.openrpc_spec = Some(spec);
        self
    }

    /// Expose this route as a tool that an agent can call.
    ///
    /// [`App::route`] checks the metadata and derives the tool's schemas from the schemas of the route. A route
    /// without this call is in no tool listing.
    #[must_use]
    pub fn tool(mut self, tool: ToolInfo) -> Self {
        self.tool = Some(tool);
        self
    }

    /// Mark the route as synchronous.
    #[must_use]
    pub const fn sync(mut self) -> Self {
        self.is_async = false;
        self
    }

    /// Declare the dependency keys that must be resolved before this handler runs.
    #[must_use]
    pub fn handler_dependencies(mut self, dependencies: Vec<String>) -> Self {
        self.handler_dependencies = Some(dependencies);
        self
    }

    /// Keep the failure of a schema that could not be serialized, so that the route is not registered without it.
    #[cfg(feature = "unstable-schemars")]
    fn serialized(&mut self, part: &str, schema: serde_json::Result<serde_json::Value>) -> Option<serde_json::Value> {
        schema
            .map_err(|error| {
                self.schema_error
                    .get_or_insert_with(|| format!("cannot serialize the JSON schema of the {part}: {error}"));
            })
            .ok()
    }

    fn into_metadata(self) -> std::result::Result<RouteMetadata, AppError> {
        if let Some(error) = self.schema_error {
            return Err(AppError::Route(error));
        }
        let jsonrpc_method = self
            .jsonrpc_method
            .map(serde_json::to_value)
            .transpose()
            .map_err(|error| AppError::Route(format!("cannot serialize the JSON-RPC method: {error}")))?;

        Ok(RouteMetadata {
            method: self.method.to_string(),
            path: self.path,
            handler_name: self.handler_name,
            request_schema: self.request_schema,
            response_schema: self.response_schema,
            parameter_schema: self.parameter_schema,
            file_params: self.file_params,
            is_async: self.is_async,
            cors: self.cors,
            compression: self.compression,
            body_limit: self.body_limit,
            multipart: self.multipart,
            request_timeout_secs: self.request_timeout_secs,
            stream_idle_timeout_ms: self.stream_idle_timeout_ms,
            rate_limit: self.rate_limit,
            request_id: self.request_id.map(RequestIdConfig::from),
            jwt_auth: self.jwt_auth,
            api_key_auth: self.api_key_auth,
            authorization: self.authorization,
            lifecycle_hooks: self.lifecycle_hooks,
            body_param_name: None,
            handler_dependencies: self.handler_dependencies,
            jsonrpc_method,
            openrpc_spec: self.openrpc_spec,
            tool: self.tool,
            static_response: None,
        })
    }
}

macro_rules! http_method {
    (
        $(#[$meta:meta])*
        $name:ident,
        $method:expr
    ) => {
        $(#[$meta])*
        pub fn $name(path: impl Into<String>) -> RouteBuilder {
            RouteBuilder::new($method, path)
        }
    };
}

http_method!(
    /// Convenience helper for building a GET route.
    get,
    Method::Get
);

http_method!(
    /// Convenience helper for building a POST route.
    post,
    Method::Post
);

http_method!(
    /// Convenience helper for building a PUT route.
    put,
    Method::Put
);

http_method!(
    /// Convenience helper for building a PATCH route.
    patch,
    Method::Patch
);

http_method!(
    /// Convenience helper for building a DELETE route.
    delete,
    Method::Delete
);

http_method!(
    /// Convenience helper for building a HEAD route.
    head,
    Method::Head
);

http_method!(
    /// Convenience helper for building an OPTIONS route.
    options,
    Method::Options
);

fn default_handler_name(method: &Method, path: &str) -> String {
    let prefix = method.as_str().to_lowercase();
    let suffix = sanitize_identifier(path);
    format!("{prefix}_{suffix}")
}

fn sanitize_identifier(input: &str) -> String {
    let mut ident = input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect::<String>();
    while ident.contains("__") {
        ident = ident.replace("__", "_");
    }
    ident.trim_matches('_').to_string()
}

#[cfg(feature = "unstable-schemars")]
fn schema_for<T: JsonSchema>() -> serde_json::Result<serde_json::Value> {
    schema_value(schemars::schema_for!(T))
}

/// Serialize a root schema, and take the schema out of a document that wraps it.
#[cfg(feature = "unstable-schemars")]
fn schema_value(root: impl serde::Serialize) -> serde_json::Result<serde_json::Value> {
    let value = serde_json::to_value(root)?;
    Ok(value.get("schema").cloned().unwrap_or(value))
}

/// Error type for application builder operations.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AppError {
    /// Route registration failed.
    #[error("Failed to register route: {0}")]
    Route(String),
    /// Server/router construction failed.
    #[error("Failed to build server: {0}")]
    Server(String),
    /// Failed to extract DTO from the request context.
    #[error("Failed to decode payload: {0}")]
    Decode(#[from] DecodeError),
}

/// Why a handler could not read a part of the request as the type it asked for.
///
/// As the error of a handler, it answers:
///
/// | Cause | Status |
/// | --- | --- |
/// | The body is malformed JSON | 400 |
/// | The request declares a content type that is not JSON | 415 |
/// | The body, the query or the path is well formed but does not match the type | 422 |
/// | The server has not read the body | 500 |
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum DecodeError {
    /// The body could not be read as the requested type.
    #[error(transparent)]
    Body(#[from] BodyError),
    /// The query parameters do not match the requested type.
    #[error("the query parameters do not match the expected type: {message}")]
    Query {
        /// What did not match
        message: String,
    },
    /// The path parameters do not match the requested type.
    #[error("the path parameters do not match the expected type: {message}")]
    Path {
        /// What did not match
        message: String,
    },
}

impl From<DecodeError> for HandlerError {
    fn from(error: DecodeError) -> Self {
        match error {
            DecodeError::Body(error) => error.into(),
            DecodeError::Query { .. } => Self::type_mismatch("query", error.to_string()),
            DecodeError::Path { .. } => Self::type_mismatch("path", error.to_string()),
        }
    }
}

impl From<AppError> for HandlerError {
    fn from(err: AppError) -> Self {
        match err {
            AppError::Decode(error) => error.into(),
            err => Self::internal(err),
        }
    }
}

/// The request that a handler receives.
#[non_exhaustive]
pub struct RequestContext {
    data: RequestData,
}

impl RequestContext {
    const fn new(data: RequestData) -> Self {
        Self { data }
    }

    /// Borrow the request: its method, URI, headers, extensions and body.
    #[must_use]
    pub const fn data(&self) -> &RequestData {
        &self.data
    }

    /// The verified JWT claims, if the server or the route authenticates with a JWT.
    #[must_use]
    pub fn claims(&self) -> Option<&Claims> {
        self.data.claims()
    }

    /// Deserialize the JSON request body into the provided type.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::Decode`] with the [`BodyError`]. Returned from a handler, it answers 400 for malformed
    /// JSON, 415 for another content type than JSON and 422 for JSON that does not match the type.
    pub fn json<T: DeserializeOwned>(&self) -> std::result::Result<T, AppError> {
        self.data.json_as().map_err(|error| DecodeError::Body(error).into())
    }

    /// Deserialize query parameters into the provided type.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::Decode`] if the query parameters do not match the provided type. Returned from a handler,
    /// it answers 422.
    pub fn query<T: DeserializeOwned>(&self) -> std::result::Result<T, AppError> {
        T::deserialize(self.data.query()).map_err(|error| {
            DecodeError::Query {
                message: error.to_string(),
            }
            .into()
        })
    }

    /// Borrow the parsed query parameters as JSON.
    #[must_use]
    pub fn query_value(&self) -> &serde_json::Value {
        self.data.query()
    }

    /// Borrow the raw query parameter map (string inputs as received on the wire).
    #[must_use]
    pub fn raw_query_params(&self) -> &HashMap<String, Vec<String>> {
        self.data.raw_query()
    }

    /// Extract typed path parameters into the provided type.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::Decode`] if the path parameters do not match the provided type. Returned from a handler,
    /// it answers 422.
    pub fn path<T: DeserializeOwned>(&self) -> std::result::Result<T, AppError> {
        let mismatch = |error: serde_json::Error| {
            AppError::Decode(DecodeError::Path {
                message: error.to_string(),
            })
        };
        let value = serde_json::to_value(self.data.path_params()).map_err(mismatch)?;
        serde_json::from_value(value).map_err(mismatch)
    }

    /// Borrow the raw path parameter map.
    #[must_use]
    pub fn path_params(&self) -> &HashMap<String, String> {
        self.data.path_params()
    }

    /// Extract a raw path parameter by name.
    #[must_use]
    pub fn path_param(&self, name: &str) -> Option<&str> {
        self.data.path_params().get(name).map(String::as_str)
    }

    /// Return the first value of a header (case-insensitive), or `None` if it is not visible ASCII.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.data.header(name).and_then(|value| value.to_str().ok())
    }

    /// Borrow the headers.
    #[must_use]
    pub fn headers_map(&self) -> &HeaderMap {
        self.data.headers()
    }

    /// Return a cookie value.
    #[must_use]
    pub fn cookie(&self, name: &str) -> Option<&str> {
        self.data.cookie(name)
    }

    /// Borrow the cookies map.
    #[must_use]
    pub fn cookies_map(&self) -> &HashMap<String, String> {
        self.data.cookies()
    }

    /// Borrow the parsed JSON request body, which is `null` for an empty body.
    ///
    /// # Errors
    ///
    /// Returns an error if the request declares another content type than JSON, or if the body is not valid JSON.
    pub fn body_value(&self) -> std::result::Result<&serde_json::Value, BodyError> {
        self.data.json()
    }

    /// Borrow the dependencies resolved for this request, if the route declares any.
    #[must_use]
    pub fn dependencies(&self) -> Option<&di::ResolvedDependencies> {
        self.data.dependencies()
    }

    /// Return the HTTP method.
    #[must_use]
    pub fn method(&self) -> &str {
        self.data.method().as_str()
    }

    /// Return the request path.
    #[must_use]
    pub fn path_str(&self) -> &str {
        self.data.path()
    }
}

/// Convert user-facing handler functions into the low-level `Handler` trait.
pub trait IntoHandler {
    /// Convert this value into a shared request handler.
    fn into_handler(self) -> Arc<dyn Handler>;
}

impl<F, Fut> IntoHandler for F
where
    F: Send + Sync + 'static + Fn(RequestContext) -> Fut,
    Fut: Future<Output = HandlerResult> + Send + 'static,
{
    fn into_handler(self) -> Arc<dyn Handler> {
        Arc::new(FnHandler { inner: self })
    }
}

impl IntoHandler for Arc<dyn Handler> {
    fn into_handler(self) -> Arc<dyn Handler> {
        self
    }
}

struct FnHandler<F> {
    inner: F,
}

impl<F, Fut> Handler for FnHandler<F>
where
    F: Send + Sync + 'static + Fn(RequestContext) -> Fut,
    Fut: Future<Output = HandlerResult> + Send + 'static,
{
    fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin((self.inner)(RequestContext::new(request)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
    use serde::{Deserialize, Serialize};
    use serde_json::json;
    use tower::util::ServiceExt;

    #[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
    struct Greeting {
        message: String,
    }

    #[test]
    fn sanitize_identifier_handles_complex_path() {
        assert_eq!(
            sanitize_identifier("/api/v2/{resource}-{id}/action"),
            "api_v2_resource_id_action"
        );
    }

    #[cfg(feature = "unstable-grpc")]
    #[test]
    fn a_grpc_service_is_registered_once() {
        let service = || grpc::GrpcService::new("shop.v1.Orders").expect("a valid name");
        let mut app = App::new();
        app.grpc_service(service(), grpc::GrpcConfig::default())
            .expect("a new service");

        let error = app
            .grpc_service(service(), grpc::GrpcConfig::default())
            .err()
            .expect("the name is taken");

        assert_eq!(
            error.to_string(),
            "Failed to register route: the gRPC service shop.v1.Orders is registered twice"
        );
    }

    #[cfg(feature = "unstable-grpc")]
    #[test]
    fn the_settings_of_a_grpc_service_are_checked_when_the_application_is_built() {
        let service = grpc::GrpcService::new("shop.v1.Orders").expect("a valid name");
        let config = grpc::GrpcConfig {
            max_concurrent_streams: 0,
            ..grpc::GrpcConfig::default()
        };
        let mut app = App::new();
        app.grpc_service(service, config).expect("a new service");

        let error = app.into_router().expect_err("no call is possible");

        assert!(error.to_string().contains("grpc.max_concurrent_streams"), "{error}");
    }

    #[test]
    fn default_handler_name_includes_method_prefix() {
        assert_eq!(default_handler_name(&Method::Get, "/items/{id}"), "get_items_id");
        assert_eq!(default_handler_name(&Method::Post, "items"), "post_items");
    }

    #[test]
    fn schema_for_returns_embedded_schema_object() {
        #[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
        struct Payload {
            message: String,
        }

        let schema = schema_for::<Payload>().expect("the schema serializes");
        assert!(schema.is_object());
        assert_eq!(schema.get("type").and_then(|v| v.as_str()), Some("object"));
        assert!(schema.get("properties").is_some());
    }

    /// `schemars` keeps a schema as a JSON value, which always serializes, so no type can make `schema_for` fail.
    struct Unserializable;

    impl Serialize for Unserializable {
        fn serialize<S: serde::Serializer>(&self, _serializer: S) -> std::result::Result<S::Ok, S::Error> {
            Err(serde::ser::Error::custom("no JSON form"))
        }
    }

    #[test]
    fn a_schema_that_does_not_serialize_is_an_error_at_registration() {
        let mut builder = post("/orders");
        builder.request_schema = builder.serialized("request body", schema_value(Unserializable));
        let mut app = App::new();

        let error = app
            .route(builder, |_: RequestContext| async {
                Ok(HttpResponse::text("unvalidated"))
            })
            .err()
            .expect("the route is not registered");

        assert_eq!(
            error.to_string(),
            "Failed to register route: cannot serialize the JSON schema of the request body: no JSON form"
        );
        assert!(app.routes.is_empty());
    }

    #[tokio::test]
    async fn head_and_options_helpers_register_their_method() {
        let mut app = App::new();
        for route in [head("/items"), options("/items")] {
            app.route(route, |_: RequestContext| async { Ok(HttpResponse::text("ok")) })
                .expect("route");
        }
        let router = app.into_router().expect("router").into_router();

        for method in [axum::http::Method::HEAD, axum::http::Method::OPTIONS] {
            let request = Request::builder()
                .method(method.clone())
                .uri("/items")
                .body(Body::empty())
                .expect("request");
            let response = router.clone().oneshot(request).await.expect("response");

            assert_eq!(response.status(), StatusCode::OK, "{method}");
        }
    }

    #[test]
    fn route_builder_sets_defaults_and_metadata() {
        let builder = post("items").sync();
        let meta = builder.into_metadata().expect("metadata");
        assert_eq!(meta.method, "POST");
        assert_eq!(meta.path, "items");
        assert_eq!(meta.handler_name, "post_items");
        assert!(!meta.is_async);
        assert!(meta.request_schema.is_none());
        assert!(meta.response_schema.is_none());
    }

    #[test]
    fn route_builder_defaults_new_middleware_fields_to_none() {
        let meta = get("items").into_metadata().expect("metadata");
        assert!(meta.rate_limit.is_none());
        assert!(meta.request_id.is_none());
        assert!(meta.jwt_auth.is_none());
        assert!(meta.api_key_auth.is_none());
        assert!(meta.authorization.is_none());
        assert!(meta.lifecycle_hooks.is_none());
        assert!(meta.jsonrpc_method.is_none());
        assert!(meta.openrpc_spec.is_none());
        assert!(meta.tool.is_none());
    }

    #[test]
    fn route_builder_rate_limit_and_request_id_populate_metadata() {
        let meta = get("items")
            .rate_limit(RateLimitConfig::per_second(42).with_burst(7))
            .request_id(true)
            .into_metadata()
            .expect("metadata");

        assert_eq!(meta.rate_limit, Some(RateLimitConfig::per_second(42).with_burst(7)));
        assert_eq!(meta.request_id, Some(RequestIdConfig { enabled: true }));
    }

    #[test]
    fn route_builder_jwt_and_api_key_auth_setters_populate_typed_metadata() {
        let meta = get("items")
            .jwt_auth(JwtConfig::from_secret("s3cr3t").with_algorithm(JwtAlgorithm::Hs512))
            .api_key_auth(ApiKeyConfig::from_keys(["k1"]))
            .into_metadata()
            .expect("metadata");

        let jwt_auth = meta.jwt_auth.expect("jwt_auth is set");
        assert_eq!(jwt_auth.algorithm, JwtAlgorithm::Hs512);
        assert!(matches!(jwt_auth.key, Some(JwtKeySource::Secret { secret }) if secret.expose_secret() == "s3cr3t"));
        let api_key_auth = meta.api_key_auth.expect("api_key_auth is set");
        let keys: Vec<&str> = api_key_auth.keys.iter().map(SecretString::expose_secret).collect();
        assert_eq!(keys, ["k1"]);
    }

    #[test]
    fn route_builder_authorization_and_lifecycle_hooks_setters_populate_typed_metadata() {
        let authorization = AuthorizationConfig {
            required_roles: vec!["admin".to_string()],
            ..Default::default()
        };
        let lifecycle_hooks = LifecycleHooksConfig {
            on_request: vec![LifecycleHookRef {
                name: "audit_log".to_string(),
                handler: "run_audit_log".to_string(),
                dependencies: vec![],
                config: None,
                ..Default::default()
            }],
            ..Default::default()
        };
        let meta = get("items")
            .authorization(authorization.clone())
            .lifecycle_hooks(lifecycle_hooks.clone())
            .into_metadata()
            .expect("metadata");

        assert_eq!(meta.authorization, Some(authorization));
        assert_eq!(meta.lifecycle_hooks, Some(lifecycle_hooks));
    }

    #[test]
    fn route_builder_jsonrpc_method_setter_overrides_none_default() {
        let info = JsonRpcMethodInfo {
            method_name: "user.create".to_string(),
            description: None,
            params_schema: None,
            result_schema: None,
            deprecated: false,
            tags: vec![],
        };
        let meta = post("items").jsonrpc_method(info).into_metadata().expect("metadata");

        let stored = meta.jsonrpc_method.as_ref().unwrap();
        assert_eq!(stored.get("method_name").and_then(|v| v.as_str()), Some("user.create"));
    }

    #[test]
    fn route_builder_openrpc_spec_accepts_literal_document() {
        let spec = json!({ "name": "user.create", "params": [] });
        let meta = post("items")
            .openrpc_spec(spec.clone())
            .into_metadata()
            .expect("metadata");
        assert_eq!(meta.openrpc_spec, Some(spec));
    }

    #[test]
    fn route_builder_tool_setter_populates_metadata() {
        let info = ToolInfo::new("get_item", "Return one item by ID.").idempotent(false);
        let meta = get("/items/{id}").tool(info.clone()).into_metadata().expect("metadata");
        assert_eq!(meta.tool, Some(info));
    }

    #[test]
    fn a_decode_error_has_the_status_of_its_cause() {
        let message = || "missing field `id`".to_string();
        for (cause, status) in [
            (DecodeError::Body(BodyError::NotRead), 500),
            (DecodeError::Body(BodyError::NotJson { content_type: None }), 415),
            (DecodeError::Body(BodyError::InvalidJson { line: 1, column: 2 }), 400),
            (DecodeError::Body(BodyError::Deserialize { message: message() }), 422),
            (DecodeError::Query { message: message() }, 422),
            (DecodeError::Path { message: message() }, 422),
        ] {
            let name = format!("{cause:?}");
            let error = HandlerError::from(AppError::Decode(cause));

            assert_eq!(error.status().as_u16(), status, "{name}");
        }
    }

    #[test]
    fn another_app_error_is_a_500_that_hides_its_message() {
        let error = HandlerError::from(AppError::Server("bad bind".to_string()));

        assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            error.to_problem().detail.as_deref(),
            Some("The server failed to process the request")
        );
    }

    #[tokio::test]
    async fn registers_route_with_schema() {
        let mut app = App::new();
        app.route(
            post("/hello").request_body::<Greeting>().response_body::<Greeting>(),
            |ctx: RequestContext| async move {
                let body: Greeting = ctx.json()?;
                HttpResponse::json_from(&body).map_err(HandlerError::internal)
            },
        )
        .unwrap();

        assert_eq!(app.metadata.len(), 1);
        let meta = &app.metadata[0];
        assert!(meta.request_schema.is_some());
        assert!(meta.response_schema.is_some());
        assert!(meta.parameter_schema.is_none());
    }

    #[test]
    fn request_context_extracts_and_accesses_all_fields() {
        let data = RequestData::builder(axum::http::Method::POST, axum::http::Uri::from_static("/users/123"))
            .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
            .header(AUTHORIZATION, HeaderValue::from_static("Bearer token123"))
            .cookies(HashMap::from([("session_id".to_string(), "abc123".to_string())]))
            .path_params(HashMap::from([("id".to_string(), "123".to_string())]))
            .build();

        let ctx = RequestContext::new(data);

        assert_eq!(ctx.header("content-type"), Some("application/json"));
        assert_eq!(ctx.header("Content-Type"), Some("application/json"));
        assert_eq!(ctx.header("authorization"), Some("Bearer token123"));

        assert_eq!(ctx.cookie("session_id"), Some("abc123"));
        assert_eq!(ctx.cookie("nonexistent"), None);

        assert_eq!(ctx.path_param("id"), Some("123"));
        assert_eq!(ctx.path_param("missing"), None);

        assert_eq!(ctx.method(), "POST");
        assert_eq!(ctx.path_str(), "/users/123");
    }

    struct EchoWebSocket;

    impl WebSocketHandler for EchoWebSocket {
        async fn on_message(
            &mut self,
            socket: &WebSocketSender,
            message: WebSocketPayload,
        ) -> Result<(), HandlerError> {
            socket.send(message).await.map_err(HandlerError::internal)
        }
    }

    #[tokio::test]
    async fn websocket_routes_are_registered() {
        let mut app = App::new();
        app.websocket("/ws", |_: WebSocketContext| async { Ok(EchoWebSocket) })
            .unwrap();
        let router = app.into_router().unwrap().into_router();
        let request = Request::builder()
            .uri("http://localhost/ws")
            .header("connection", "Upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            .body(Body::empty())
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        assert!(
            response.status() == StatusCode::SWITCHING_PROTOCOLS || response.status() == StatusCode::UPGRADE_REQUIRED
        );
    }

    struct DummyProducer;

    impl SseEventProducer for DummyProducer {
        async fn next_event(&mut self) -> Option<SseEvent> {
            Some(SseEvent::new(json!({
                "message": "hello"
            })))
        }
    }

    #[test]
    fn an_app_can_move_to_another_thread() {
        const fn sendable<T: Send + Sync>() {}
        sendable::<App>();
    }

    #[tokio::test]
    async fn sse_routes_are_registered() {
        let mut app = App::new();
        app.sse("/events", |_: SseContext| async { Ok(DummyProducer) }).unwrap();
        let router = app.into_router().unwrap().into_router();
        let request = Request::builder()
            .uri("http://localhost/events")
            .body(Body::empty())
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
}
