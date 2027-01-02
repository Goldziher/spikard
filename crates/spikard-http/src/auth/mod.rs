//! Authentication middleware for JWT and API keys.
//!
//! This module provides tower middleware for authenticating requests using:
//! - JWT tokens (via the Authorization header)
//! - API keys (via a header or, when a setting names one, a query parameter)

use axum::{body::Body, extract::Request, http::HeaderValue, middleware::Next, response::Response};

use crate::Error;

// ~keep Only the server and the router builder call this, and neither is built for wasm32.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use api_key::credential_headers;
pub use api_key::{ApiKeyVerifier, api_key_auth_middleware};
pub use spikard_core::Claims;

mod api_key;
#[cfg(all(feature = "jwks", not(target_arch = "wasm32")))]
mod jwks;
pub(crate) mod jwt;
mod keys;

/// The `WWW-Authenticate` challenge of a route that needs a JWT
const BEARER_CHALLENGE: &str = "Bearer";

/// The `WWW-Authenticate` challenge of a route that needs an API key
const API_KEY_CHALLENGE: &str = "ApiKey";

/// The 401 error. The reason stays on the server.
fn unauthorized(challenge: &'static str, reason: impl Into<String>) -> Error {
    Error::Unauthorized {
        reason: reason.into(),
        challenge: HeaderValue::from_static(challenge),
    }
}

/// Check the authorization rules of a route against the verified claims of the caller.
///
/// Rules without claims refuse the request, so a route that has rules but no JWT authentication fails closed.
pub(crate) fn authorize(config: &crate::AuthorizationConfig, claims: Option<&Claims>) -> Result<(), Error> {
    let detail = match claims {
        None => "Authorization requires an authenticated caller; no JWT claims were found on this request",
        Some(claims) if !satisfies_authorization(config, claims) => {
            "The authenticated caller does not satisfy this route's authorization requirement"
        }
        Some(_) => return Ok(()),
    };
    Err(Error::Forbidden {
        detail: detail.to_string(),
    })
}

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

/// Check whether `claims` satisfies `config`'s role/scope/permission requirement.
///
/// An empty requirement (no roles, scopes, or permissions configured) is trivially satisfied.
/// Otherwise every configured requirement across all three categories is checked and combined
/// per `require_all`: AND (every requirement must hold) when `true`, OR (any single requirement
/// suffices) when `false`.
fn satisfies_authorization(config: &crate::AuthorizationConfig, claims: &Claims) -> bool {
    let mut checks = config
        .required_roles
        .iter()
        .map(|role| claims.roles.contains(role))
        .chain(config.required_scopes.iter().map(|scope| claims.scopes.contains(scope)))
        .chain(
            config
                .required_permissions
                .iter()
                .map(|permission| claims.permissions.contains(permission)),
        )
        .peekable();

    if checks.peek().is_none() {
        return true;
    }

    if config.require_all {
        checks.all(|ok| ok)
    } else {
        checks.any(|ok| ok)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_claims_serialization() {
        let mut claims = Claims::new("user123", 1_234_567_890);
        claims.iat = Some(1_234_567_800);
        claims.aud = vec!["https://api.example.com".to_string()];
        claims.iss = Some("https://auth.example.com".to_string());

        let json = serde_json::to_string(&claims).unwrap();
        assert!(json.contains("user123"));
        assert!(json.contains("1234567890"));
    }
}
