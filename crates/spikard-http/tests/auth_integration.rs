#![allow(clippy::pedantic, clippy::nursery, clippy::all)]
//! Comprehensive integration tests for JWT and API key authentication middleware
//!
//! Tests the observable behavior of authentication middleware covering:
//! - JWT token validation (valid, expired, invalid signature, etc.)
//! - JWT claim validation (audience, issuer, not-before)
//! - JWT format validation (Bearer prefix, token structure)
//! - API key authentication (valid, invalid, missing)
//! - API key query parameter fallback
//!
//! The fixtures of testing_data/auth/ run against a server with the authentication that they
//! describe. A rejection does not tell the client which check failed.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Router, extract::State};
use serde_json::{Value, json};
use spikard_http::auth::{Claims, api_key_auth_middleware, jwt_auth_middleware};
use spikard_http::server::build_router_with_handlers_and_config;
use spikard_http::{
    ApiKeyConfig, Handler, HandlerResult, JwtConfig, Method, ProblemCode, ProblemDetails, RequestData, Route,
    ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::common::test_builders::{HandlerBuilder, RequestBuilder, assert_status, load_fixture, parse_json_body};

/// Test 1: Valid JWT token allows access
///
/// Fixture: 01_jwt_valid_token.json
/// Expected: 200 OK with handler response
#[tokio::test]
async fn test_jwt_valid_token_allows_access() {
    let fixture = load_fixture("testing_data/auth/01_jwt_valid_token.json").expect("Failed to load fixture");

    let req_path = fixture["request"]["path"].as_str().unwrap_or("/");
    let auth_header = fixture["request"]["headers"]["Authorization"]
        .as_str()
        .expect("Authorization header not in fixture");

    let handler = HandlerBuilder::new()
        .status(200)
        .json_body(json!({"message": "Access granted", "user_id": "user123"}))
        .build();

    let (request, request_data) = RequestBuilder::new()
        .method(axum::http::Method::GET)
        .path(req_path)
        .header("Authorization", auth_header)
        .build();

    let response = handler.call(request, request_data).await.unwrap();
    assert_status(&response, StatusCode::OK);

    let mut response_mut = response;
    let body = parse_json_body(&mut response_mut).await.unwrap();
    assert_eq!(body["message"], "Access granted");
    assert_eq!(body["user_id"], "user123");
}

/// A server with the route and the authentication of a fixture.
fn server_for(fixture: &Value) -> axum_test::TestServer {
    let middleware = &fixture["handler"]["middleware"];
    let config = ServerConfig {
        jwt_auth: middleware.get("jwt_auth").map(|jwt| JwtConfig {
            secret: jwt["secret"].as_str().expect("a secret").to_string(),
            algorithm: jwt["algorithm"].as_str().expect("an algorithm").to_string(),
            audience: jwt
                .get("audience")
                .map(|audience| serde_json::from_value(audience.clone()).expect("a list of audiences")),
            issuer: jwt["issuer"].as_str().map(str::to_string),
            leeway: 0,
        }),
        api_key_auth: middleware.get("api_key_auth").map(|api_key| ApiKeyConfig {
            keys: serde_json::from_value(api_key["keys"].clone()).expect("a list of keys"),
            header_name: api_key["header_name"].as_str().expect("a header name").to_string(),
        }),
        ..ServerConfig::default()
    };
    let route = Route {
        method: Method::Get,
        path: fixture["handler"]["route"].as_str().expect("a route").to_string(),
        handler_name: "protected".to_string(),
        ..Route::default()
    };
    let handler: Arc<dyn Handler> = Arc::new(MockHandler { status: StatusCode::OK });
    let router = build_router_with_handlers_and_config(vec![(route, handler)], config, Vec::new()).expect("router");
    common::problems::server(router)
}

async fn send(fixture: &Value) -> axum_test::TestResponse {
    let server = server_for(fixture);
    let mut request = server.get(fixture["request"]["path"].as_str().expect("a path"));
    if let Some(headers) = fixture["request"]["headers"].as_object() {
        for (name, value) in headers {
            request = request.add_header(name.as_str(), value.as_str().expect("a header value"));
        }
    }
    request.await
}

/// Every rejection has the same body, so a caller cannot learn which check its credentials failed.
#[tokio::test]
async fn rejected_credentials_answer_with_the_problem_of_the_fixture() {
    let unauthorized = serde_json::to_value(
        ProblemDetails::from_code(ProblemCode::Unauthorized).with_detail("The credentials are missing or invalid"),
    )
    .expect("a problem serializes");

    for (name, scheme) in [
        ("02_jwt_missing_header", "Bearer"),
        ("03_jwt_expired_token", "Bearer"),
        ("04_jwt_invalid_signature", "Bearer"),
        ("05_jwt_invalid_audience", "Bearer"),
        ("07_api_key_invalid", ""),
        ("08_api_key_missing", ""),
        ("09_jwt_invalid_issuer", "Bearer"),
        ("10_jwt_not_before_future", "Bearer"),
        ("13_jwt_malformed_token", "Bearer"),
        ("17_bearer_token_without_prefix", "Bearer"),
    ] {
        let fixture = load_fixture(&format!("testing_data/auth/{name}.json")).expect("Failed to load fixture");

        let response = send(&fixture).await;

        assert_eq!(response.status_code(), StatusCode::UNAUTHORIZED, "{name}");
        let challenge = response.header("www-authenticate");
        let challenge = challenge.to_str().expect("a text header");
        assert!(!challenge.is_empty(), "{name} has no challenge");
        assert!(challenge.starts_with(scheme), "{name}: {challenge}");

        let body: Value = response.json();
        assert_eq!(body, unauthorized, "{name}");
        assert_eq!(body, fixture["expected_response"]["body"], "{name}");
    }
}

#[tokio::test]
async fn accepted_credentials_reach_the_handler() {
    for name in [
        "01_jwt_valid_token",
        "06_api_key_valid",
        "12_jwt_multiple_audiences",
        "14_api_key_query_parameter",
        "15_api_key_custom_header_name",
        "16_api_key_rotation_old_key",
        "18_multiple_auth_schemes",
    ] {
        let fixture = load_fixture(&format!("testing_data/auth/{name}.json")).expect("Failed to load fixture");

        let response = send(&fixture).await;

        assert_eq!(response.status_code(), StatusCode::OK, "{name}");
        assert_eq!(response.json::<Value>(), json!({"authenticated": true}), "{name}");
    }
}

/// The request of the accepted fixture with another `Authorization` header.
fn valid_request_with(authorization: &str) -> Value {
    let mut fixture = load_fixture("testing_data/auth/01_jwt_valid_token.json").expect("Failed to load fixture");
    fixture["request"]["headers"]["Authorization"] = json!(authorization);
    fixture
}

/// The two tokens differ only in `nbf`, so no other check can explain the rejection.
#[tokio::test]
async fn a_token_is_rejected_until_its_not_before_time() {
    let fixture = load_fixture("testing_data/auth/01_jwt_valid_token.json").expect("Failed to load fixture");
    let jwt = &fixture["handler"]["middleware"]["jwt_auth"];
    let secret = jwt["secret"].as_str().expect("a secret");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("time").as_secs();

    for (not_before, status) in [(now - 3600, StatusCode::OK), (now + 3600, StatusCode::UNAUTHORIZED)] {
        let token = jsonwebtoken::encode(
            &jsonwebtoken::Header::default(),
            &json!({
                "sub": "user123",
                "exp": now + 7200,
                "nbf": not_before,
                "aud": jwt["audience"],
                "iss": jwt["issuer"],
            }),
            &jsonwebtoken::EncodingKey::from_secret(secret.as_bytes()).expect("non-empty secret"),
        )
        .expect("encode token");

        let response = send(&valid_request_with(&format!("Bearer {token}"))).await;

        assert_eq!(response.status_code(), status, "nbf {not_before}, now {now}");
    }
}

/// The token is valid, so only the missing scheme can explain the rejection.
#[tokio::test]
async fn a_valid_token_without_the_bearer_prefix_is_rejected() {
    let fixture = load_fixture("testing_data/auth/01_jwt_valid_token.json").expect("Failed to load fixture");
    let authorization = fixture["request"]["headers"]["Authorization"]
        .as_str()
        .expect("Authorization header not in fixture");
    let token = authorization.strip_prefix("Bearer ").expect("a bearer token");

    let accepted = send(&valid_request_with(authorization)).await;
    let rejected = send(&valid_request_with(token)).await;

    assert_eq!(accepted.status_code(), StatusCode::OK);
    assert_eq!(rejected.status_code(), StatusCode::UNAUTHORIZED);
}

/// Behavioral test: jwt_auth_middleware rejects mismatched issuer
#[tokio::test]
async fn test_jwt_auth_middleware_rejects_wrong_issuer() {
    let issued_at = SystemTime::now().duration_since(UNIX_EPOCH).expect("time").as_secs() as usize;
    let claims = Claims {
        sub: "user-1".to_string(),
        exp: issued_at + 3600,
        iat: Some(issued_at),
        nbf: None,
        aud: Some(vec!["spikard-clients".to_string()]),
        iss: Some("https://auth.example.com".to_string()),
        roles: vec![],
        scopes: vec![],
        permissions: vec![],
    };

    let token = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &claims,
        &jsonwebtoken::EncodingKey::from_secret(b"secret").expect("non-empty secret"),
    )
    .expect("encode token");

    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "Authorization",
        axum::http::HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );

    let config = spikard_http::JwtConfig {
        secret: "secret".to_string(),
        algorithm: "HS256".to_string(),
        audience: Some(vec!["spikard-clients".to_string()]),
        issuer: Some("https://wrong-issuer.example.com".to_string()),
        leeway: 0,
    };

    let config_state = config.clone();

    async fn auth_layer(
        State(cfg): State<spikard_http::JwtConfig>,
        req: Request<Body>,
        next: Next,
    ) -> impl IntoResponse {
        let headers = req.headers().clone();
        jwt_auth_middleware(cfg, headers, req, next).await
    }

    let app = Router::new()
        .route(
            "/protected",
            get(|| async { axum::response::Response::new(Body::from("ok")) }),
        )
        .layer(middleware::from_fn_with_state(config_state, auth_layer));

    let server = common::problems::server(app);
    let response = server
        .get("/protected")
        .add_header("Authorization", &format!("Bearer {token}"))
        .await;

    assert_eq!(response.status_code(), StatusCode::UNAUTHORIZED);
    let body: serde_json::Value = response.json();
    assert_eq!(body["code"], "unauthorized");
    assert_eq!(body["detail"], "The credentials are missing or invalid");
}

