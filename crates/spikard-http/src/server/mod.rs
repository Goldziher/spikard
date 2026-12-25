//! HTTP server implementation using Tokio and Axum
//!
//! [`RouterBuilder`] collects the routes and `stack.rs` puts them in the request pipeline (ADR 0028). [`Server`] serves
//! the result.

pub(crate) mod api_documents;
mod body_step;
pub(crate) mod client_address;
pub(crate) mod connection_limit;
mod docs_ui;
#[cfg(feature = "unstable-grpc")]
pub(crate) mod grpc_routing;
#[cfg(feature = "unstable-grpc")]
mod grpc_status_body;
pub(crate) mod idle;
#[cfg(test)]
mod inner_steps_tests;
pub(crate) mod layers;
pub(crate) mod origin;
pub(crate) mod pipeline;
pub(crate) mod policy;
pub(crate) mod request_extraction;
mod request_id;
#[cfg(feature = "unstable-grpc")]
mod response_progress;
#[cfg(test)]
mod route_family_coverage;
pub(crate) mod route_table;
pub mod security_headers;
mod serve;
pub(crate) mod shutdown;
pub(crate) mod stack;
pub(crate) mod static_files;
#[cfg(test)]
mod tests;

#[doc(hidden)]
pub use layers::Step;
pub use shutdown::{ServerHandle, ServerState};

use crate::error::{BuildError, Error, ServerError};
use crate::handler_trait::Handler;
use crate::service::{AppResources, AppService};
use crate::{RouterBuilder, ServerConfig};
use axum::Router as AxumRouter;
use axum::http::header::ALLOW;
use security_headers::SecurityHeaders;
use std::sync::Arc;
use tower_http::request_id::{MakeRequestId, RequestId};
use uuid::Uuid;

/// Type alias for route handler pairs
type RouteHandlerPair = (crate::Route, Arc<dyn Handler>);

fn route_to_metadata(route: &crate::Route) -> crate::RouteMetadata {
    crate::RouteMetadata {
        method: route.method.to_string(),
        path: route.path.clone(),
        handler_name: route.handler_name.clone(),
        request_schema: route
            .request_validator
            .as_ref()
            .map(|validator| validator.schema().clone()),
        response_schema: route
            .response_validator
            .as_ref()
            .map(|validator| validator.schema().clone()),
        parameter_schema: route
            .parameter_validator
            .as_ref()
            .map(|validator| validator.schema().clone()),
        file_params: route.file_params.clone(),
        is_async: route.is_async,
        cors: route.cors.clone(),
        body_param_name: route.expects_json_body.then(|| "body".to_string()),
        handler_dependencies: Some(route.handler_dependencies.clone()),
        jsonrpc_method: route
            .jsonrpc_method
            .as_ref()
            .map(|info| serde_json::to_value(info).unwrap_or(serde_json::json!(null))),
        static_response: None,
        compression: route.compression.clone(),
        body_limit: route.body_limit,
        multipart: route.multipart,
        request_timeout_secs: route.request_timeout_secs,
        stream_idle_timeout_ms: route.stream_idle_timeout_ms,
        rate_limit: route.rate_limit.clone(),
        request_id: route.request_id,
        jwt_auth: route.jwt_auth.clone(),
        api_key_auth: route.api_key_auth.clone(),
        authorization: route.authorization.clone(),
        lifecycle_hooks: route.lifecycle_hooks.clone(),
        openrpc_spec: route.openrpc_spec.clone(),
        tool: route.tool.as_deref().cloned(),
    }
}

/// Answer a request that no route matches.
async fn unknown_route() -> axum::response::Response {
    Error::RouteNotFound.into_axum()
}

/// Answer a request whose path exists for other methods.
async fn method_not_allowed() -> axum::response::Response {
    let mut response = Error::MethodNotAllowed { allow: Vec::new() }.into_axum();
    // ~keep Only axum knows the methods of the path. It adds `Allow` to a response that has no such header.
    response.headers_mut().remove(ALLOW);
    response
}

/// Request ID generator using UUIDs
#[derive(Clone, Default)]
struct MakeRequestUuid;

impl MakeRequestId for MakeRequestUuid {
    fn make_request_id<B>(&mut self, _request: &axum::http::Request<B>) -> Option<RequestId> {
        let id = Uuid::new_v4().to_string().parse().ok()?;
        Some(RequestId::new(id))
    }
}

