//! HTTP server implementation using Tokio and Axum
//!
//! [`RouterBuilder`] collects the routes and `stack.rs` puts them in the request pipeline (ADR 0028). [`Server`] serves
//! the result.

pub(crate) mod api_documents;
mod body_step;
pub(crate) mod client_address;
pub(crate) mod connection_limit;
mod docs_ui;
pub mod grpc_routing;
#[cfg(test)]
mod inner_steps_tests;
pub(crate) mod layers;
pub(crate) mod origin;
pub(crate) mod pipeline;
pub(crate) mod policy;
pub(crate) mod request_extraction;
mod request_id;
#[cfg(test)]
mod route_family_coverage;
pub(crate) mod route_table;
pub mod security_headers;
pub(crate) mod stack;
pub(crate) mod static_files;
#[cfg(test)]
mod tests;

#[doc(hidden)]
pub use layers::Step;

use crate::error::{BuildError, Error};
use crate::handler_trait::Handler;
use crate::{RouterBuilder, ServerConfig};
use axum::Router as AxumRouter;
use axum::http::header::ALLOW;
use security_headers::SecurityHeaders;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;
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
        rate_limit: route.rate_limit.clone(),
        request_id: route.request_id,
        jwt_auth: route.jwt_auth.clone(),
        api_key_auth: route.api_key_auth.clone(),
        authorization: route.authorization.clone(),
        lifecycle_hooks: route.lifecycle_hooks.clone(),
        openrpc_spec: route.openrpc_spec.clone(),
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

/// Graceful shutdown signal handler
///
/// Coverage: Tested via integration tests (Unix signal handling not easily unit testable)
#[cfg(not(tarpaulin_include))]
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            tracing::info!("Received SIGINT (Ctrl+C), starting graceful shutdown");
        },
        _ = terminate => {
            tracing::info!("Received SIGTERM, starting graceful shutdown");
        },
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
        .map(crate::AppService::into_router)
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

    /// Run the server with the Axum router and config
    ///
    /// Emits one `info` event, `server started`, once the listener is bound, with the fields
    /// `server.address` and `server.port`. An Axum router does not expose how many routes it
    /// holds; use [`Server::run_with_route_count`] to put `route_count` on that event.
    ///
    /// The server only emits `tracing` events. Installing a subscriber is the application's job.
    ///
    /// Coverage: Production-only, tested via integration tests
    #[cfg(not(tarpaulin_include))]
    pub async fn run_with_config(app: AxumRouter, config: ServerConfig) -> Result<(), Box<dyn std::error::Error>> {
        Self::serve(app, config, None).await
    }

    /// Run the server like [`Server::run_with_config`] and report `route_count` in the
    /// `server started` event.
    #[cfg(not(tarpaulin_include))]
    pub async fn run_with_route_count(
        app: AxumRouter,
        config: ServerConfig,
        route_count: usize,
    ) -> Result<(), Box<dyn std::error::Error>> {
        Self::serve(app, config, Some(route_count)).await
    }

    #[cfg(not(tarpaulin_include))]
    async fn serve(
        app: AxumRouter,
        config: ServerConfig,
        route_count: Option<usize>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // The router builder adds these headers too, but not to routes that the application merges
        // into the router afterwards. ~keep
        let app = stack::add_security_headers(app, SecurityHeaders::try_from(&config.security_headers)?);

        // ~keep Honor SPIKARD_SERVER_PORT when set so e2e harnesses (and any deployment
        // ~keep that injects a port) can bind a runtime-chosen port without an explicit
        // ~keep config call. Falls back to the configured port (default 8000).
        let port = std::env::var("SPIKARD_SERVER_PORT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(config.port);
        let addr = format!("{}:{}", config.host, port);
        let socket_addr: SocketAddr = addr.parse()?;
        let listener = TcpListener::bind(socket_addr).await?;

        let local_addr = listener.local_addr()?;

        tracing::info!(
            server.address = %local_addr.ip(),
            server.port = local_addr.port(),
            route_count,
            "server started"
        );

        if config.graceful_shutdown {
            axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
                .with_graceful_shutdown(shutdown_signal())
                .await?;
        } else {
            axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await?;
        }

        Ok(())
    }
}