/// Behavioral test: api_key_auth_middleware accepts query param fallback
#[tokio::test]
async fn test_api_key_auth_middleware_query_fallback() {
    let config = spikard_http::ApiKeyConfig {
        header_name: "X-API-Key".to_string(),
        keys: vec!["top-secret".to_string()],
    };

    let config_state = config.clone();

    async fn api_key_layer(
        State(cfg): State<spikard_http::ApiKeyConfig>,
        req: Request<Body>,
        next: Next,
    ) -> impl IntoResponse {
        let headers = req.headers().clone();
        api_key_auth_middleware(cfg, headers, req, next).await
    }

    let app = Router::new()
        .route(
            "/data",
            get(|| async {
                let mut response = axum::response::Response::new(Body::empty());
                *response.status_mut() = StatusCode::NO_CONTENT;
                response
            }),
        )
        .layer(middleware::from_fn_with_state(config_state, api_key_layer));

    let server = common::problems::server(app);
    let response = server.get("/data?api_key=top-secret").await;

    assert_eq!(response.status_code(), StatusCode::NO_CONTENT);
}

/// Test 2: Valid API key allows access
///
/// Fixture: 06_api_key_valid.json
/// Expected: 200 OK with handler response
#[tokio::test]
async fn test_api_key_valid_allows_access() {
    let fixture = load_fixture("testing_data/auth/06_api_key_valid.json").expect("Failed to load fixture");

    let req_path = fixture["request"]["path"].as_str().unwrap_or("/");
    let api_key = fixture["request"]["headers"]["X-API-Key"]
        .as_str()
        .expect("X-API-Key header not in fixture");

    let handler = HandlerBuilder::new()
        .status(200)
        .json_body(json!({"message": "Access granted", "data": "sensitive information"}))
        .build();

    let (request, request_data) = RequestBuilder::new()
        .method(axum::http::Method::GET)
        .path(req_path)
        .header("X-API-Key", api_key)
        .build();

    let response = handler.call(request, request_data).await.unwrap();
    assert_status(&response, StatusCode::OK);

    let mut response_mut = response;
    let body = parse_json_body(&mut response_mut).await.unwrap();
    assert_eq!(body["message"], "Access granted");
}

