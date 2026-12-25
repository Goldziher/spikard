//! The builder that takes every route of an application and builds one router from them.

use crate::error::BuildError;
use crate::grpc::GrpcRegistry;
use crate::server::Step;
use crate::server::layers::StepProbe;
use crate::server::route_table::{RouteFamily, check_template, template_of};
use crate::service::AppService;
use crate::sse::{SseEventProducer, SseState, sse_handler};
use crate::websocket::{WebSocketHandler, WebSocketState, websocket_handler};
use crate::{Handler, Route, RouteMetadata, ServerConfig};
use axum::Router as AxumRouter;
use axum::routing::{MethodRouter, get};
use std::sync::{Arc, Mutex};

/// A handler route with the metadata for the API documents.
struct HandlerRoute {
    route: Route,
    metadata: RouteMetadata,
    handler: Arc<dyn Handler>,
}

/// An SSE or WebSocket route.
struct ConnectionRoute {
    family: RouteFamily,
    template: String,
    service: MethodRouter,
}

/// Collects the routes of an application, from every source, and builds one [`AppService`] from them.
///
/// The whole request pipeline applies to each route, whatever its source is.
#[cfg_attr(alef, alef(skip))]
pub struct RouterBuilder {
    config: ServerConfig,
    handlers: Vec<HandlerRoute>,
    connections: Vec<ConnectionRoute>,
    attached: Vec<AxumRouter>,
    grpc: Option<Arc<GrpcRegistry>>,
    probe: StepProbe,
}

impl RouterBuilder {
    /// Start with the settings of the server and no routes.
    #[must_use]
    pub fn new(config: ServerConfig) -> Self {
        Self {
            config,
            handlers: Vec::new(),
            connections: Vec::new(),
            attached: Vec::new(),
            grpc: None,
            probe: StepProbe::default(),
        }
    }

    /// Add a route with a handler. `metadata` describes the route in the API documents.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::InvalidRoute`] when the path is not a valid route path.
    pub fn route(
        &mut self,
        route: Route,
        metadata: RouteMetadata,
        handler: Arc<dyn Handler>,
    ) -> Result<&mut Self, BuildError> {
        check_template(&template_of(&route.path)).map_err(|reason| BuildError::InvalidRoute {
            method: route.method.to_string(),
            path: route.path.clone(),
            reason,
        })?;
        self.handlers.push(HandlerRoute {
            route,
            metadata,
            handler,
        });
        Ok(self)
    }

    /// Add a route that sends server-sent events. [`build`](Self::build) checks the path.
    pub fn sse<P>(&mut self, path: impl AsRef<str>, state: SseState<P>) -> &mut Self
    where
        P: SseEventProducer + 'static,
    {
        self.connections.push(ConnectionRoute {
            family: RouteFamily::ServerSentEvents,
            template: template_of(path.as_ref()),
            service: get(sse_handler::<P>).with_state(state),
        });
        self
    }

    /// Add a route that accepts WebSocket connections. [`build`](Self::build) checks the path.
    pub fn websocket<H>(&mut self, path: impl AsRef<str>, state: WebSocketState<H>) -> &mut Self
    where
        H: WebSocketHandler + 'static,
    {
        self.connections.push(ConnectionRoute {
            family: RouteFamily::WebSocket,
            template: template_of(path.as_ref()),
            service: get(websocket_handler::<H>).with_state(state),
        });
        self
    }

    /// Add the routes of an axum router. Its fallback is not used.
    ///
    /// The settings of the server apply to these routes. They cannot be public, because their paths are not known.
    pub fn attach(&mut self, router: AxumRouter) -> &mut Self {
        self.attached.push(router);
        self
    }

    /// Serve the gRPC services of a registry, with the settings in `ServerConfig::grpc`.
    pub(crate) fn grpc(&mut self, registry: Arc<GrpcRegistry>) -> &mut Self {
        self.grpc = Some(registry);
        self
    }

    /// Record each step of the pipeline that a request enters. For the tests of the order.
    #[doc(hidden)]
    pub fn trace(&mut self, steps: Arc<Mutex<Vec<Step>>>) -> &mut Self {
        self.probe = StepProbe::new(steps);
        self
    }

    /// Build the application.
    ///
    /// Phase one puts every route in a `RouteTable`: the handler routes, the connections, the attached routers, the
    /// static files, the API documents and their pages, and the JSON-RPC endpoint. A `PolicyResolver` gives each one
    /// its policy. Then it adds the paths with a trailing slash and checks `ServerConfig::public_routes`. Phase two
    /// hands the table to `Stack::assemble`.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError`] when a setting or a route is not valid, or when two routes conflict.
    pub fn build(self) -> Result<AppService, BuildError> {
        todo!("phase one of the router build")
    }
}
