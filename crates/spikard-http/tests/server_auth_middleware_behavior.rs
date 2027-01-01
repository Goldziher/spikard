#[path = "common/problems.rs"]
mod problems;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::json;
use spikard_core::router::JsonRpcMethodInfo;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    ApiKeyConfig, Claims, Handler, HandlerResult, HttpResponse, JsonRpcConfig, JwtConfig, Method, RequestData, Route,
    ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tower::ServiceExt;

const SECRET: &str = "a-test-secret-that-has-32-bytes!";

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
        jwt_auth: Some(JwtConfig::from_secret(SECRET)),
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

#[test]
fn an_empty_jwt_secret_stops_the_router_from_being_built() {
    let config = ServerConfig {
        jwt_auth: Some(JwtConfig::from_secret("")),
        ..Default::default()
    };

    let error = build_router_with_handlers_and_config(
        vec![(
            route(Method::Get, "/protected", "ok"),
            Arc::new(OkHandler) as Arc<dyn Handler>,
        )],
        config,
        Vec::new(),
    )
    .expect_err("an empty secret is rejected");

    assert_eq!(
        error.to_string(),
        "server.jwt_auth.key.secret: the HMAC secret has 0 bytes; use at least 32 bytes"
    );
}

#[tokio::test]
async fn jwt_auth_layer_accepts_valid_bearer_token() {
    let config = ServerConfig {
        jwt_auth: Some(JwtConfig::from_secret(SECRET)),
        ..Default::default()
    };

    let claims = Claims::new("user123", now_plus(60));
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(SECRET.as_bytes()).expect("non-empty secret"),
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
    let config = ServerConfig {
        jwt_auth: Some(JwtConfig::from_secret(SECRET)),
        ..Default::default()
    };

    let claims = Claims::new("claims-user", now_plus(60));
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(SECRET.as_bytes()).expect("non-empty secret"),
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

struct IdentityHandler;

impl Handler for IdentityHandler {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            Ok(HttpResponse::json(json!({
                "subject": request_data.claims().map(|claims| claims.sub.as_str()),
                "request_id": request_data.request_id(),
            })))
        })
    }
}

#[tokio::test]
async fn a_jsonrpc_method_sees_the_verified_claims_and_the_request_id() {
    let config = ServerConfig {
        jwt_auth: Some(JwtConfig::from_secret(SECRET)),
        jsonrpc: Some(JsonRpcConfig::default()),
        enable_request_id: true,
        ..Default::default()
    };
    let whoami = Route {
        jsonrpc_method: Some(JsonRpcMethodInfo {
            method_name: "whoami".to_string(),
            description: None,
            params_schema: None,
            result_schema: None,
            deprecated: false,
            tags: Vec::new(),
        }),
        ..route(Method::Post, "/whoami", "whoami")
    };
    let token = encode(
        &Header::default(),
        &Claims::new("rpc-user", now_plus(60)),
        &EncodingKey::from_secret(SECRET.as_bytes()).expect("non-empty secret"),
    )
    .expect("token");
    let router = build_router_with_handlers_and_config(
        vec![(whoami, Arc::new(IdentityHandler) as Arc<dyn Handler>)],
        config,
        Vec::new(),
    )
    .expect("router");

    let response = problems::checked(router)
        .oneshot(
            Request::post("/rpc")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .header("x-request-id", "rpc-1")
                .body(Body::from(
                    json!({"jsonrpc": "2.0", "method": "whoami", "id": 1}).to_string(),
                ))
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::OK);
    let body = response.into_body().collect().await.expect("collect").to_bytes();
    let answer: serde_json::Value = serde_json::from_slice(&body).expect("a JSON-RPC response");
    assert_eq!(answer["result"], json!({"subject": "rpc-user", "request_id": "rpc-1"}));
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
        api_key_auth: Some(ApiKeyConfig::from_keys(["k1"])),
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
        api_key_auth: Some(ApiKeyConfig::from_keys(["k1"])),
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
async fn api_key_auth_layer_accepts_valid_key_from_enabled_query_param() {
    let config = ServerConfig {
        api_key_auth: Some(ApiKeyConfig::from_keys(["k1"]).with_query_parameter("api_key")),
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
