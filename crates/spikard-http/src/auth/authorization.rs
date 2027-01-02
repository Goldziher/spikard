//! The middleware that checks the authorization rules of a route.

use axum::{body::Body, extract::Request, middleware::Next, response::Response};

use super::{Claims, authorize};
use crate::Error;

/// Authorization middleware enforcing per-route role/scope/permission requirements.
///
/// Reads the `Claims` request extension populated by the JWT middleware. A route that
/// configures `authorization` without JWT auth running first (route-level or global) has no
/// claims to check against and fails closed with 403 rather than silently allowing the request
/// through. This is deliberately layered to run *after* the JWT middleware (see the per-route
/// middleware ordering in `server/mod.rs`) so the extension is populated by the time this runs.
///
/// Coverage: Tested via integration tests (`route_authorization.rs`)
///
/// # Errors
/// Returns 403 Forbidden with RFC 9457 Problem Details when no `Claims` are present on the
/// request, or when the authenticated caller does not satisfy the configured
/// role/scope/permission requirement.
///
/// Needs the feature `unstable-axum`.
#[cfg(not(tarpaulin_include))]
#[allow(
    clippy::result_large_err,
    reason = "the error is the response that goes to the client"
)]
pub async fn authorization_middleware(
    config: crate::AuthorizationConfig,
    request: Request<Body>,
    next: Next,
) -> Result<Response, Response> {
    authorize(&config, request.extensions().get::<Claims>()).map_err(Error::into_axum)?;
    Ok(next.run(request).await)
}
