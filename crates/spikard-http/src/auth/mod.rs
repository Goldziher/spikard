//! Authentication middleware for JWT and API keys.
//!
//! This module provides tower middleware for authenticating requests using:
//! - JWT tokens (via the Authorization header)
//! - API keys (via custom headers)

use axum::{
    body::Body,
    extract::Request,
    http::{HeaderMap, HeaderValue, Uri},
    middleware::Next,
    response::Response,
};
use std::collections::HashSet;

use crate::{ApiKeyConfig, Error, SecretString};

pub use spikard_core::Claims;

#[cfg(all(feature = "jwks", not(target_arch = "wasm32")))]
mod jwks;
pub(crate) mod jwt;
mod keys;

/// The `WWW-Authenticate` challenge of a route that needs a JWT
const BEARER_CHALLENGE: &str = "Bearer";

/// The `WWW-Authenticate` challenge of a route that needs an API key
const API_KEY_CHALLENGE: &str = "ApiKey";

/// The 401 response. The reason stays on the server.
fn unauthorized(challenge: &'static str, reason: impl Into<String>) -> Response {
    Error::Unauthorized {
        reason: reason.into(),
        challenge: HeaderValue::from_static(challenge),
    }
    .into_axum()
}

fn forbidden(detail: &str) -> Response {
    Error::Forbidden {
        detail: detail.to_string(),
    }
    .into_axum()
}

/// API Key authentication middleware
///
/// Validates API keys from a custom header (default: X-API-Key) or query parameter.
/// Checks header first, then query parameter as fallback.
/// On success, the request proceeds to the next handler.
/// On failure, returns 401 Unauthorized with RFC 9457 Problem Details.
///
/// Coverage: Tested via integration tests (`auth_integration.rs`)
///
/// # Errors
/// Returns an error response when the API key is missing or invalid.
#[cfg(not(tarpaulin_include))]
#[allow(clippy::result_large_err)]
pub async fn api_key_auth_middleware(
    config: ApiKeyConfig,
    headers: HeaderMap,
    request: Request<Body>,
    next: Next,
) -> Result<Response, Response> {
    let valid_keys: HashSet<&str> = config.keys.iter().map(SecretString::expose_secret).collect();
    let header_name = config.effective_header_name();

    let uri = request.uri().clone();

    let api_key_from_header = headers.get(header_name).and_then(|v| v.to_str().ok());

    let api_key = api_key_from_header.map_or_else(|| extract_api_key_from_query(&uri), Some);

    let api_key = api_key.ok_or_else(|| unauthorized(API_KEY_CHALLENGE, "the request has no API key"))?;

    if !valid_keys.contains(api_key) {
        return Err(unauthorized(API_KEY_CHALLENGE, "the API key is unknown"));
    }

    Ok(next.run(request).await)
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
#[allow(clippy::result_large_err)]
pub async fn authorization_middleware(
    config: crate::AuthorizationConfig,
    request: Request<Body>,
    next: Next,
) -> Result<Response, Response> {
    let Some(claims) = request.extensions().get::<Claims>().cloned() else {
        return Err(forbidden(
            "Authorization requires an authenticated caller; no JWT claims were found on this request",
        ));
    };

    if !satisfies_authorization(&config, &claims) {
        return Err(forbidden(
            "The authenticated caller does not satisfy this route's authorization requirement",
        ));
    }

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

/// Extract API key from query parameters
///
/// Checks for common API key parameter names: api_key, apiKey, key
fn extract_api_key_from_query(uri: &Uri) -> Option<&str> {
    let query = uri.query()?;

    for param in query.split('&') {
        if let Some((key, value)) = param.split_once('=')
            && (key == "api_key" || key == "apiKey" || key == "key")
        {
            return Some(value);
        }
    }

    None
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

    #[test]
    fn test_extract_api_key_from_query_api_key() {
        let uri: axum::http::Uri = "/api/endpoint?api_key=secret123".parse().unwrap();
        let result = extract_api_key_from_query(&uri);
        assert_eq!(result, Some("secret123"));
    }

    #[test]
    fn test_extract_api_key_from_query_api_key_camel_case() {
        let uri: axum::http::Uri = "/api/endpoint?apiKey=mykey456".parse().unwrap();
        let result = extract_api_key_from_query(&uri);
        assert_eq!(result, Some("mykey456"));
    }

    #[test]
    fn test_extract_api_key_from_query_key() {
        let uri: axum::http::Uri = "/api/endpoint?key=testkey789".parse().unwrap();
        let result = extract_api_key_from_query(&uri);
        assert_eq!(result, Some("testkey789"));
    }

    #[test]
    fn test_extract_api_key_from_query_no_key() {
        let uri: axum::http::Uri = "/api/endpoint?foo=bar&baz=qux".parse().unwrap();
        let result = extract_api_key_from_query(&uri);
        assert_eq!(result, None);
    }

    #[test]
    fn test_extract_api_key_from_query_empty_string() {
        let uri: axum::http::Uri = "/api/endpoint".parse().unwrap();
        let result = extract_api_key_from_query(&uri);
        assert_eq!(result, None);
    }

    #[test]
    fn test_extract_api_key_from_query_multiple_params() {
        let uri: axum::http::Uri = "/api/endpoint?foo=bar&api_key=found&baz=qux".parse().unwrap();
        let result = extract_api_key_from_query(&uri);
        assert_eq!(result, Some("found"));
    }
}
