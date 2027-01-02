//! The builder that takes every route of an application and builds one router from them.

use crate::auth::credential_headers;
use crate::error::BuildError;
#[cfg(feature = "unstable-grpc")]
use crate::grpc::{GrpcConfig, GrpcService};
use crate::health::{self, NamedCheck, ReadinessCheck};
use crate::jsonrpc::JsonRpcDispatcher;
#[cfg(feature = "mcp")]
use crate::mcp::McpServer;
use crate::server::api_documents::{self, DocumentEndpoint};
use crate::server::client_address::TrustedProxies;
#[cfg(feature = "unstable-grpc")]
use crate::server::grpc_routing::GrpcServices;
use crate::server::layers::{LayerState, StepProbe};
use crate::server::pipeline::RouteRuntime;
use crate::server::policy::{PolicyResolver, PolicyTable};
use crate::server::route_table::{
    Endpoint, NewRoute, RouteFamily, RouteTable, check_template, method_label, template_of,
};
use crate::server::security_headers::SecurityHeaders;
use crate::server::stack::Stack;
use crate::server::{Step, static_files};
use crate::service::{AppResources, AppService};
use crate::sse::{ErasedSseRoute, SseProducerFactory, SseRoute};
use crate::telemetry::Telemetry;
use crate::websocket::{ErasedWebSocketRoute, WebSocketHandlerFactory, WebSocketRoute};
use crate::{Handler, Route, RouteMetadata, ServerConfig};
use axum::Router as AxumRouter;
use axum::http::Method;
use axum::routing::MethodRouter;
use serde_json::Value;
use std::sync::{Arc, Mutex};

/// A handler route with the metadata for the API documents.
struct HandlerRoute {
    route: Route,
    metadata: RouteMetadata,
    handler: Arc<dyn Handler>,
}

/// A route whose connections stay open.
enum ConnectionRoute {
    Sse(ErasedSseRoute),
    WebSocket(Box<ErasedWebSocketRoute>),
}

/// Collects the routes of an application, from every source, and builds one [`AppService`] from them.
///
/// The whole request pipeline applies to each route, whatever its source is.
#[cfg_attr(alef, alef(skip))]
#[non_exhaustive]
pub struct RouterBuilder {
    config: ServerConfig,
    handlers: Vec<HandlerRoute>,
    connections: Vec<ConnectionRoute>,
    attached: Vec<AxumRouter>,
    #[cfg(feature = "unstable-grpc")]
    grpc: Vec<(GrpcService, GrpcConfig)>,
    readiness_checks: Vec<NamedCheck>,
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
            #[cfg(feature = "unstable-grpc")]
            grpc: Vec::new(),
            readiness_checks: Vec::new(),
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

    /// Add a route that sends server-sent events. [`build`](Self::build) checks the path and the settings.
    pub fn sse<F: SseProducerFactory>(&mut self, route: SseRoute<F>) -> &mut Self {
        self.connections.push(ConnectionRoute::Sse(route.erase()));
        self
    }

    /// Add a route that accepts WebSocket connections. [`build`](Self::build) checks the path and the settings.
    pub fn websocket<F: WebSocketHandlerFactory>(&mut self, route: WebSocketRoute<F>) -> &mut Self {
        self.connections
            .push(ConnectionRoute::WebSocket(Box::new(route.erase())));
        self
    }

    /// Add the routes of an axum router. Its fallback is not used.
    ///
    /// The settings of the server apply to these routes. They cannot be public, because their paths are not known.
    /// [`build`](Self::build) checks that they do not conflict with another route. A route here wins over the path with
    /// a trailing slash that the server adds for a handler route.
    pub fn attach(&mut self, router: AxumRouter) -> &mut Self {
        self.attached.push(router);
        self
    }

