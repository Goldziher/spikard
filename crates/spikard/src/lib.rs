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
//! The feature does not add or remove an item of this crate.

pub mod upload;
pub mod validation;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::Router as AxumRouter;
pub use axum::body::Body;
pub use axum::http::Request;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::routing::get as axum_get;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use spikard_core::{RouteTool, ToolError, di, tool_definitions};
pub use spikard_core::{ToolAnnotations, ToolDefinition, ToolInfo};
pub use spikard_graphql::{
    FullSchemaConfig, GraphQLRouteConfig, QueryMutationConfig, QueryOnlyConfig, SchemaConfig, schema_full,
    schema_query_mutation, schema_query_only,
};
#[cfg(not(target_arch = "wasm32"))]
use spikard_http::server::{Server, build_router_with_attached_routers};
pub use spikard_http::{
    ApiKeyConfig, AsyncApiConfig, AuthorizationConfig, BackgroundJobError, BackgroundJobMetadata, BackgroundTaskConfig,
    CompressionConfig, ConfigError, CorsConfig, Error as HandlerError, GrpcConfig, JsonRpcConfig, JwtAlgorithm,
    JwtConfig, JwtKeySource, LifecycleHook, LifecycleHookRef, LifecycleHooks, LifecycleHooksBuilder,
    LifecycleHooksConfig, Method, MultipartConfig, OpenApiConfig, RateLimitConfig, RateLimitKey, RequestIdConfig,
    Response, Route, RouteMetadata, SecretString, ServerConfig, SseEvent, StaticFilesConfig,
    cors::{add_cors_headers, handle_preflight, validate_cors_request},
    handler_trait::HandlerResult,
    lifecycle::{HookResult, request_hook, response_hook},
    sse::SseEventProducer,
    websocket::WebSocketHandler,
};
pub use spikard_http::{
    BodyError, ByteSender, ByteStream, Claims, ConnectionClosed, EventSender, EventStream, HandlerCapabilities,
    HandlerCapabilitiesBuilder, HttpResponse, InvalidCookie, InvalidSseField, RequestDataBuilder, ResponseBody,
    SameSite, SetCookie, StreamError, TrySendError,
};
pub use spikard_http::{FrameOptions, HstsConfig, ReferrerPolicy, SecurityHeadersConfig};
pub use spikard_http::{JsonRpcMethodInfo, ProblemCode, ProblemDetails, ProblemFieldError};
pub use spikard_http::{RequestData, handler_trait::Handler};
use spikard_http::{
    SchemaRegistry,
    sse::{SseState, sse_handler},
    websocket::{WebSocketState, websocket_handler},
};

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