/// Build the router of an application that has handler routes only.
///
/// `route_metadata` describes the routes in the API documents, in the order of `routes`. A route without an entry is
/// described by its own settings.
///
/// # Errors
///
/// Returns an error when the configuration or a route is invalid.
#[doc(hidden)]
#[cfg_attr(alef, alef(skip))]
pub fn build_router_with_handlers_and_config(
    routes: Vec<RouteHandlerPair>,
    config: ServerConfig,
    route_metadata: Vec<crate::RouteMetadata>,
) -> Result<AxumRouter, String> {
    let mut builder = RouterBuilder::new(config);
    let mut route_metadata = route_metadata.into_iter();
    for (route, handler) in routes {
        let metadata = route_metadata.next().unwrap_or_else(|| route_to_metadata(&route));
        builder
            .route(route, metadata, handler)
            .map_err(|error| describe(&error))?;
    }
    builder
        .build()
        .map(AppService::into_router)
        .map_err(|error| describe(&error))
}

/// The message of an error with the one of its cause.
fn describe(error: &BuildError) -> String {
    match std::error::Error::source(error) {
        Some(source) => format!("{error}: {source}"),
        None => error.to_string(),
    }
}

/// HTTP Server
pub struct Server;

impl Server {
    /// Build a server router with runtime handlers.
    ///
    /// Build router with trait-based handlers
    /// Routes are grouped by path before registration to support multiple HTTP methods
    /// for the same path (e.g., GET /data and POST /data). Axum requires that all methods
    /// for a path be merged into a single MethodRouter before calling `.route()`.
    pub fn with_handlers(
        config: ServerConfig,
        routes: Vec<(crate::Route, Arc<dyn Handler>)>,
    ) -> Result<AxumRouter, String> {
        let metadata: Vec<crate::RouteMetadata> = routes.iter().map(|(route, _)| route_to_metadata(route)).collect();
        build_router_with_handlers_and_config(routes, config, metadata)
    }

    /// Build a server router with runtime handlers and explicit metadata for OpenAPI.
    pub fn with_handlers_and_metadata(
        config: ServerConfig,
        routes: Vec<(crate::Route, Arc<dyn Handler>)>,
        metadata: Vec<crate::RouteMetadata>,
    ) -> Result<AxumRouter, String> {
        build_router_with_handlers_and_config(routes, config, metadata)
    }

    /// Start the server and return its handle once it listens.
    ///
    /// Emits one `info` event, `server started`, with the fields `server.address`, `server.port` and `route_count`. The
    /// server only emits `tracing` events. Installing a subscriber is the job of the application.
    ///
    /// The server does not react to signals, whatever [`ServerConfig::handle_signals`] says. Stop it with the handle.
    ///
    /// # Errors
    ///
    /// Returns [`ServerError::InvalidAddress`] or [`ServerError::Bind`] when the server cannot listen on the address of
    /// the configuration.
    ///
    /// # Example
    ///
    /// ```
    /// use spikard_http::{RouterBuilder, Server, ServerConfig};
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// let config = ServerConfig::builder().port(0).build()?;
    /// let server = Server::start(RouterBuilder::new(config).build()?).await?;
    ///
    /// assert_ne!(server.local_addr().port(), 0);
    /// server.shutdown().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn start(app: AppService) -> Result<ServerHandle, ServerError> {
        serve::start(app).await
    }

    /// Serve an application until SIGINT or SIGTERM stops it.
    ///
    /// A second signal ends the open connections at once. With [`ServerConfig::handle_signals`] off, the server runs
    /// until the returned future is dropped. It logs like [`Server::start`].
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Server::start`], [`ServerError::Signal`] when the signal handlers cannot be installed, and
    /// [`ServerError::DrainTimeout`] or [`ServerError::Background`] when the work does not end within
    /// `shutdown_timeout_ms`.
    pub async fn run(app: AppService) -> Result<(), ServerError> {
        serve::run(app).await
    }

    /// Serve an axum router like [`Server::run`], with the address, the timeouts and the security headers of `config`.
    ///
    /// Use it for the router of [`AppService::into_router`] after you added to it. The `server started` event has no
    /// `route_count`, and the server does not wait for the background tasks of the application when it stops.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Server::run`], and [`ServerError::Build`] when `config` is not valid.
    pub async fn run_with_config(app: AxumRouter, config: ServerConfig) -> Result<(), ServerError> {
        config.validate().map_err(BuildError::from)?;
        let headers = SecurityHeaders::try_from(&config.security_headers).map_err(BuildError::from)?;
        // The router builder adds these headers too, but not to routes that the application merges
        // into the router afterwards. ~keep
        let router = stack::add_security_headers(app, headers);
        let resources = Arc::new(AppResources::none());
        let app = AppService::new(
            router,
            resources,
            &config,
            None,
            #[cfg(feature = "unstable-grpc")]
            None,
        );
        Self::run(app).await
    }
}
