//! What the `spikard` facade, the binding crates and the tests of this repository need from `spikard-http`.
//!
//! Nothing here is part of the public API: it is exempt from semver and can change in any release. An application
//! builds its server with `App` of the `spikard` crate.

pub use crate::router_builder::RouterBuilder;
pub use crate::testing::harness::{call_test_server, connect_websocket, snapshot_response};

use crate::error::{BuildError, TestingError};
use crate::handler_trait::Handler;
use crate::server::route_to_metadata;
use crate::service::AppService;
use crate::testing::TestClient;
use crate::{Route, RouteMetadata, ServerConfig};
use axum::Router as AxumRouter;
use std::sync::Arc;

/// A route and the handler that answers it.
pub type RouteHandlerPair = (Route, Arc<dyn Handler>);

/// Build the router of an application that has handler routes only.
///
/// `route_metadata` describes the routes in the API documents, in the order of `routes`. A route without an entry is
/// described by its own settings.
///
/// # Errors
///
/// Returns an error when the configuration or a route is invalid.
#[cfg_attr(alef, alef(skip))]
pub fn build_router_with_handlers_and_config(
    routes: Vec<RouteHandlerPair>,
    config: ServerConfig,
    route_metadata: Vec<RouteMetadata>,
) -> Result<AxumRouter, BuildError> {
    let mut builder = RouterBuilder::new(config);
    let mut route_metadata = route_metadata.into_iter();
    for (route, handler) in routes {
        let metadata = route_metadata.next().unwrap_or_else(|| route_to_metadata(&route));
        builder.route(route, metadata, handler)?;
    }
    builder.build().map(AppService::into_axum)
}

/// The axum router of an application, whether or not the feature `unstable-axum` is on.
#[cfg_attr(alef, alef(skip))]
#[must_use]
pub fn axum_router(app: AppService) -> AxumRouter {
    app.into_axum()
}

/// A client that sends requests to an application in process.
///
/// # Errors
///
/// Returns [`TestingError::CreateServer`] when the test server cannot be created.
#[cfg_attr(alef, alef(skip))]
pub fn test_client(app: AppService) -> Result<TestClient, TestingError> {
    TestClient::over_router(app.into_axum())
}
