#[path = "common/problems.rs"]
mod problems;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::json;
use spikard_http::server::build_router_with_handlers_and_config;
use spikard_http::{
    ApiKeyConfig, Claims, Handler, HandlerResult, HttpResponse, JwtConfig, Method, RequestData, Route, ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tower::ServiceExt;

struct OkHandler;

impl Handler for OkHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(HttpResponse::text("ok")) })
    }
}

struct ClaimsEchoHandler;

impl Handler for ClaimsEchoHandler {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(HttpResponse::json(json!(request_data.claims()))) })
    }
}

fn route(method: Method, path: &str, handler_name: &str) -> Route {
    Route {
        method,
        path: path.to_string(),
        handler_name: handler_name.to_string(),
        ..Default::default()
    }
}

fn now_plus(seconds: u64) -> usize {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("time");
    usize::try_from((now + Duration::from_secs(seconds)).as_secs()).expect("timestamp fits usize")
}

#[tokio::test]
async fn jwt_auth_layer_rejects_missing_authorization() {
    let config = ServerConfig {
        jwt_auth: Some(JwtConfig {
            secret: "secret".to_string(),
            algorithm: "HS256".to_string(),
            audience: None,
            issuer: None,
            leeway: 0,
        }),
        ..Default::default()
    };

    let router = build_router_with_handlers_and_config(
        vec![(
            route(Method::Get, "/protected", "ok"),
            Arc::new(OkHandler) as Arc<dyn Handler>,
        )],
        config,
        Vec::new(),
    )
    .expect("router");

    let response = problems::checked(router)
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/protected")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn jwt_auth_layer_reports_an_empty_secret_as_a_configuration_error() {
    let config = ServerConfig {
        jwt_auth: Some(JwtConfig {
            secret: String::new(),
            algorithm: "HS256".to_string(),
            audience: None,
            issuer: None,
            leeway: 0,
        }),
        ..Default::default()
    };

    let router = build_router_with_handlers_and_config(
        vec![(
            route(Method::Get, "/protected", "ok"),
            Arc::new(OkHandler) as Arc<dyn Handler>,
        )],
        config,
        Vec::new(),
    )
    .expect("router");

    let response = problems::checked(router)
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/protected")
                .header("authorization", "Bearer header.payload.signature")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(problems::read_problem(response).await.code, "configuration_error");
}

#[tokio::test]
async fn jwt_auth_layer_accepts_valid_bearer_token() {
    let secret = "secret";
    let config = ServerConfig {
        jwt_auth: Some(JwtConfig {
            secret: secret.to_string(),
            algorithm: "HS256".to_string(),
            audience: None,
            issuer: None,
            leeway: 0,
        }),
        ..Default::default()
    };

    let claims = Claims::new("user123", now_plus(60));
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()).expect("non-empty secret"),
    )
    .expect("token");

    let router = build_router_with_handlers_and_config(
        vec![(
            route(Method::Get, "/protected", "ok"),
            Arc::new(OkHandler) as Arc<dyn Handler>,
        )],
        config,
        Vec::new(),
    )
    .expect("router");

    let response = problems::checked(router)
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/protected")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn handler_sees_the_verified_claims() {
    let secret = "secret";
    let config = ServerConfig {
        jwt_auth: Some(JwtConfig {
            secret: secret.to_string(),
            algorithm: "HS256".to_string(),
            audience: None,
            issuer: None,
            leeway: 0,
        }),
        ..Default::default()
    };

    let claims = Claims::new("claims-user", now_plus(60));
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()).expect("non-empty secret"),
    )
    .expect("token");

    let router = build_router_with_handlers_and_config(
        vec![(
            route(Method::Get, "/protected", "claims"),
            Arc::new(ClaimsEchoHandler) as Arc<dyn Handler>,
        )],
        config,
        Vec::new(),
    )
    .expect("router");

    let response = problems::checked(router)
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/protected")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::OK);
    let body = response.into_body().collect().await.expect("collect").to_bytes();
    let claims_json: serde_json::Value = serde_json::from_slice(&body).expect("valid claims json");
    assert_eq!(claims_json["sub"], "claims-user");
}

#[tokio::test]
async fn handler_sees_no_claims_without_a_token() {
    let router = build_router_with_handlers_and_config(
        vec![(
            route(Method::Get, "/open", "claims"),
            Arc::new(ClaimsEchoHandler) as Arc<dyn Handler>,
        )],
        ServerConfig::default(),
        Vec::new(),
    )
    .expect("router");

    let response = problems::checked(router)
        .oneshot(Request::get("/open").body(Body::empty()).expect("request"))
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::OK);
    let body = response.into_body().collect().await.expect("collect").to_bytes();
    assert_eq!(body.as_ref(), b"null");
}

#[tokio::test]
async fn api_key_auth_layer_rejects_missing_key() {
    let config = ServerConfig {
        api_key_auth: Some(ApiKeyConfig {
            keys: vec!["k1".to_string()],
            header_name: "X-API-Key".to_string(),
        }),
        ..Default::default()
    };

    let router = build_router_with_handlers_and_config(
        vec![(
            route(Method::Get, "/protected", "ok"),
            Arc::new(OkHandler) as Arc<dyn Handler>,
        )],
        config,
        Vec::new(),
    )
    .expect("router");

    let response = problems::checked(router)
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/protected")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn api_key_auth_layer_accepts_valid_key_from_header() {
    let config = ServerConfig {
        api_key_auth: Some(ApiKeyConfig {
            keys: vec!["k1".to_string()],
            header_name: "X-API-Key".to_string(),
        }),
        ..Default::default()
    };

    let router = build_router_with_handlers_and_config(
        vec![(
            route(Method::Get, "/protected", "ok"),
            Arc::new(OkHandler) as Arc<dyn Handler>,
        )],
        config,
        Vec::new(),
    )
    .expect("router");

    let response = problems::checked(router)
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/protected")
                .header("x-api-key", "k1")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn api_key_auth_layer_accepts_valid_key_from_query_param() {
    let config = ServerConfig {
        api_key_auth: Some(ApiKeyConfig {
            keys: vec!["k1".to_string()],
            header_name: "X-API-Key".to_string(),
        }),
        ..Default::default()
    };

    let router = build_router_with_handlers_and_config(
        vec![(
            route(Method::Get, "/protected", "ok"),
            Arc::new(OkHandler) as Arc<dyn Handler>,
        )],
        config,
        Vec::new(),
    )
    .expect("router");

    let response = problems::checked(router)
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/protected?api_key=k1")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::OK);
}
