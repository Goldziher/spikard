//! Per-route authorization: `Route.authorization` enforces role/scope/permission requirements
//! against the `Claims` populated by JWT auth. Step 8 of the pipeline (ADR 0028)
//! authenticates first and then authorizes, so these tests combine both.

#[path = "common/problems.rs"]
mod problems;

use axum::http::StatusCode;
use jsonwebtoken::{EncodingKey, Header, encode};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    AuthorizationConfig, Claims, Handler, HandlerResult, HttpResponse, JwtConfig, RequestData, Route, ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SECRET: &str = "a-test-secret-that-has-32-bytes!";

struct OkHandler;

impl Handler for OkHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(HttpResponse::text("ok")) })
    }
}

fn now_plus(seconds: u64) -> usize {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("time");
    usize::try_from((now + Duration::from_secs(seconds)).as_secs()).expect("timestamp fits usize")
}

fn jwt_config() -> JwtConfig {
    JwtConfig::from_secret(SECRET)
}

fn admin_only_route() -> Route {
    Route {
        method: "GET".parse().unwrap(),
        path: "/admin".to_string(),
        handler_name: "ok".to_string(),
        jwt_auth: Some(jwt_config()),
        authorization: Some(AuthorizationConfig {
            required_roles: vec!["admin".to_string()],
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn jwt_only_route() -> Route {
    Route {
        method: "GET".parse().unwrap(),
        path: "/jwt-only".to_string(),
        handler_name: "ok".to_string(),
        jwt_auth: Some(jwt_config()),
        ..Default::default()
    }
}

/// `authorization` without a `jwt_auth` of its own, so it needs the one of the server.
fn authz_only_route() -> Route {
    Route {
        method: "GET".parse().unwrap(),
        path: "/authz-only".to_string(),
        handler_name: "ok".to_string(),
        authorization: Some(AuthorizationConfig {
            required_roles: vec!["admin".to_string()],
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn build_router() -> axum::Router {
    let config = ServerConfig::default();
    build_router_with_handlers_and_config(
        vec![
            (admin_only_route(), Arc::new(OkHandler) as Arc<dyn Handler>),
            (jwt_only_route(), Arc::new(OkHandler) as Arc<dyn Handler>),
        ],
        config,
        Vec::new(),
    )
    .expect("router")
}

fn token_with_roles(roles: Vec<String>) -> String {
    let mut claims = Claims::new("user-1", now_plus(3600));
    claims.roles = roles;
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(SECRET.as_bytes()).expect("non-empty secret"),
    )
    .expect("token encodes")
}

#[tokio::test]
async fn route_with_required_role_rejects_caller_missing_it() {
    let server = problems::server(build_router());
    let response = server
        .get("/admin")
        .add_header(
            "authorization",
            format!("Bearer {}", token_with_roles(vec!["user".to_string()])),
        )
        .await;
    assert_eq!(response.status_code(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn route_with_required_role_accepts_caller_with_it() {
    let server = problems::server(build_router());
    let response = server
        .get("/admin")
        .add_header(
            "authorization",
            format!("Bearer {}", token_with_roles(vec!["admin".to_string()])),
        )
        .await;
    assert_eq!(response.status_code(), StatusCode::OK);
}

/// Without any `jwt_auth` no request ever has `Claims`, so the server does not start.
#[test]
fn route_with_authorization_but_no_jwt_auth_is_rejected_at_startup() {
    let routes = vec![(authz_only_route(), Arc::new(OkHandler) as Arc<dyn Handler>)];

    let error = build_router_with_handlers_and_config(routes, ServerConfig::default(), Vec::new())
        .expect_err("nothing can authorize a request");

    assert!(error.to_string().contains("jwt_auth"), "{error}");
}

#[tokio::test]
async fn route_without_authorization_config_ignores_roles() {
    let server = problems::server(build_router());
    let response = server
        .get("/jwt-only")
        .add_header("authorization", format!("Bearer {}", token_with_roles(vec![])))
        .await;
    assert_eq!(
        response.status_code(),
        StatusCode::OK,
        "a route with `jwt_auth` but no `authorization` config must accept any authenticated \
         caller regardless of roles — otherwise authorization would be leaking onto routes that \
         never asked for it"
    );
}

/// `public_routes` turns off the authentication of the server, but the rule needs the claims of its token.
#[tokio::test]
async fn a_public_route_with_authorization_reads_the_token_of_the_server() {
    let config = ServerConfig {
        jwt_auth: Some(jwt_config()),
        public_routes: vec!["/authz-only".to_string()],
        ..ServerConfig::default()
    };
    let router = build_router_with_handlers_and_config(
        vec![(authz_only_route(), Arc::new(OkHandler) as Arc<dyn Handler>)],
        config,
        Vec::new(),
    )
    .expect("router");
    let server = problems::server(router);

    let anonymous = server.get("/authz-only").await;
    assert_eq!(anonymous.status_code(), StatusCode::UNAUTHORIZED);
    for (role, status) in [("user", StatusCode::FORBIDDEN), ("admin", StatusCode::OK)] {
        let token = token_with_roles(vec![role.to_string()]);
        let response = server
            .get("/authz-only")
            .add_header("authorization", format!("Bearer {token}"))
            .await;
        assert_eq!(response.status_code(), status, "{role}");
    }
}