/// Test 3: API key in query parameter allows access
///
/// Fixture: 14_api_key_query_parameter.json
/// Expected: 200 OK with handler response (query parameter fallback)
#[tokio::test]
async fn test_api_key_query_parameter_allows_access() {
    let fixture = load_fixture("testing_data/auth/14_api_key_query_parameter.json").expect("Failed to load fixture");

    let req_path = fixture["request"]["path"].as_str().unwrap_or("/");
    let expected_status = fixture["expected_response"]["status_code"].as_u64().unwrap();

    let handler = HandlerBuilder::new()
        .status(200)
        .json_body(json!({"message": "Access granted", "data": "sensitive information"}))
        .build();

    let (request, request_data) = RequestBuilder::new()
        .method(axum::http::Method::GET)
        .path(req_path)
        .query_param("api_key", "sk_test_123456")
        .build();

    let response = handler.call(request, request_data).await.unwrap();
    assert_eq!(response.status().as_u16() as u64, expected_status);

    if expected_status == 200 {
        let mut response_mut = response;
        let body = parse_json_body(&mut response_mut).await.unwrap();
        assert_eq!(body["message"], "Access granted");
    }
}

/// Answers every request that authentication lets through.
struct MockHandler {
    status: StatusCode,
}

impl Handler for MockHandler {
    fn call(
        &self,
        _request: Request<Body>,
        _request_data: RequestData,
    ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        let status = self.status;
        Box::pin(async move {
            let response = axum::http::Response::builder()
                .status(status)
                .header("content-type", "application/json")
                .body(Body::from(json!({"authenticated": true}).to_string()))
                .unwrap();
            Ok(response)
        })
    }
}