    /// Serve a gRPC service. This is a preview, which can change in any release.
    ///
    /// The server recognizes a call by its content type, so a service never conflicts with a route. The settings of the
    /// server apply to a call, authentication and rate limits included. A call cannot be public.
    ///
    /// [`build`](Self::build) checks `config`. The settings of the connection have to be the same for every service.
    #[cfg(feature = "unstable-grpc")]
    pub fn grpc(&mut self, service: GrpcService, config: GrpcConfig) -> &mut Self {
        self.grpc.push((service, config));
        self
    }

    /// Ask `check` before the readiness endpoint says that the server takes requests.
    ///
    /// The endpoint exists only with [`ServerConfig::health`]. When a check fails, it answers 503 with `name`.
    pub fn readiness_check(&mut self, name: impl Into<String>, check: impl ReadinessCheck) -> &mut Self {
        self.readiness_checks.push(NamedCheck::new(name, check));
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
    /// First it calls [`ServerConfig::validate`]. Phase one puts every route in a `RouteTable`: the handler routes, the
    /// connections, the attached routers, the static files, the API documents and their pages, the JSON-RPC endpoint and
    /// the health endpoints. A `PolicyResolver` gives each one its policy. Then it checks the attached routers, adds the
    /// paths with a trailing slash and checks `ServerConfig::public_routes`. Phase two hands the table to
    /// `Stack::assemble`.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError`] when a setting or a route is not valid, or when two routes conflict.
    pub fn build(self) -> Result<AppService, BuildError> {
        let Self {
            config,
            handlers,
            connections,
            attached,
            #[cfg(feature = "unstable-grpc")]
            grpc,
            readiness_checks,
            probe,
        } = self;
        config.validate()?;
        config.log_warnings();
        // An attached router does not say how many routes it has, so it counts as one. ~keep
        let route_count = handlers.len() + connections.len() + attached.len();
        #[cfg(feature = "unstable-grpc")]
        let route_count = route_count + grpc.len();
        #[cfg(feature = "unstable-grpc")]
        let grpc = GrpcServices::new(grpc)?;
        #[cfg(feature = "unstable-grpc")]
        let http2 = grpc.as_ref().map(GrpcServices::http2);
        let credential_headers = credential_headers(&config, handlers.iter().map(|handler| &handler.route));
        let security_headers = SecurityHeaders::try_from(&config.security_headers)?;
        let trusted_proxies = TrustedProxies::from_config("trusted_proxies", &config.trusted_proxies)?;

        let mut routes = RouteCollector::new(&config, probe.clone())?;
        let supplied_openrpc = api_documents::supplied_openrpc(handlers.iter().map(|handler| &handler.route))?;
        let metadata = routes.add_handlers(handlers)?;
        for route in connections {
            routes.add_connection(route)?;
        }
        for router in attached {
            routes.table.attach(router);
        }
        routes.add_static_files()?;
        routes.add_documents(&metadata)?;
        routes.add_jsonrpc(supplied_openrpc)?;
        routes.add_mcp()?;
        routes.add_health(readiness_checks)?;
        let (table, policies) = routes.finish()?;
        let telemetry = Telemetry::new(&config, &table)?;

        // Last, so that a build that fails starts no background task. ~keep
        let resources = Arc::new(AppResources::start(&config.background_tasks)?);
        let stack = Stack {
            state: LayerState {
                policies: Arc::new(policies),
                trusted_proxies: Arc::new(trusted_proxies),
                resources: Arc::clone(&resources),
                telemetry: Arc::new(telemetry),
                probe,
            },
            credential_headers,
            security_headers,
            #[cfg(feature = "unstable-grpc")]
            grpc,
        };
        Ok(AppService::new(
            stack.assemble(table),
            resources,
            &config,
            Some(route_count),
            #[cfg(feature = "unstable-grpc")]
            http2,
        ))
    }
}

/// Phase one of the build: every route goes through [`RouteTable::insert`] with a policy of the resolver.
struct RouteCollector<'a> {
    config: &'a ServerConfig,
    policies: PolicyResolver,
    table: RouteTable,
    probe: StepProbe,
}

