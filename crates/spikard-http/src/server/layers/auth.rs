//! Step 8: authentication, then authorization.

use super::{LayerState, Step};
use crate::RequestData;
use crate::auth::{Claims, authorize};
use crate::error::Error;
use crate::server::policy::RoutePolicy;
use crate::telemetry::names;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Uri};
use axum::middleware::Next;
use axum::response::Response;
use std::sync::Arc;
use tracing::{Instrument, info_span};

/// Answer 401 or 403 when [`authenticate`] refuses the request.
///
/// Records [`Step::Authentication`]. Puts the claims in the extensions of the request
/// and in the `RequestData` that step 7 left there.
pub async fn enforce(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    state.probe.record(Step::Authentication);
    let policy = state.policy_of(request.extensions());
    let (mut parts, body) = request.into_parts();

    match authenticate(&policy, &parts.headers, &parts.uri).await {
        Ok(Some(claims)) => {
            parts.extensions.insert(claims.as_ref().clone());
            if let Some(data) = parts.extensions.get_mut::<RequestData>() {
                data.set_claims(claims);
            }
        }
        Ok(None) => {}
        Err(error) => return error.into_axum(),
    }
    next.run(Request::from_parts(parts, body)).await
}

/// Check the token, then the API key, then the authorization rules of a policy.
///
/// `policy.jwt` and `policy.api_key` are the verifiers to use: a public route does not have those of the server, so
/// this function does not look at `policy.public`. An authorization rule without claims refuses the request.
/// [`admit`](crate::server::pipeline::admit) calls it for each JSON-RPC call. A policy that checks something has a span.
///
/// # Errors
///
/// Returns [`Error::Unauthorized`] or [`Error::Forbidden`].
pub async fn authenticate(policy: &RoutePolicy, headers: &HeaderMap, uri: &Uri) -> Result<Option<Arc<Claims>>, Error> {
    let scheme = match (&policy.jwt, &policy.api_key) {
        (Some(_), Some(_)) => Some("jwt, api_key"),
        (Some(_), None) => Some("jwt"),
        (None, Some(_)) => Some("api_key"),
        (None, None) if policy.authorization.is_none() => return Ok(None),
        (None, None) => None,
    };
    let span = info_span!(names::AUTH_SPAN.name, { names::AUTH_SCHEME.name } = scheme);
    check(policy, headers, uri).instrument(span).await
}