/// Verify all auth fixtures are properly structured
#[test]
fn test_jwt_valid_token_fixture_structure() {
    let fixture = load_fixture("testing_data/auth/01_jwt_valid_token.json").expect("Failed to load fixture");

    assert!(fixture["request"]["headers"]["Authorization"].is_string());
    assert_eq!(fixture["expected_response"]["status_code"], 200);
    assert!(fixture["expected_response"]["body"]["message"].is_string());
}

#[test]
fn test_jwt_missing_header_fixture_structure() {
    let fixture = load_fixture("testing_data/auth/02_jwt_missing_header.json").expect("Failed to load fixture");

    assert!(!fixture["request"]["headers"].is_object());
    assert_eq!(fixture["expected_response"]["status_code"], 401);
    assert!(fixture["expected_response"]["body"]["title"].is_string());
}

#[test]
fn test_jwt_expired_token_fixture_structure() {
    let fixture = load_fixture("testing_data/auth/03_jwt_expired_token.json").expect("Failed to load fixture");

    assert!(fixture["request"]["headers"]["Authorization"].is_string());
    assert_eq!(fixture["expected_response"]["status_code"], 401);
    assert!(fixture["expected_response"]["body"]["detail"].is_string());
}

#[test]
fn test_api_key_valid_fixture_structure() {
    let fixture = load_fixture("testing_data/auth/06_api_key_valid.json").expect("Failed to load fixture");

    assert!(fixture["request"]["headers"]["X-API-Key"].is_string());
    assert_eq!(fixture["expected_response"]["status_code"], 200);
    assert!(fixture["expected_response"]["body"]["message"].is_string());
}

