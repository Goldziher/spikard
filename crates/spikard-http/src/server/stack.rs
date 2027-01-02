//! Phase two of the router build: the endpoints of the route table inside one stack of layers.
//!
//! This is the only file that calls `.layer(`. A router that leaves it gets no more routes and no more layers.

#[cfg(feature = "unstable-grpc")]
use super::grpc_routing::{self, GrpcServices};
use super::layers::{
    LayerState, StepProbe, auth, body_limit, compression, cors, hooks, rate_limit, request_id, select_policy, shield,
    timeout,
};
use super::pipeline;
#[cfg(feature = "mcp")]
use super::pipeline::RouteRuntime;
use super::policy::RoutePolicy;
use super::route_table::{Endpoint, RouteEntry, RouteTable};
use super::security_headers::SecurityHeaders;
use super::{method_not_allowed, unknown_route};
use axum::Router as AxumRouter;
use axum::extract::Request;
use axum::http::HeaderName;
#[cfg(feature = "unstable-grpc")]
use axum::middleware::from_fn;
use axum::middleware::from_fn_with_state;
use axum::response::Response;
use axum::routing::{MethodFilter, MethodRouter, any, on};
use std::collections::BTreeMap;
use std::sync::Arc;
use tower::util::MapResponseLayer;
use tower_http::sensitive_headers::SetSensitiveRequestHeadersLayer;

/// What the stack needs besides the routes.
pub struct Stack {
    pub(crate) state: LayerState,
    /// From [`credential_headers`](crate::auth::credential_headers); marked as sensitive before anything logs them
    pub(crate) credential_headers: Vec<HeaderName>,
    pub(crate) security_headers: SecurityHeaders,
    #[cfg(feature = "unstable-grpc")]
    pub(crate) grpc: Option<GrpcServices>,
}

impl Stack {
    /// Turn the table into the router of the application.
    ///
    /// 1. Build the endpoint of each entry: a handler calls [`pipeline::serve`](super::pipeline::serve). Wrap it in
    ///    step 9 with the settings of its policy, except for an upgrade.
    /// 2. Register the endpoints and merge the attached routers without their fallbacks, in step 9 with the default
    ///    policy. Set the 404 and the 405 problem.
    /// 3. Apply, from the outside in: the security headers, the sensitive headers, the
    ///    mark of a gRPC call, step 1, [`select_policy`](super::layers::select_policy), then steps 2 to 8 and the gRPC
    ///    services.
    ///
    /// The security headers are outside step 1, so that the response for a panic has them too.
    pub(crate) fn assemble(self, table: RouteTable) -> AxumRouter {
        let router = register(table, &self.state);
        self.apply_steps(router)
    }

    /// Steps 1 to 8. `Router::layer` puts each layer outside the ones before it, so this reads from step 8 to step 1.
    fn apply_steps(self, mut router: AxumRouter) -> AxumRouter {
        let Self {
            state,
            credential_headers,
            security_headers,
            #[cfg(feature = "unstable-grpc")]
            grpc,
        } = self;

        #[cfg(feature = "unstable-grpc")]
        let has_grpc = grpc.is_some();
        #[cfg(feature = "unstable-grpc")]
        if let Some(services) = grpc {
            router = router.layer(from_fn_with_state(services, grpc_routing::dispatch));
        }
        router = router
            .layer(from_fn_with_state(state.clone(), auth::enforce))
            .layer(from_fn_with_state(state.clone(), hooks::run))
            .layer(from_fn_with_state(state.clone(), rate_limit::enforce))
            .layer(from_fn_with_state(state.clone(), body_limit::enforce))
            .layer(from_fn_with_state(state.clone(), timeout::enforce))
            .layer(from_fn_with_state(state.clone(), cors::apply))
            .layer(from_fn_with_state(state.clone(), request_id::identify))
            .layer(from_fn_with_state(state.clone(), select_policy))
            .layer(from_fn_with_state(state, shield::catch_panic));
        // ~keep Outside step 1, so that the client gets a gRPC status for a panic too.
        #[cfg(feature = "unstable-grpc")]
        if has_grpc {
            router = router.layer(from_fn(grpc_routing::mark_call));
        }
        if !credential_headers.is_empty() {
            router = router.layer(SetSensitiveRequestHeadersLayer::new(credential_headers));
        }
        add_security_headers(router, security_headers)
    }
}