impl<'a> RouteCollector<'a> {
    fn new(config: &'a ServerConfig, probe: StepProbe) -> Result<Self, BuildError> {
        Ok(Self {
            config,
            policies: PolicyResolver::new(config)?,
            table: RouteTable::default(),
            probe,
        })
    }

    /// Add the routes of the application. Returns their metadata, for the API documents.
    fn add_handlers(&mut self, handlers: Vec<HandlerRoute>) -> Result<Vec<RouteMetadata>, BuildError> {
        let mut described = Vec::with_capacity(handlers.len());
        for HandlerRoute {
            route,
            metadata,
            handler,
        } in handlers
        {
            described.push(metadata);
            self.add_handler(route, handler)?;
        }
        Ok(described)
    }

    fn add_handler(&mut self, route: Route, handler: Arc<dyn Handler>) -> Result<(), BuildError> {
        let family = if handler.capabilities().static_response.is_some() {
            RouteFamily::StaticResponse
        } else {
            RouteFamily::User
        };
        self.config.validate_route(&route)?;
        let template = template_of(&route.path);
        let policy = self.policies.resolve(family, &template, &route)?;
        let method = Method::from(&route.method);

        let runtime = Arc::new(RouteRuntime::new(
            route,
            handler,
            Arc::clone(&policy),
            self.config.di_container.clone(),
            &self.config.multipart,
            self.probe.clone(),
        ));
        self.table.insert(NewRoute {
            family,
            method: Some(method),
            template,
            endpoint: Endpoint::Handler(runtime),
            policy,
        })?;
        Ok(())
    }

    fn add_connection(&mut self, route: ConnectionRoute) -> Result<(), BuildError> {
        let config = self.config;
        let (family, template, service) = match route {
            ConnectionRoute::Sse(route) => (
                RouteFamily::ServerSentEvents,
                route.template(),
                route.into_service(&config.sse)?,
            ),
            ConnectionRoute::WebSocket(route) => (
                RouteFamily::WebSocket,
                route.template(),
                route.into_service(&config.websocket)?,
            ),
        };
        self.add_service(family, Some(Method::GET), template, service)
    }

    fn add_service(
        &mut self,
        family: RouteFamily,
        method: Option<Method>,
        template: String,
        service: MethodRouter,
    ) -> Result<(), BuildError> {
        let policy = self.policies.resolve_service(family, &template);
        let endpoint = if family == RouteFamily::WebSocket {
            Endpoint::Upgrade(service)
        } else {
            Endpoint::Service(service)
        };
        self.table
            .insert(NewRoute {
                family,
                method,
                template,
                endpoint,
                policy,
            })
            .map(drop)
    }

    fn add_static_files(&mut self) -> Result<(), BuildError> {
        let config = self.config;
        for directory in &config.static_files {
            let endpoint = static_files::endpoint(directory)?;
            for template in endpoint.templates {
                self.add_service(RouteFamily::StaticFiles, None, template, endpoint.service.clone())?;
            }
        }
        Ok(())
    }

    /// Add the `OpenAPI` and `AsyncAPI` documents, if they are enabled.
    fn add_documents(&mut self, routes: &[RouteMetadata]) -> Result<(), BuildError> {
        let config = self.config;
        if let Some(openapi) = config.openapi.as_ref().filter(|openapi| openapi.enabled) {
            for endpoint in api_documents::openapi(openapi, routes, config)? {
                self.add_document(endpoint)?;
            }
        }
        if let Some(asyncapi) = config.asyncapi.as_ref().filter(|asyncapi| asyncapi.enabled) {
            for endpoint in api_documents::asyncapi(asyncapi) {
                self.add_document(endpoint)?;
            }
        }
        Ok(())
    }

    fn add_document(&mut self, endpoint: DocumentEndpoint) -> Result<(), BuildError> {
        self.add_service(
            RouteFamily::Documentation,
            Some(endpoint.method),
            endpoint.template,
            endpoint.service,
        )
    }

