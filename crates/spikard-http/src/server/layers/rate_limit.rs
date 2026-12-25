//! Step 6: the rate limit.

use super::{ClientAddress, LayerState};
use crate::error::Error;
use crate::server::policy::RoutePolicy;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;

/// Answer 429 when [`check`] refuses the request.
///
/// Records [`Step::RateLimit`](super::Step::RateLimit).
pub(crate) async fn enforce(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    let _ = (state, request, next);
    todo!("step 6: rate limit")
}

/// Take a token of `policy.rate_limit` for the address. A policy without a limiter accepts every request.
///
/// [`admit`](crate::server::pipeline::admit) calls it for each JSON-RPC call.
///
/// # Errors
///
/// Returns [`Error::RateLimited`].
pub(crate) fn check(policy: &RoutePolicy, address: ClientAddress) -> Result<(), Error> {
    let Some(limiter) = &policy.rate_limit else {
        return Ok(());
    };
    limiter
        .check(address.0)
        .map_err(|retry_after| Error::RateLimited { retry_after })
}
