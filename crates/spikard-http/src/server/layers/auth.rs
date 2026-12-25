//! Step 8: authentication, then authorization.

use super::LayerState;
use crate::auth::Claims;
use crate::error::Error;
use crate::server::policy::RoutePolicy;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Uri};
use axum::middleware::Next;
use axum::response::Response;
use std::sync::Arc;

/// Answer 401 or 403 when [`authenticate`] refuses the request.
///
/// Records [`Step::Authentication`](super::Step::Authentication). Puts the claims in the extensions of the request
/// and in the `RequestData` that step 7 left there.
pub(crate) async fn enforce(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    let _ = (state, request, next);
    todo!("step 8: authentication and authorization")
}

/// Check the token, then the API key, then the authorization rules of a policy.
///
/// `policy.jwt` and `policy.api_key` are the verifiers to use: a public route does not have those of the server, so
/// this function does not look at `policy.public`. An authorization rule without claims refuses the request.
/// [`admit`](crate::server::pipeline::admit) calls it for each JSON-RPC call.
///
/// # Errors
///
/// Returns [`Error::Unauthorized`] or [`Error::Forbidden`].
pub(crate) async fn authenticate(
    policy: &RoutePolicy,
    headers: &HeaderMap,
    uri: &Uri,
) -> Result<Option<Arc<Claims>>, Error> {
    let _ = (policy, headers, uri);
    todo!("step 8: authentication and authorization")
}
