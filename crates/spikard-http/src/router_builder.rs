//! The builder that takes every route of an application and builds one router from them.

use crate::auth::credential_headers;
use crate::error::BuildError;
use crate::grpc::GrpcRegistry;
use crate::jsonrpc::{
    JsonRpcMethodRegistry, JsonRpcRouter, JsonRpcState, MethodMetadata, generate_openrpc_spec, handle_jsonrpc,
};
use crate::server::api_documents::{self, DocumentEndpoint};
use crate::server::client_address::TrustedProxies;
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
use crate::websocket::{ErasedWebSocketRoute, WebSocketHandlerFactory, WebSocketRoute};
use crate::{Handler, JsonRpcConfig, JsonRpcMethodInfo, Route, RouteMetadata, ServerConfig};
use axum::Router as AxumRouter;
use axum::http::Method;
use axum::routing::{MethodRouter, post};
use serde_json::{Value, json};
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
    WebSocket(ErasedWebSocketRoute),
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

    /// Add a route that sends server-sent events. [`build`](Self::build) checks the path and the settings.
    pub fn sse<F: SseProducerFactory>(&mut self, route: SseRoute<F>) -> &mut Self {
        self.connections.push(ConnectionRoute::Sse(route.erase()));
        self
    }

    /// Add a route that accepts WebSocket connections. [`build`](Self::build) checks the path and the settings.
    pub fn websocket<F: WebSocketHandlerFactory>(&mut self, route: WebSocketRoute<F>) -> &mut Self {
        self.connections.push(ConnectionRoute::WebSocket(route.erase()));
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

    /// Serve the gRPC services of a registry, with the settings in `ServerConfig::grpc`.
    ///
    /// Only tests can fill a [`GrpcRegistry`], so only they can call this. ~keep
    #[cfg(test)]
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
    /// First it calls [`ServerConfig::validate`]. Phase one puts every route in a `RouteTable`: the handler routes, the
    /// connections, the attached routers, the static files, the API documents and their pages, and the JSON-RPC endpoint. A `PolicyResolver` gives each one
    /// its policy. Then it checks the attached routers, adds the paths with a trailing slash and checks `ServerConfig::public_routes`. Phase two
    /// hands the table to `Stack::assemble`.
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
            grpc,
            probe,
        } = self;
        config.validate()?;
        config.log_warnings();
        // An attached router does not say how many routes it has, so it counts as one. ~keep
        let route_count = handlers.len() + connections.len() + attached.len();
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
        let (table, policies) = routes.finish()?;

        // Last, so that a build that fails starts no background task. ~keep
        let resources = Arc::new(AppResources::start(&config.background_tasks)?);
        let stack = Stack {
            state: LayerState {
                policies: Arc::new(policies),
                trusted_proxies: Arc::new(trusted_proxies),
                resources: Arc::clone(&resources),
                probe,
            },
            credential_headers,
            security_headers,
            grpc: grpc.and_then(|registry| GrpcServices::new(registry, config.grpc.clone().unwrap_or_default())),
            http_trace: config.enable_http_trace,
        };
        Ok(AppService::new(
            stack.assemble(table),
            resources,
            &config,
            Some(route_count),
        ))
    }
}

/// Phase one of the build: every route goes through [`RouteTable::insert`] with a policy of the resolver.
struct RouteCollector<'a> {
    config: &'a ServerConfig,
    policies: PolicyResolver,
    table: RouteTable,
    /// The handler routes that are JSON-RPC methods too
    methods: Vec<(JsonRpcMethodInfo, Arc<RouteRuntime>)>,
    probe: StepProbe,
}

impl<'a> RouteCollector<'a> {
    fn new(config: &'a ServerConfig, probe: StepProbe) -> Result<Self, BuildError> {
        Ok(Self {
            config,
            policies: PolicyResolver::new(config)?,
            table: RouteTable::default(),
            methods: Vec::new(),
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
        let jsonrpc_method = route.jsonrpc_method.clone();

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
            endpoint: Endpoint::Handler(Arc::clone(&runtime)),
            policy,
        })?;
        self.methods.extend(jsonrpc_method.map(|method| (method, runtime)));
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

    /// Add the OpenAPI and AsyncAPI documents, if they are enabled.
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

    /// Add the JSON-RPC endpoint and its OpenRPC document, if JSON-RPC is enabled.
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

        let registry = jsonrpc_registry(std::mem::take(&mut self.methods));
        let document = match supplied_document {
            Some(document) => document,
            None => generate_openrpc_spec(&registry, config).map_err(|reason| BuildError::Documentation { reason })?,
        };
        self.add_service(
            RouteFamily::JsonRpc,
            Some(Method::POST),
            jsonrpc.endpoint_path.clone(),
            jsonrpc_endpoint(jsonrpc, registry),
        )?;
        self.add_document(api_documents::openrpc(&document))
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

/// The registry of the JSON-RPC methods.
fn jsonrpc_registry(methods: Vec<(JsonRpcMethodInfo, Arc<RouteRuntime>)>) -> Arc<JsonRpcMethodRegistry> {
    let registry = JsonRpcMethodRegistry::new();
    for (info, runtime) in methods {
        let mut metadata = MethodMetadata::new(&info.method_name)
            .with_params_schema(info.params_schema.unwrap_or_else(|| json!({})))
            .with_result_schema(info.result_schema.unwrap_or_else(|| json!({})));
        if let Some(description) = info.description {
            metadata = metadata.with_description(description);
        }
        if info.deprecated {
            metadata = metadata.mark_deprecated();
        }
        for tag in info.tags {
            metadata = metadata.with_tag(tag);
        }

        let route = &runtime.route;
        match registry.register(&info.method_name, Arc::clone(&runtime), metadata) {
            Ok(()) => tracing::debug!(
                rpc.method = %info.method_name,
                method = route.method.as_str(),
                route = %route.path,
                handler = %route.handler_name,
                "Registered JSON-RPC method"
            ),
            Err(error) => tracing::warn!(
                rpc.method = %info.method_name,
                method = route.method.as_str(),
                route = %route.path,
                %error,
                "Failed to register JSON-RPC method"
            ),
        }
    }
    Arc::new(registry)
}

fn jsonrpc_endpoint(config: &JsonRpcConfig, registry: Arc<JsonRpcMethodRegistry>) -> MethodRouter {
    let router = JsonRpcRouter::new(registry, config.enable_batch, config.max_batch_size);
    let state = JsonRpcState {
        router: Arc::new(router),
    };
    post(handle_jsonrpc).with_state(Arc::new(state))
}
