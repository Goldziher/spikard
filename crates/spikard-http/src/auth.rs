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
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use spikard_core::ProblemCode;

use crate::{ApiKeyConfig, Error, JwtConfig};

/// The `WWW-Authenticate` challenge of a route that needs a JWT
const BEARER_CHALLENGE: &str = "Bearer";

/// The `WWW-Authenticate` challenge of a route that needs an API key
const API_KEY_CHALLENGE: &str = "ApiKey";

/// Internal header key used to expose validated JWT claims to handlers.
pub const INTERNAL_JWT_CLAIMS_HEADER: &str = "x-spikard-jwt-claims";

/// JWT claims structure - can be extended based on needs
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub exp: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iat: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nbf: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aud: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iss: Option<String>,
    /// Roles granted to this caller, checked against `AuthorizationConfig::required_roles`.
    /// Additive field: absent/empty on tokens that don't carry roles, so existing JWT payloads
    /// keep deserializing unchanged. ~keep
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
    /// OAuth-style scopes granted to this caller, checked against
    /// `AuthorizationConfig::required_scopes`. ~keep
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    /// Fine-grained permissions granted to this caller, checked against
    /// `AuthorizationConfig::required_permissions`. ~keep
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<String>,
}

/// The 401 response. The reason stays on the server.
fn unauthorized(challenge: &'static str, reason: impl Into<String>) -> Response {
    Error::Unauthorized {
        reason: reason.into(),
        challenge: HeaderValue::from_static(challenge),
    }
    .into_axum()
}

/// The 500 response to a JWT setting that cannot be used. The reason goes to the log only.
fn configuration_error(reason: &str) -> Response {
    tracing::error!(reason, "invalid JWT configuration");
    Error::Rejected {
        code: ProblemCode::ConfigurationError,
        detail: None,
        retry_after: None,
    }
    .into_axum()
}

fn forbidden(detail: &str) -> Response {
    Error::Forbidden {
        detail: detail.to_string(),
    }
    .into_axum()
}

/// JWT authentication middleware
///
/// Validates JWT tokens from the Authorization header (Bearer scheme).
/// On success, the validated claims are available to downstream handlers.
/// On failure, returns 401 Unauthorized with RFC 9457 Problem Details.
///
/// Coverage: Tested via integration tests (`auth_integration.rs`)
///
/// # Errors
/// Returns an error response when the Authorization header is missing, malformed,
/// the token is invalid, or configuration is incorrect.
#[cfg(not(tarpaulin_include))]
// ~keep `Result<Response, Response>` is axum's middleware contract, not a choice: both
// variants must be a `Response` for `from_fn`/`from_fn_with_state` to accept the handler,
// so the `Err` variant cannot be boxed without breaking the signature. Matches the
// existing allows on the validation middleware in this crate.
#[allow(clippy::result_large_err)]
pub async fn jwt_auth_middleware(
    config: JwtConfig,
    headers: HeaderMap,
    request: Request<Body>,
    next: Next,
) -> Result<Response, Response> {
    let auth_header = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| unauthorized(BEARER_CHALLENGE, "the Authorization header is missing or not text"))?;

    let token = auth_header.strip_prefix("Bearer ").ok_or_else(|| {
        unauthorized(
            BEARER_CHALLENGE,
            "the Authorization header does not use the Bearer scheme",
        )
    })?;

    let parts = token.split('.').count();
    if parts != 3 {
        return Err(unauthorized(
            BEARER_CHALLENGE,
            format!("the token has {parts} parts instead of 3"),
        ));
    }

    let algorithm = parse_algorithm(&config.algorithm)
        .map_err(|_| configuration_error(&format!("unsupported algorithm: {}", config.algorithm)))?;

    let mut validation = Validation::new(algorithm);
    if let Some(ref aud) = config.audience {
        validation.set_audience(aud);
    }
    if let Some(ref iss) = config.issuer {
        validation.set_issuer(std::slice::from_ref(iss));
    }
    validation.leeway = config.leeway;
    validation.validate_nbf = true;

    let decoding_key = DecodingKey::from_secret(config.secret.as_bytes())
        .map_err(|e| configuration_error(&format!("invalid JWT secret: {e}")))?;
    let token_data = decode::<Claims>(token, &decoding_key, &validation)
        .map_err(|e| unauthorized(BEARER_CHALLENGE, format!("the token is invalid: {e}")))?;

    let mut request = request;
    request.extensions_mut().insert(token_data.claims);

    Ok(next.run(request).await)
}

