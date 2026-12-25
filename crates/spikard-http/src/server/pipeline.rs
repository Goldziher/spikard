//! Steps 10 to 13 of the request pipeline, and the entry points for a JSON-RPC call.

use super::layers::StepProbe;
use super::policy::RoutePolicy;
use crate::error::Error;
use crate::middleware::multipart::MultipartLimits;
use crate::{Handler, HandlerCapabilities, HttpResponse, MultipartConfig, RequestData, Route};
use axum::extract::Request;
use axum::response::Response;
use spikard_core::di::DependencyContainer;
use std::sync::Arc;

/// Everything that steps 10 to 13 need for one route. Built once, with the router.
pub(crate) struct RouteRuntime {
    pub(crate) route: Route,
    pub(crate) handler: Arc<dyn Handler>,
    /// Read once from the handler
    pub(crate) capabilities: HandlerCapabilities,
    pub(crate) policy: Arc<RoutePolicy>,
    /// The keys that the handler needs from `container`
    pub(crate) dependencies: Arc<[String]>,
    pub(crate) container: Option<Arc<DependencyContainer>>,
    pub(crate) multipart: MultipartLimits,
    pub(crate) probe: StepProbe,
}

impl RouteRuntime {
    /// Prepare a route. `multipart` holds the limits of the server.
    pub(crate) fn new(
        route: Route,
        handler: Arc<dyn Handler>,
        policy: Arc<RoutePolicy>,
        container: Option<Arc<DependencyContainer>>,
        multipart: &MultipartConfig,
        probe: StepProbe,
    ) -> Self {
        Self {
            capabilities: handler.capabilities(),
            dependencies: Arc::from(route.handler_dependencies.as_slice()),
            multipart: MultipartLimits::resolve(multipart, route.multipart.as_ref(), policy.body_limit),
            route,
            handler,
            policy,
            container,
            probe,
        }
    }
}

/// Answer an HTTP request: steps 10 to 13.
///
/// Takes the `RequestData` that step 7 put in the extensions, reads the body with
/// [`body_step::read`](super::body_step::read), calls [`execute`] and renders the result. An error keeps its
/// `FailureInfo`, for the boundary in step 7.
pub(crate) async fn serve(runtime: Arc<RouteRuntime>, request: Request) -> Response {
    let _ = (runtime, request);
    todo!("steps 10 to 13 for an HTTP request")
}

/// Run steps 11 to 13. The caller has read the body and applied steps 6 and 8.
///
/// Records [`Step::Validation`](super::layers::Step::Validation), [`Step::Handler`](super::layers::Step::Handler) and
/// [`Step::ResponseValidation`](super::layers::Step::ResponseValidation) when it enters them. In order:
///
/// 1. the `pre_validation` hooks, the validation of the body and then of the parameters, the `pre_handler` hooks;
/// 2. the dependencies, then the handler. A static response takes the place of the handler here, and only here;
/// 3. the validation of the response, then the `on_response` hooks.
///
/// A hook that answers skips to the `on_response` hooks, without the validation of the response.
///
/// # Errors
///
/// Returns the failure of the step. The `on_response` hooks do not run for it.
pub(crate) async fn execute(runtime: &RouteRuntime, request: RequestData) -> Result<HttpResponse, Error> {
    let _ = (runtime, request);
    todo!("steps 11 to 13")
}

/// Run steps 6 and 8 for a call that did not arrive as an HTTP request of its own, and set its claims.
///
/// Uses [`rate_limit::check`](super::layers::rate_limit::check) with the
/// [`ClientAddress`](super::layers::ClientAddress) in the extensions of the request, then
/// [`auth::authenticate`](super::layers::auth::authenticate).
///
/// # Errors
///
/// Returns [`Error::RateLimited`], [`Error::Unauthorized`] or [`Error::Forbidden`].
pub(crate) async fn admit(policy: &RoutePolicy, request: &mut RequestData) -> Result<(), Error> {
    let _ = (policy, request);
    todo!("steps 6 and 8 for a JSON-RPC call")
}