/// Add the headers to every response of the routes that `router` has now, its fallback included.
pub fn add_security_headers(router: AxumRouter, headers: SecurityHeaders) -> AxumRouter {
    let headers = Arc::new(headers);
    router.layer(MapResponseLayer::new(move |mut response: Response| {
        headers.apply(response.headers_mut());
        response
    }))
}

/// Every route in one router, with the 404 and the 405 problem, in front of steps 9 to 13 only.
fn register(table: RouteTable, state: &LayerState) -> AxumRouter {
    let (entries, attached) = table.into_parts();

    let mut by_template: BTreeMap<Arc<str>, MethodRouter> = BTreeMap::new();
    for entry in entries {
        let template = Arc::clone(&entry.template);
        let service = endpoint(entry, state);
        // The table refuses a method that a path has already, which is what `merge` would panic on. ~keep
        let service = match by_template.remove(&template) {
            Some(existing) => existing.merge(service),
            None => service,
        };
        by_template.insert(template, service);
    }

    let mut router = AxumRouter::new();
    for (template, service) in by_template {
        router = router.route(&template, service);
    }
    for attached in attached {
        // axum panics when it merges two routers that both have a fallback. ~keep
        router = router.merge(encode_attached(attached, state).reset_fallback());
    }
    router
        .fallback(unknown_route)
        .method_not_allowed_fallback(method_not_allowed)
}

/// Steps 7, 8 and 10 to 13 of one route, for a call that an endpoint makes of it. The endpoint applies step 6 with
/// [`rate_limit::check_call`] and puts the [`SelectedPolicy`](super::layers::SelectedPolicy) of the route in the
/// request.
#[cfg(feature = "mcp")]
pub fn call_stack(runtime: Arc<RouteRuntime>, state: &LayerState) -> AxumRouter {
    let template = Arc::clone(&runtime.template);
    let service = any(move |request: Request| pipeline::serve(runtime, request))
        .layer(from_fn_with_state(state.clone(), auth::enforce))
        .layer(from_fn_with_state(state.clone(), hooks::run));
    AxumRouter::new().route(&template, service)
}

/// The endpoint of an entry, in step 9.
fn endpoint(entry: RouteEntry, state: &LayerState) -> MethodRouter {
    let service = match entry.endpoint {
        Endpoint::Upgrade(service) => return service,
        Endpoint::Service(service) => service,
        Endpoint::Deferred(build) => build(state),
        Endpoint::Handler(runtime) => {
            let serve = move |request: Request| pipeline::serve(runtime, request);
            // Every method of `spikard_core::Method` has a filter. ~keep
            match entry.method.and_then(|method| MethodFilter::try_from(method).ok()) {
                Some(filter) => on(filter, serve),
                None => any(serve),
            }
        }
    };

    let service: MethodRouter = service.layer(from_fn_with_state(
        decompression(&entry.policy, &state.probe),
        compression::decompress,
    ));
    match &entry.policy.compression {
        Some(config) => service.layer(compression::response_layer(config)),
        None => service,
    }
}

/// The routes of an attached router, in step 9 with the settings of the server.
fn encode_attached(router: AxumRouter, state: &LayerState) -> AxumRouter {
    let policy = state.policies.default_policy();
    let router = router.layer(from_fn_with_state(
        decompression(policy, &state.probe),
        compression::decompress,
    ));
    match &policy.compression {
        Some(config) => router.layer(compression::response_layer(config)),
        None => router,
    }
}

fn decompression(policy: &RoutePolicy, probe: &StepProbe) -> compression::DecompressionState {
    compression::DecompressionState {
        limit: policy.body_limit,
        probe: probe.clone(),
    }
}