    /// Add the JSON-RPC endpoint and its `OpenRPC` document, if JSON-RPC is enabled.
    fn add_jsonrpc(&mut self, supplied_document: Option<Value>) -> Result<(), BuildError> {
        let config = self.config;
        let Some(jsonrpc) = config.jsonrpc.as_ref().filter(|jsonrpc| jsonrpc.enabled) else {
            if supplied_document.is_some() {
                tracing::warn!(
                    "a route supplies an OpenRPC spec document, but JSON-RPC is not enabled, so no \
                     /openrpc.json endpoint is served and the document is unused"
                );
            }
            return Ok(());
        };

        let dispatcher = JsonRpcDispatcher::from_table(&self.table, jsonrpc, self.policies.default_policy())?;
        let document = match supplied_document {
            Some(document) => document,
            None => dispatcher.openrpc_document(config)?,
        };
        self.add_service(
            RouteFamily::JsonRpc,
            Some(Method::POST),
            jsonrpc.endpoint_path.clone(),
            dispatcher.into_service(),
        )?;
        self.add_document(api_documents::openrpc(&document))
    }

    /// The MCP endpoint. Call it after the last handler route: the route table is the list of the tools.
    #[cfg_attr(
        not(feature = "mcp"),
        expect(
            clippy::needless_pass_by_ref_mut,
            reason = "only the build with the `mcp` feature adds a route"
        )
    )]
    fn add_mcp(&mut self) -> Result<(), BuildError> {
        let config = self.config;
        let Some(mcp) = config.mcp.as_ref().filter(|mcp| mcp.enabled) else {
            return Ok(());
        };
        #[cfg(not(feature = "mcp"))]
        {
            Err(crate::ConfigError::InvalidValue {
                field: "mcp.enabled".to_string(),
                reason: format!(
                    "the endpoint {} needs the cargo feature `mcp` of spikard-http",
                    mcp.endpoint_path
                ),
            }
            .into())
        }
        #[cfg(feature = "mcp")]
        {
            let template = mcp.endpoint_path.clone();
            if template.contains('{') {
                return Err(crate::ConfigError::InvalidValue {
                    field: "mcp.endpoint_path".to_string(),
                    reason: "it cannot have path parameters".to_string(),
                }
                .into());
            }
            let policy = self.policies.resolve_service(RouteFamily::Mcp, &template);
            let server = McpServer::from_table(&self.table, mcp, config.api_key_auth.as_ref(), policy.body_limit)?;
            let probe = self.probe.clone();
            self.table
                .insert(NewRoute {
                    family: RouteFamily::Mcp,
                    method: Some(Method::POST),
                    template,
                    endpoint: Endpoint::Deferred(Box::new(move |state: &LayerState| server.into_service(state, probe))),
                    policy,
                })
                .map(drop)
        }
    }

    /// Add the liveness and the readiness endpoint, if they are enabled.
    fn add_health(&mut self, checks: Vec<NamedCheck>) -> Result<(), BuildError> {
        let config = self.config;
        let Some(health) = &config.health else {
            if !checks.is_empty() {
                tracing::warn!(
                    ?checks,
                    "readiness checks are registered, but `health` is not set, so nothing runs them"
                );
            }
            return Ok(());
        };
        for (template, service) in health::endpoints(health, checks) {
            self.add_service(RouteFamily::Health, Some(Method::GET), template, service)?;
        }
        Ok(())
    }

    /// The complete table and the policies of its routes.
    fn finish(mut self) -> Result<(RouteTable, PolicyTable), BuildError> {
        for entry in self.table.iter() {
            tracing::debug!(
                method = method_label(entry.method.as_ref()),
                route = %entry.template,
                family = ?entry.policy.family,
                public = entry.policy.public,
                "Registered route"
            );
        }
        let attached = self.table.check_attached()?;
        self.table.add_trailing_slash_routes(&attached);
        self.policies.check_public_routes()?;
        let policies = PolicyTable::new(&self.table, self.policies.default_policy());
        Ok((self.table, policies))
    }
}