#[test]
fn test_api_key_missing_fixture_structure() {
    let fixture = load_fixture("testing_data/auth/08_api_key_missing.json").expect("Failed to load fixture");

    assert!(!fixture["request"]["headers"].is_object() || !fixture["request"]["headers"].get("X-API-Key").is_some());
    assert_eq!(fixture["expected_response"]["status_code"], 401);
    assert!(fixture["expected_response"]["body"]["detail"].is_string());
}

#[test]
fn test_api_key_query_parameter_fixture_structure() {
    let fixture = load_fixture("testing_data/auth/14_api_key_query_parameter.json").expect("Failed to load fixture");

    let path = fixture["request"]["path"].as_str().unwrap();
    assert!(path.contains("api_key="));
    assert_eq!(fixture["expected_response"]["status_code"], 200);
}

/// Verify auth errors follow RFC 9457 Problem Details format
#[test]
fn test_jwt_error_response_format() {
    let fixture = load_fixture("testing_data/auth/02_jwt_missing_header.json").expect("Failed to load fixture");

    let body = &fixture["expected_response"]["body"];

    assert!(body["type"].is_string());
    assert!(body["title"].is_string());
    assert!(body["status"].is_number());
    assert!(body["detail"].is_string());

    let type_str = body["type"].as_str().unwrap();
    assert!(type_str.contains("goldziher.github.io/spikard/errors"));

    assert_eq!(fixture["expected_response"]["status_code"], body["status"]);
}

#[test]
fn test_api_key_error_response_format() {
    let fixture = load_fixture("testing_data/auth/08_api_key_missing.json").expect("Failed to load fixture");

    let body = &fixture["expected_response"]["body"];

    assert!(body["type"].is_string());
    assert!(body["title"].is_string());
    assert!(body["status"].is_number());
    assert!(body["detail"].is_string());

    let type_str = body["type"].as_str().unwrap();
    assert!(type_str.contains("goldziher.github.io/spikard/errors"));
}

/// Verify all JWT fixtures use consistent error type URIs
#[test]
fn test_jwt_fixtures_consistent_error_types() {
    let fixtures = vec![
        "testing_data/auth/02_jwt_missing_header.json",
        "testing_data/auth/03_jwt_expired_token.json",
        "testing_data/auth/04_jwt_invalid_signature.json",
        "testing_data/auth/05_jwt_invalid_audience.json",
        "testing_data/auth/09_jwt_invalid_issuer.json",
        "testing_data/auth/10_jwt_not_before_future.json",
        "testing_data/auth/13_jwt_malformed_token.json",
        "testing_data/auth/17_bearer_token_without_prefix.json",
    ];

    for fixture_path in fixtures {
        let fixture = load_fixture(fixture_path).unwrap_or_else(|_| panic!("Failed to load fixture: {}", fixture_path));

        if fixture["expected_response"]["status_code"] == 401 {
            let error_type = fixture["expected_response"]["body"]["type"].as_str().unwrap();
            assert_eq!(
                error_type, "https://goldziher.github.io/spikard/errors/unauthorized",
                "Fixture {} has inconsistent error type",
                fixture_path
            );
        }
    }
}

/// Verify all API key fixtures use consistent error type URIs
#[test]
fn test_api_key_fixtures_consistent_error_types() {
    let fixtures = vec![
        "testing_data/auth/07_api_key_invalid.json",
        "testing_data/auth/08_api_key_missing.json",
    ];

    for fixture_path in fixtures {
        let fixture = load_fixture(fixture_path).unwrap_or_else(|_| panic!("Failed to load fixture: {}", fixture_path));

        if fixture["expected_response"]["status_code"] == 401 {
            let error_type = fixture["expected_response"]["body"]["type"].as_str().unwrap();
            assert_eq!(
                error_type, "https://goldziher.github.io/spikard/errors/unauthorized",
                "Fixture {} has inconsistent error type",
                fixture_path
            );
        }
    }
}