/// Parse JWT algorithm string to jsonwebtoken Algorithm enum
fn parse_algorithm(alg: &str) -> Result<Algorithm, String> {
    match alg {
        "HS256" => Ok(Algorithm::HS256),
        "HS384" => Ok(Algorithm::HS384),
        "HS512" => Ok(Algorithm::HS512),
        "RS256" => Ok(Algorithm::RS256),
        "RS384" => Ok(Algorithm::RS384),
        "RS512" => Ok(Algorithm::RS512),
        "ES256" => Ok(Algorithm::ES256),
        "ES384" => Ok(Algorithm::ES384),
        "PS256" => Ok(Algorithm::PS256),
        "PS384" => Ok(Algorithm::PS384),
        "PS512" => Ok(Algorithm::PS512),
        _ => Err(format!("Unsupported algorithm: {alg}")),
    }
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
    let valid_keys: HashSet<String> = config.keys.into_iter().collect();

    let uri = request.uri().clone();

    let api_key_from_header = headers.get(&config.header_name).and_then(|v| v.to_str().ok());

    let api_key = api_key_from_header.map_or_else(|| extract_api_key_from_query(&uri), Some);

    let api_key = api_key.ok_or_else(|| unauthorized(API_KEY_CHALLENGE, "the request has no API key"))?;

    if !valid_keys.contains(api_key) {
        return Err(unauthorized(API_KEY_CHALLENGE, "the API key is unknown"));
    }

    Ok(next.run(request).await)
}

/// Authorization middleware enforcing per-route role/scope/permission requirements.
///
/// Reads the `Claims` request extension populated by [`jwt_auth_middleware`]. A route that
/// configures `authorization` without JWT auth running first (route-level or global) has no
/// claims to check against and fails closed with 403 rather than silently allowing the request
/// through. This is deliberately layered to run *after* `jwt_auth_middleware` (see the per-route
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
    fn test_parse_algorithm() {
        assert!(matches!(parse_algorithm("HS256"), Ok(Algorithm::HS256)));
        assert!(matches!(parse_algorithm("HS384"), Ok(Algorithm::HS384)));
        assert!(matches!(parse_algorithm("HS512"), Ok(Algorithm::HS512)));
        assert!(matches!(parse_algorithm("RS256"), Ok(Algorithm::RS256)));
        assert!(matches!(parse_algorithm("RS384"), Ok(Algorithm::RS384)));
        assert!(matches!(parse_algorithm("RS512"), Ok(Algorithm::RS512)));
        assert!(matches!(parse_algorithm("ES256"), Ok(Algorithm::ES256)));
        assert!(matches!(parse_algorithm("ES384"), Ok(Algorithm::ES384)));
        assert!(matches!(parse_algorithm("PS256"), Ok(Algorithm::PS256)));
        assert!(matches!(parse_algorithm("PS384"), Ok(Algorithm::PS384)));
        assert!(matches!(parse_algorithm("PS512"), Ok(Algorithm::PS512)));
        assert!(parse_algorithm("INVALID").is_err());
    }

    #[test]
    fn test_claims_serialization() {
        let claims = Claims {
            sub: "user123".to_string(),
            exp: 1234567890,
            iat: Some(1234567800),
            nbf: None,
            aud: Some(vec!["https://api.example.com".to_string()]),
            iss: Some("https://auth.example.com".to_string()),
            roles: vec![],
            scopes: vec![],
            permissions: vec![],
        };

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