async fn check(policy: &RoutePolicy, headers: &HeaderMap, uri: &Uri) -> Result<Option<Arc<Claims>>, Error> {
    let claims = match &policy.jwt {
        Some(verifier) => Some(Arc::new(verifier.authenticate(headers).await?)),
        None => None,
    };
    if let Some(verifier) = &policy.api_key {
        verifier.authenticate(headers, uri)?;
    }
    if let Some(rules) = &policy.authorization {
        authorize(rules, claims.as_deref())?;
    }
    Ok(claims)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::policy::PolicyResolver;
    use crate::server::route_table::RouteFamily;
    use crate::{ApiKeyConfig, AuthorizationConfig, JwtConfig, Route, ServerConfig};
    use axum::http::HeaderValue;
    use axum::http::header::AUTHORIZATION;
    use jsonwebtoken::{EncodingKey, Header, encode, get_current_timestamp};
    use serde_json::json;

    const SERVER_SECRET: &str = "a-server-secret-that-has-32-byte";
    const ROUTE_SECRET: &str = "a-route-secret-that-has-32-bytes";
    const BEARER: &str = "Bearer";
    const API_KEY: &str = "ApiKey";

    fn protected() -> ServerConfig {
        ServerConfig {
            jwt_auth: Some(JwtConfig::from_secret(SERVER_SECRET)),
            api_key_auth: Some(ApiKeyConfig::from_keys(["server-key"])),
            ..ServerConfig::default()
        }
    }

    #[allow(clippy::unnecessary_wraps, reason = "the policy field is an `Option`")]
    fn admins() -> Option<AuthorizationConfig> {
        Some(AuthorizationConfig {
            required_roles: vec!["admin".to_string()],
            ..AuthorizationConfig::default()
        })
    }

    fn policy(config: &ServerConfig, route: Route) -> Arc<RoutePolicy> {
        let route = Route {
            path: "/orders".to_string(),
            ..route
        };
        PolicyResolver::new(config)
            .expect("a valid configuration")
            .resolve(RouteFamily::User, "/orders", &route)
            .expect("a valid route")
    }

    fn headers(token: Option<(&str, &str)>, api_key: Option<&'static str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some((secret, role)) = token {
            let claims = json!({"sub": "user-1", "exp": get_current_timestamp() + 60, "roles": [role]});
            let key = EncodingKey::from_secret(secret.as_bytes()).expect("a usable secret");
            let token = encode(&Header::default(), &claims, &key).expect("the token encodes");
            let value = HeaderValue::from_str(&format!("Bearer {token}")).expect("a header value");
            headers.insert(AUTHORIZATION, value);
        }
        if let Some(api_key) = api_key {
            headers.insert("x-api-key", HeaderValue::from_static(api_key));
        }
        headers
    }

    async fn subject(policy: &RoutePolicy, headers: &HeaderMap) -> Result<Option<String>, Error> {
        let claims = authenticate(policy, headers, &Uri::from_static("/orders")).await?;
        Ok(claims.map(|claims| claims.sub.clone()))
    }

    fn assert_unauthorized(result: Result<Option<String>, Error>, expected: &str) {
        match result {
            Err(Error::Unauthorized { challenge, .. }) => assert_eq!(challenge, expected),
            other => panic!("expected the challenge {expected}, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_route_without_credentials_or_rules_accepts_everyone() {
        let policy = policy(&ServerConfig::default(), Route::default());

        assert_eq!(subject(&policy, &HeaderMap::new()).await.expect("accepted"), None);
    }

    #[tokio::test]
    async fn the_token_is_checked_before_the_api_key_and_both_are_required() {
        let policy = policy(&protected(), Route::default());
        let token = Some((SERVER_SECRET, "user"));

        assert_unauthorized(subject(&policy, &headers(None, None)).await, BEARER);
        assert_unauthorized(subject(&policy, &headers(None, Some("server-key"))).await, BEARER);
        assert_unauthorized(subject(&policy, &headers(token, None)).await, API_KEY);
        assert_unauthorized(subject(&policy, &headers(token, Some("other-key"))).await, API_KEY);
        assert_eq!(
            subject(&policy, &headers(token, Some("server-key")))
                .await
                .expect("accepted")
                .as_deref(),
            Some("user-1")
        );
    }

    #[tokio::test]
    async fn a_public_route_skips_only_the_credentials_of_the_server() {
        let config = ServerConfig {
            public_routes: vec!["/orders".to_string()],
            ..protected()
        };
        let open = policy(&config, Route::default());
        let own_token = policy(
            &config,
            Route {
                jwt_auth: Some(JwtConfig::from_secret(ROUTE_SECRET)),
                ..Route::default()
            },
        );

        assert_eq!(subject(&open, &HeaderMap::new()).await.expect("accepted"), None);
        assert_unauthorized(subject(&own_token, &HeaderMap::new()).await, BEARER);
        assert_unauthorized(
            subject(&own_token, &headers(Some((SERVER_SECRET, "user")), None)).await,
            BEARER,
        );
        assert_eq!(
            subject(&own_token, &headers(Some((ROUTE_SECRET, "user")), None))
                .await
                .expect("accepted")
                .as_deref(),
            Some("user-1")
        );
    }

    #[tokio::test]
    async fn an_authorization_rule_needs_claims_that_satisfy_it() {
        let with_token = policy(
            &ServerConfig::default(),
            Route {
                jwt_auth: Some(JwtConfig::from_secret(ROUTE_SECRET)),
                authorization: admins(),
                ..Route::default()
            },
        );
        let without_token = policy(
            &ServerConfig::default(),
            Route {
                authorization: admins(),
                ..Route::default()
            },
        );
        let admin = headers(Some((ROUTE_SECRET, "admin")), None);
        let user = headers(Some((ROUTE_SECRET, "user")), None);

        assert!(subject(&with_token, &admin).await.is_ok());
        for result in [subject(&with_token, &user).await, subject(&without_token, &admin).await] {
            assert!(matches!(result, Err(Error::Forbidden { .. })), "{result:?}");
        }
    }
}