/// Spikard application builder.
pub struct App {
    config: ServerConfig,
    registry: SchemaRegistry,
    routes: Vec<(Route, Arc<dyn Handler>)>,
    metadata: Vec<RouteMetadata>,
    attached_routers: Vec<AxumRouter>,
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
            attached_routers: Vec::new(),
        }
    }

    /// Set the server configuration.
    #[must_use]
    pub fn config(mut self, config: ServerConfig) -> Self {
        self.config = config;
        self
    }

    /// Register an `on_request` lifecycle hook (runs before validation and handler dispatch).
    pub fn on_request(
        &mut self,
        hook: Arc<dyn LifecycleHook<axum::http::Request<Body>, axum::http::Response<Body>>>,
    ) -> &mut Self {
        self.ensure_lifecycle_hooks().add_on_request(hook);
        self
    }

    /// Register a `pre_validation` lifecycle hook (runs after `on_request`, before validation).
    pub fn pre_validation(
        &mut self,
        hook: Arc<dyn LifecycleHook<axum::http::Request<Body>, axum::http::Response<Body>>>,
    ) -> &mut Self {
        self.ensure_lifecycle_hooks().add_pre_validation(hook);
        self
    }

    /// Register a `pre_handler` lifecycle hook (runs after validation, before the handler).
    pub fn pre_handler(
        &mut self,
        hook: Arc<dyn LifecycleHook<axum::http::Request<Body>, axum::http::Response<Body>>>,
    ) -> &mut Self {
        self.ensure_lifecycle_hooks().add_pre_handler(hook);
        self
    }

    /// Register an `on_response` lifecycle hook (runs after a successful handler response).
    pub fn on_response(
        &mut self,
        hook: Arc<dyn LifecycleHook<axum::http::Request<Body>, axum::http::Response<Body>>>,
    ) -> &mut Self {
        self.ensure_lifecycle_hooks().add_on_response(hook);
        self
    }

    /// Register an `on_error` lifecycle hook (runs when the handler returns an error).
    pub fn on_error(
        &mut self,
        hook: Arc<dyn LifecycleHook<axum::http::Request<Body>, axum::http::Response<Body>>>,
    ) -> &mut Self {
        self.ensure_lifecycle_hooks().add_on_error(hook);
        self
    }

    /// Retrieve a mutable reference to the `LifecycleHooks`, creating it if absent.
    /// Registration always happens before `run()`, so the Arc is never shared here.
    fn ensure_lifecycle_hooks(&mut self) -> &mut LifecycleHooks {
        if self.config.lifecycle_hooks.is_none() {
            self.config.lifecycle_hooks = Some(Arc::new(LifecycleHooks::new()));
        }
        if Arc::get_mut(self.config.lifecycle_hooks.as_mut().unwrap()).is_some() {
            return Arc::get_mut(self.config.lifecycle_hooks.as_mut().unwrap()).unwrap();
        }
        let hooks = Arc::try_unwrap(self.config.lifecycle_hooks.take().unwrap())
            .unwrap_or_else(|_| panic!("lifecycle_hooks Arc is shared during App construction"));
        self.config.lifecycle_hooks = Some(Arc::new(hooks));
        Arc::get_mut(self.config.lifecycle_hooks.as_mut().unwrap()).unwrap()
    }

    /// Register a route using the provided builder and handler function.
    ///
    /// # Errors
    ///
    /// Returns an error if route construction fails, or if the route has tool metadata that is not valid or
    /// that the route cannot carry. Two routes with the same tool name are an error when the router is built.
    pub fn route<H>(&mut self, builder: RouteBuilder, handler: H) -> std::result::Result<&mut Self, AppError>
    where
        H: IntoHandler + 'static,
    {
        let mut metadata = builder.into_metadata();
        let route = Route::from_metadata(metadata.clone(), &self.registry).map_err(AppError::Route)?;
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

    /// Register a WebSocket handler for the specified path.
    pub fn websocket<H>(&mut self, path: impl Into<String>, handler: H) -> &mut Self
    where
        H: WebSocketHandler + Send + Sync + 'static,
    {
        let _ = self.websocket_with_schemas(path, handler, None, None);
        self
    }

    /// Register a WebSocket handler with optional message/response schemas.
    ///
    /// # Errors
    ///
    /// Returns an error if the WebSocket state construction fails.
    pub fn websocket_with_schemas<H>(
        &mut self,
        path: impl Into<String>,
        handler: H,
        message_schema: Option<serde_json::Value>,
        response_schema: Option<serde_json::Value>,
    ) -> std::result::Result<&mut Self, AppError>
    where
        H: WebSocketHandler + Send + Sync + 'static,
    {
        let state = if message_schema.is_some() || response_schema.is_some() {
            WebSocketState::with_schemas(handler, message_schema, response_schema).map_err(AppError::Route)?
        } else {
            WebSocketState::new(handler)
        };

        Ok(self.register_stateful_ws_route(path, state))
    }

    /// Register an SSE producer for the specified path.
    pub fn sse<P>(&mut self, path: impl Into<String>, producer: P) -> &mut Self
    where
        P: SseEventProducer + Send + Sync + 'static,
    {
        let _ = self.sse_with_schema(path, producer, None);
        self
    }

    /// Register an SSE producer with optional JSON schema.
    ///
    /// # Errors
    ///
    /// Returns an error if the SSE state construction fails.
    pub fn sse_with_schema<P>(
        &mut self,
        path: impl Into<String>,
        producer: P,
        event_schema: Option<serde_json::Value>,
    ) -> std::result::Result<&mut Self, AppError>
    where
        P: SseEventProducer + Send + Sync + 'static,
    {
        let state = if let Some(schema) = event_schema {
            SseState::with_schema(producer, Some(schema)).map_err(AppError::Route)?
        } else {
            SseState::new(producer)
        };

        Ok(self.register_stateful_sse_route(path, state))
    }

    /// Internal helper: register a WebSocket state with route normalization.
    fn register_stateful_ws_route<H: WebSocketHandler + Send + Sync + 'static>(
        &mut self,
        path: impl Into<String>,
        state: WebSocketState<H>,
    ) -> &mut Self {
        let path = normalize_path(path.into());
        let router = AxumRouter::new().route(&path, axum_get(websocket_handler::<H>).with_state(state));
        self.attached_routers.push(router);
        self
    }

    /// Internal helper: register an SSE state with route normalization.
    fn register_stateful_sse_route<P: SseEventProducer + Send + Sync + 'static>(
        &mut self,
        path: impl Into<String>,
        state: SseState<P>,
    ) -> &mut Self {
        let path = normalize_path(path.into());
        let router = AxumRouter::new().route(&path, axum_get(sse_handler::<P>).with_state(state));
        self.attached_routers.push(router);
        self
    }

    /// Attach an existing Axum router to this application, returning ownership.
    ///
    /// The server-wide middleware of [`ServerConfig`], such as authentication and rate limits, applies to its routes.
    ///
    /// The fallback of `router` is not used: the server answers an unknown path with a 404 problem. To serve
    /// another response there, for example the index of a single-page application, attach a wildcard route such
    /// as `/{*path}`.
    #[must_use]
    pub fn merge_axum_router(mut self, router: AxumRouter) -> Self {
        self.attached_routers.push(router);
        self
    }

    /// Attach an Axum router using a mutable reference for incremental configuration.
    ///
    /// The server-wide middleware of [`ServerConfig`], such as authentication and rate limits, applies to its routes.
    ///
    /// The fallback of `router` is not used: the server answers an unknown path with a 404 problem. To serve
    /// another response there, for example the index of a single-page application, attach a wildcard route such
    /// as `/{*path}`.
    pub fn attach_axum_router(&mut self, router: AxumRouter) -> &mut Self {
        self.attached_routers.push(router);
        self
    }

    /// Build the underlying Axum router.
    ///
    /// # Errors
    ///
    /// Returns an error if server or router construction fails, or if two routes have the same tool name.
    pub fn into_router(self) -> std::result::Result<axum::Router, AppError> {
        self.into_router_and_config().map(|(router, _)| router)
    }

    /// Decompose the application into its Axum router and server configuration.
    ///
    /// This is the low-level escape hatch used by the C FFI layer to start the
    /// server on a background thread while retaining the bind address from the
    /// caller-supplied [`ServerConfig`].  Prefer [`App::run`] for normal use.
    ///
    /// # Errors
    ///
    /// Returns an error if router construction fails, or if two routes have the same tool name.
    pub fn into_router_and_config(self) -> std::result::Result<(axum::Router, ServerConfig), AppError> {
        let Self {
            config,
            routes,
            metadata,
            attached_routers,
            ..
        } = self;
        check_tools(&config, &routes)?;
        let router = build_router_with_attached_routers(routes, config.clone(), metadata, attached_routers)
            .map_err(AppError::Server)?;
        Ok((router, config))
    }

    /// Run the HTTP server using the configured routes.
    ///
    /// Emits one `info` event, `server started`, with the bound address, the port and
    /// `route_count`. An attached Axum router counts as one route. The application installs the
    /// `tracing` subscriber; without one the event is discarded.
    ///
    /// # Errors
    ///
    /// Returns an error if server construction or execution fails, or if two routes have the same tool name.
    pub async fn run(self) -> std::result::Result<(), AppError> {
        let route_count = self.routes.len() + self.attached_routers.len();
        let (router, config) = self.into_router_and_config()?;
        Server::run_with_route_count(router, config, route_count)
            .await
            .map_err(|err| AppError::Server(err.to_string()))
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
        }
    }

    /// Assign an explicit handler name.
    #[must_use]
    pub fn handler_name(mut self, name: impl Into<String>) -> Self {
        self.handler_name = name.into();
        self
    }

    /// Attach a request body schema derived from the provided DTO type.
    #[must_use]
    pub fn request_body<T: JsonSchema>(mut self) -> Self {
        self.request_schema = Some(schema_for::<T>());
        self
    }

    /// Attach a response body schema derived from the provided DTO type.
    #[must_use]
    pub fn response_body<T: JsonSchema>(mut self) -> Self {
        self.response_schema = Some(schema_for::<T>());
        self
    }

    /// Attach request parameter schema derived from the provided DTO type.
    #[must_use]
    pub fn params<T: JsonSchema>(mut self) -> Self {
        self.parameter_schema = Some(schema_for::<T>());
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

    /// Attach a per-route maximum request body size in bytes, overriding the server-global default.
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

    /// Attach a per-route request timeout in seconds, overriding the server-global default.
    #[must_use]
    pub const fn request_timeout(mut self, seconds: u64) -> Self {
        self.request_timeout_secs = Some(seconds);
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

    /// Select registered lifecycle hooks to run for this route.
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

    fn into_metadata(self) -> RouteMetadata {
        let jsonrpc_method = self.jsonrpc_method.and_then(|info| serde_json::to_value(info).ok());

        RouteMetadata {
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
        }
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

fn schema_for<T: JsonSchema>() -> serde_json::Value {
    let root = schemars::schema_for!(T);
    match serde_json::to_value(root) {
        Ok(value) => value.get("schema").cloned().unwrap_or(value),
        Err(e) => {
            tracing::error!(error = %e, "failed to serialize a JSON schema; using null");
            serde_json::Value::Null
        }
    }
}

fn normalize_path(path: String) -> String {
    if path.starts_with('/') {
        path
    } else {
        format!("/{path}")
    }
}

/// Error type for application builder operations.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// Route registration failed.
    #[error("Failed to register route: {0}")]
    Route(String),
    /// Server/router construction failed.
    #[error("Failed to build server: {0}")]
    Server(String),
    /// Failed to extract DTO from the request context.
    #[error("Failed to decode payload: {0}")]
    Decode(String),
}

impl From<AppError> for HandlerError {
    fn from(err: AppError) -> Self {
        match err {
            AppError::Decode(detail) => Self::BadRequest { detail },
            err => Self::internal(err),
        }
    }
}

/// The request that a handler receives.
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
    /// Returns an error if the request declares another content type than JSON, or if the body cannot be
    /// deserialized into the provided type.
    pub fn json<T: DeserializeOwned>(&self) -> std::result::Result<T, AppError> {
        self.data.json_as().map_err(|err| AppError::Decode(err.to_string()))
    }

    /// Deserialize query parameters into the provided type.
    ///
    /// # Errors
    ///
    /// Returns an error if the query parameters cannot be deserialized into the provided type.
    pub fn query<T: DeserializeOwned>(&self) -> std::result::Result<T, AppError> {
        T::deserialize(self.data.query()).map_err(|err| AppError::Decode(err.to_string()))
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
    /// Returns an error if the path parameters cannot be serialized or deserialized.
    pub fn path<T: DeserializeOwned>(&self) -> std::result::Result<T, AppError> {
        let value = serde_json::to_value(self.data.path_params()).map_err(|err| AppError::Decode(err.to_string()))?;
        serde_json::from_value(value).map_err(|err| AppError::Decode(err.to_string()))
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

    #[test]
    fn normalize_path_adds_leading_slash() {
        assert_eq!(normalize_path("users".to_string()), "/users");
        assert_eq!(normalize_path("/users".to_string()), "/users");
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

        let schema = schema_for::<Payload>();
        assert!(schema.is_object());
        assert_eq!(schema.get("type").and_then(|v| v.as_str()), Some("object"));
        assert!(schema.get("properties").is_some());
    }

    #[test]
    fn route_builder_sets_defaults_and_metadata() {
        let builder = post("items").sync();
        let meta = builder.into_metadata();
        assert_eq!(meta.method, "POST");
        assert_eq!(meta.path, "items");
        assert_eq!(meta.handler_name, "post_items");
        assert!(!meta.is_async);
        assert!(meta.request_schema.is_none());
        assert!(meta.response_schema.is_none());
    }

    #[test]
    fn route_builder_defaults_new_middleware_fields_to_none() {
        let meta = get("items").into_metadata();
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
            .into_metadata();

        assert_eq!(meta.rate_limit, Some(RateLimitConfig::per_second(42).with_burst(7)));
        assert_eq!(meta.request_id, Some(RequestIdConfig { enabled: true }));
    }

    #[test]
    fn route_builder_jwt_and_api_key_auth_setters_populate_typed_metadata() {
        let meta = get("items")
            .jwt_auth(JwtConfig::from_secret("s3cr3t").with_algorithm(JwtAlgorithm::Hs512))
            .api_key_auth(ApiKeyConfig::from_keys(["k1"]))
            .into_metadata();

        let jwt_auth = meta.jwt_auth.expect("jwt_auth is set");
        assert_eq!(jwt_auth.algorithm, JwtAlgorithm::Hs512);
        assert!(matches!(jwt_auth.key, Some(JwtKeySource::Secret { secret }) if secret == "s3cr3t"));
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
            .into_metadata();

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
        let meta = post("items").jsonrpc_method(info).into_metadata();

        let stored = meta.jsonrpc_method.as_ref().unwrap();
        assert_eq!(stored.get("method_name").and_then(|v| v.as_str()), Some("user.create"));
    }

    #[test]
    fn route_builder_openrpc_spec_accepts_literal_document() {
        let spec = json!({ "name": "user.create", "params": [] });
        let meta = post("items").openrpc_spec(spec.clone()).into_metadata();
        assert_eq!(meta.openrpc_spec, Some(spec));
    }

    #[test]
    fn route_builder_tool_setter_populates_metadata() {
        let info = ToolInfo::new("get_item", "Return one item by ID.").idempotent(false);
        let meta = get("/items/{id}").tool(info.clone()).into_metadata();
        assert_eq!(meta.tool, Some(info));
    }

    #[test]
    fn a_decode_error_is_a_bad_request_and_shows_its_message() {
        let error = HandlerError::from(AppError::Decode("bad json".to_string()));

        assert_eq!(error.status(), StatusCode::BAD_REQUEST);
        assert_eq!(error.to_problem().detail.as_deref(), Some("bad json"));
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
        async fn handle_message(&self, message: serde_json::Value) -> Option<serde_json::Value> {
            Some(message)
        }
    }

    #[tokio::test]
    async fn websocket_routes_are_registered() {
        let mut app = App::new();
        app.websocket("/ws", EchoWebSocket);
        let router = app.into_router().unwrap();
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
        async fn next_event(&self) -> Option<SseEvent> {
            Some(SseEvent::new(json!({
                "message": "hello"
            })))
        }
    }

    #[tokio::test]
    async fn sse_routes_are_registered() {
        let mut app = App::new();
        app.sse("/events", DummyProducer);
        let router = app.into_router().unwrap();
        let request = Request::builder()
            .uri("http://localhost/events")
            .body(Body::empty())
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
}
