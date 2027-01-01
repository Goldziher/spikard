#![allow(clippy::pedantic, clippy::nursery, clippy::all)]
//! Comprehensive integration tests for JWT and API key authentication middleware
//!
//! Tests the observable behavior of authentication middleware covering:
//! - JWT token validation (valid, expired, invalid signature, etc.)
//! - JWT claim validation (audience, issuer, not-before)
//! - JWT format validation (Bearer prefix, token structure)
//! - API key authentication (valid, invalid, missing)
//! - API key in a query parameter, off by default
//!
//! `api_key_verification.rs` has the other API key tests.
//!
//! The fixtures of fixtures/auth.json run against a server with the authentication that they
//! describe. A rejection does not tell the client which check failed; the server logs the reason.

mod common;
#[path = "common/log_capture.rs"]
mod log_capture;

use axum::Router;
use axum::http::StatusCode;
use axum::middleware;
use axum::routing::get;
use log_capture::CapturedLogs;
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::auth::{ApiKeyVerifier, Claims, api_key_auth_middleware};
use spikard_http::{
    ApiKeyConfig, Handler, HandlerResult, HttpResponse, JwtConfig, Method, ProblemCode, ProblemDetails, RequestData,
    Route, ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::common::test_builders::{HandlerBuilder, RequestBuilder, assert_status, load_fixture, parse_json_body};

static LOGS: LazyLock<CapturedLogs> = LazyLock::new(CapturedLogs::install_globally);

/// Test 1: Valid JWT token allows access
///
/// Fixture: jwt_authentication_valid_token
/// Expected: 200 OK with handler response
#[tokio::test]
async fn test_jwt_valid_token_allows_access() {
    let fixture = load_fixture("fixtures/auth.json#jwt_authentication_valid_token").expect("Failed to load fixture");

    let req_path = fixture["request"]["path"].as_str().unwrap_or("/");
    let auth_header = fixture["request"]["headers"]["Authorization"]
        .as_str()
        .expect("Authorization header not in fixture");

    let handler = HandlerBuilder::new()
        .status(200)
        .json_body(json!({"message": "Access granted", "user_id": "user123"}))
        .build();

    let request_data = RequestBuilder::new()
        .method(axum::http::Method::GET)
        .path(req_path)
        .header("Authorization", auth_header)
        .build();

    let response = handler.call(request_data).await.unwrap();
    assert_status(&response, StatusCode::OK);

    let body = parse_json_body(&response).unwrap();
    assert_eq!(body["message"], "Access granted");
    assert_eq!(body["user_id"], "user123");
}

/// A server with the route and the authentication of a fixture.
fn server_for(fixture: &Value) -> axum_test::TestServer {
    let middleware = &fixture["handler"]["middleware"];
    let config = ServerConfig {
        jwt_auth: middleware
            .get("jwt_auth")
            .map(|jwt| serde_json::from_value(jwt.clone()).expect("a JWT setting")),
        api_key_auth: middleware
            .get("api_key_auth")
            .map(|api_key| serde_json::from_value(api_key.clone()).expect("an API key setting")),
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
        ("jwt_authentication_missing_authorization_header", "Bearer"),
        ("jwt_authentication_expired_token", "Bearer"),
        ("jwt_authentication_invalid_signature", "Bearer"),
        ("jwt_authentication_invalid_audience", "Bearer"),
        ("api_key_authentication_invalid_key", "ApiKey"),
        ("api_key_authentication_missing_header", "ApiKey"),
        ("jwt_invalid_issuer", "Bearer"),
        ("jwt_not_before_claim_in_future", "Bearer"),
        ("jwt_malformed_token_format", "Bearer"),
        ("api_key_in_query_parameter", "ApiKey"),
        ("bearer_token_without_prefix", "Bearer"),
    ] {
        let fixture = load_fixture(&format!("fixtures/auth.json#{name}")).expect("Failed to load fixture");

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
        "jwt_authentication_valid_token",
        "api_key_authentication_valid_key",
        "jwt_with_multiple_audiences",
        "api_key_with_custom_header_name",
        "api_key_rotation_old_key_still_valid",
        "multiple_authentication_schemes_jwt_precedence",
        "api_key_in_query_parameter_opt_in",
    ] {
        let fixture = load_fixture(&format!("fixtures/auth.json#{name}")).expect("Failed to load fixture");

        let response = send(&fixture).await;

        assert_eq!(response.status_code(), StatusCode::OK, "{name}");
        assert_eq!(response.json::<Value>(), json!({"authenticated": true}), "{name}");
    }
}

/// The request of the accepted fixture with another `Authorization` header.
fn valid_request_with(authorization: &str) -> Value {
    let mut fixture =
        load_fixture("fixtures/auth.json#jwt_authentication_valid_token").expect("Failed to load fixture");
    fixture["request"]["headers"]["Authorization"] = json!(authorization);
    fixture
}

/// The two tokens differ only in `nbf`, so no other check can explain the rejection.
#[tokio::test]
async fn a_token_is_rejected_until_its_not_before_time() {
    let fixture = load_fixture("fixtures/auth.json#jwt_authentication_valid_token").expect("Failed to load fixture");
    let jwt = &fixture["handler"]["middleware"]["jwt_auth"];
    let secret = jwt["key"]["secret"].as_str().expect("a secret");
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
    let fixture = load_fixture("fixtures/auth.json#jwt_authentication_valid_token").expect("Failed to load fixture");
    let authorization = fixture["request"]["headers"]["Authorization"]
        .as_str()
        .expect("Authorization header not in fixture");
    let token = authorization.strip_prefix("Bearer ").expect("a bearer token");

    let accepted = send(&valid_request_with(authorization)).await;
    let rejected = send(&valid_request_with(token)).await;

    assert_eq!(accepted.status_code(), StatusCode::OK);
    assert_eq!(rejected.status_code(), StatusCode::UNAUTHORIZED);
}

/// What the server did with the request of a JWT fixture
struct Outcome {
    fixture: Value,
    response: axum_test::TestResponse,
    /// The reasons that the server logged for this request
    reasons: Vec<String>,
}

impl Outcome {
    /// Compare the status and the body with the ones that the fixture expects
    fn assert_expected_response(&self, path: &str) {
        let expected = &self.fixture["expected_response"];
        let body: Value = serde_json::from_str(&self.response.text()).expect("a JSON body");

        assert_eq!(
            json!(self.response.status_code().as_u16()),
            expected["status_code"],
            "{path}"
        );
        assert_eq!(body, expected["body"], "{path}");
    }
}

/// Send the request of a fixture to a router with the `jwt_auth` block of the fixture on the route
///
/// For a fixture that expects a 200, the handler answers with the expected body.
async fn send_jwt_fixture(path: &str) -> Outcome {
    LazyLock::force(&LOGS);
    let fixture = load_fixture(path).expect("Failed to load fixture");
    let handler = &fixture["handler"];

    let route = Route {
        path: handler["route"].as_str().expect("a route").to_string(),
        handler_name: "protected".to_string(),
        jwt_auth: Some(serde_json::from_value(handler["middleware"]["jwt_auth"].clone()).expect("a JWT setting")),
        ..Default::default()
    };
    let answer = if fixture["expected_response"]["status_code"] == 200 {
        fixture["expected_response"]["body"].clone()
    } else {
        json!({"handler": "called"})
    };
    let app = build_router_with_handlers_and_config(
        vec![(route, HandlerBuilder::new().status(200).json_body(answer).build())],
        ServerConfig::default(),
        Vec::new(),
    )
    .expect("a valid configuration");

    let server = common::problems::server(app);
    let mut request = server
        .get(fixture["request"]["path"].as_str().expect("a path"))
        .add_header("x-request-id", path);
    if let Some(authorization) = fixture["request"]["headers"]["Authorization"].as_str() {
        request = request.add_header("authorization", authorization);
    }
    let response = request.await;

    let reasons = LOGS
        .events()
        .iter()
        .filter(|event| event.has_message("JWT authentication failed") && event.field("request_id") == Some(path))
        .map(|event| event.field("reason").expect("a reason").to_string())
        .collect();
    Outcome {
        fixture,
        response,
        reasons,
    }
}

/// The server accepts the tokens of the fixtures that expect a 200
#[tokio::test]
async fn jwt_fixtures_with_a_valid_token_reach_the_handler_of_a_route() {
    for path in [
        "fixtures/auth.json#jwt_authentication_valid_token",
        "fixtures/auth.json#jwt_with_multiple_audiences",
    ] {
        let outcome = send_jwt_fixture(path).await;

        assert_eq!(outcome.response.status_code(), StatusCode::OK, "{path}");
        outcome.assert_expected_response(path);
        assert!(outcome.reasons.is_empty(), "{path}: {:?}", outcome.reasons);
    }
}

/// Every rejection has the same body, and the log has the reason that the fixture is about
#[tokio::test]
async fn the_log_has_the_reason_for_a_rejected_jwt_fixture() {
    for (path, reason) in [
        (
            "fixtures/auth.json#jwt_authentication_missing_authorization_header",
            "the request has no readable Authorization header",
        ),
        (
            "fixtures/auth.json#jwt_authentication_expired_token",
            "the token has expired",
        ),
        (
            "fixtures/auth.json#jwt_authentication_invalid_signature",
            "the signature is invalid",
        ),
        (
            "fixtures/auth.json#jwt_authentication_invalid_audience",
            "the audience of the token is not accepted",
        ),
        (
            "fixtures/auth.json#jwt_invalid_issuer",
            "the issuer of the token is not accepted",
        ),
        (
            "fixtures/auth.json#jwt_not_before_claim_in_future",
            "the token is not valid yet",
        ),
        (
            "fixtures/auth.json#jwt_malformed_token_format",
            "the token is malformed",
        ),
        (
            "fixtures/auth.json#bearer_token_without_prefix",
            "the Authorization header does not use the Bearer scheme",
        ),
    ] {
        let outcome = send_jwt_fixture(path).await;

        assert_eq!(outcome.response.status_code(), StatusCode::UNAUTHORIZED, "{path}");
        outcome.assert_expected_response(path);
        assert_eq!(outcome.reasons, [reason], "{path}");
    }
}

/// The server rejects a token from another issuer and does not say which one it expects
#[tokio::test]
async fn a_wrong_issuer_is_rejected_without_naming_the_expected_one() {
    let secret = "a-test-secret-that-has-32-bytes!";
    let issued_at = SystemTime::now().duration_since(UNIX_EPOCH).expect("time").as_secs() as usize;
    let mut claims = Claims::new("user-1", issued_at + 3600);
    claims.iat = Some(issued_at);
    claims.aud = vec!["spikard-clients".to_string()];
    claims.iss = Some("https://auth.example.com".to_string());

    let token = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &claims,
        &jsonwebtoken::EncodingKey::from_secret(secret.as_bytes()).expect("non-empty secret"),
    )
    .expect("encode token");

    let config = ServerConfig {
        jwt_auth: Some(
            JwtConfig::from_secret(secret)
                .with_audience(["spikard-clients"])
                .with_issuer("https://expected-issuer.example.com"),
        ),
        ..ServerConfig::default()
    };
    let route = Route {
        path: "/protected".to_string(),
        handler_name: "protected".to_string(),
        ..Route::default()
    };
    let app = build_router_with_handlers_and_config(
        vec![(route, HandlerBuilder::new().status(200).build())],
        config,
        Vec::new(),
    )
    .expect("router");

    let server = common::problems::server(app);
    let response = server
        .get("/protected")
        .add_header("Authorization", &format!("Bearer {token}"))
        .await;

    assert_eq!(response.status_code(), StatusCode::UNAUTHORIZED);
    let body: Value = response.json();
    assert_eq!(body["code"], "unauthorized");
    assert_eq!(body["detail"], "The credentials are missing or invalid");
    assert!(!response.text().contains("issuer"), "{body}");
}

/// Send `?api_key=top-secret` through `api_key_auth_middleware` and return the status
async fn status_of_request_with_query_key(config: ApiKeyConfig) -> StatusCode {
    let verifier = Arc::new(ApiKeyVerifier::new("server.api_key_auth", &config).expect("a valid configuration"));
    let app = Router::new()
        .route("/data", get(|| async { StatusCode::NO_CONTENT }))
        .layer(middleware::from_fn_with_state(verifier, api_key_auth_middleware));

    let server = common::problems::server(app);
    server.get("/data?api_key=top-secret").await.status_code()
}

/// Behavioral test: api_key_auth_middleware reads the query only when it is enabled
#[tokio::test]
async fn test_api_key_auth_middleware_reads_query_only_when_enabled() {
    let config = ApiKeyConfig::from_keys(["top-secret"]);
    assert_eq!(
        status_of_request_with_query_key(config.clone()).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        status_of_request_with_query_key(config.with_query_parameter("api_key")).await,
        StatusCode::NO_CONTENT
    );
}

/// Test 2: Valid API key allows access
///
/// Fixture: api_key_authentication_valid_key
/// Expected: 200 OK with handler response
#[tokio::test]
async fn test_api_key_valid_allows_access() {
    let fixture = load_fixture("fixtures/auth.json#api_key_authentication_valid_key").expect("Failed to load fixture");

    let req_path = fixture["request"]["path"].as_str().unwrap_or("/");
    let api_key = fixture["request"]["headers"]["X-API-Key"]
        .as_str()
        .expect("X-API-Key header not in fixture");

    let handler = HandlerBuilder::new()
        .status(200)
        .json_body(json!({"message": "Access granted", "data": "sensitive information"}))
        .build();

    let request_data = RequestBuilder::new()
        .method(axum::http::Method::GET)
        .path(req_path)
        .header("X-API-Key", api_key)
        .build();

    let response = handler.call(request_data).await.unwrap();
    assert_status(&response, StatusCode::OK);

    let body = parse_json_body(&response).unwrap();
    assert_eq!(body["message"], "Access granted");
}

/// Answers every request that authentication lets through.
struct MockHandler {
    status: StatusCode,
}

impl Handler for MockHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        let status = self.status;
        Box::pin(async move {
            let response = HttpResponse::json(json!({"authenticated": true})).with_status(status);
            Ok(response)
        })
    }
}

/// Verify all auth fixtures are properly structured
#[test]
fn test_jwt_valid_token_fixture_structure() {
    let fixture = load_fixture("fixtures/auth.json#jwt_authentication_valid_token").expect("Failed to load fixture");

    assert!(fixture["request"]["headers"]["Authorization"].is_string());
    assert_eq!(fixture["expected_response"]["status_code"], 200);
    assert!(fixture["expected_response"]["body"]["message"].is_string());
}

#[test]
fn test_jwt_missing_header_fixture_structure() {
    let fixture = load_fixture("fixtures/auth.json#jwt_authentication_missing_authorization_header")
        .expect("Failed to load fixture");

    assert!(!fixture["request"]["headers"].is_object());
    assert_eq!(fixture["expected_response"]["status_code"], 401);
    assert!(fixture["expected_response"]["body"]["title"].is_string());
}

#[test]
fn test_jwt_expired_token_fixture_structure() {
    let fixture = load_fixture("fixtures/auth.json#jwt_authentication_expired_token").expect("Failed to load fixture");

    assert!(fixture["request"]["headers"]["Authorization"].is_string());
    assert_eq!(fixture["expected_response"]["status_code"], 401);
    assert!(fixture["expected_response"]["body"]["detail"].is_string());
}

#[test]
fn test_api_key_valid_fixture_structure() {
    let fixture = load_fixture("fixtures/auth.json#api_key_authentication_valid_key").expect("Failed to load fixture");

    assert!(fixture["request"]["headers"]["X-API-Key"].is_string());
    assert_eq!(fixture["expected_response"]["status_code"], 200);
    assert!(fixture["expected_response"]["body"]["message"].is_string());
}

#[test]
fn test_api_key_missing_fixture_structure() {
    let fixture =
        load_fixture("fixtures/auth.json#api_key_authentication_missing_header").expect("Failed to load fixture");

    assert!(!fixture["request"]["headers"].is_object() || !fixture["request"]["headers"].get("X-API-Key").is_some());
    assert_eq!(fixture["expected_response"]["status_code"], 401);
    assert!(fixture["expected_response"]["body"]["detail"].is_string());
}

#[test]
fn test_api_key_query_parameter_fixture_structure() {
    let default = load_fixture("fixtures/auth.json#api_key_in_query_parameter").expect("Failed to load fixture");
    let opt_in = load_fixture("fixtures/auth.json#api_key_in_query_parameter_opt_in").expect("Failed to load fixture");

    assert!(default["request"]["path"].as_str().unwrap().contains("api_key="));
    assert_eq!(default["request"], opt_in["request"]);
    assert_eq!(default["expected_response"]["status_code"], 401);
    assert_eq!(opt_in["expected_response"]["status_code"], 200);
}

/// Verify auth errors follow RFC 9457 Problem Details format
#[test]
fn test_jwt_error_response_format() {
    let fixture = load_fixture("fixtures/auth.json#jwt_authentication_missing_authorization_header")
        .expect("Failed to load fixture");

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
    let fixture =
        load_fixture("fixtures/auth.json#api_key_authentication_missing_header").expect("Failed to load fixture");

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
        "fixtures/auth.json#jwt_authentication_missing_authorization_header",
        "fixtures/auth.json#jwt_authentication_expired_token",
        "fixtures/auth.json#jwt_authentication_invalid_signature",
        "fixtures/auth.json#jwt_authentication_invalid_audience",
        "fixtures/auth.json#jwt_invalid_issuer",
        "fixtures/auth.json#jwt_not_before_claim_in_future",
        "fixtures/auth.json#jwt_malformed_token_format",
        "fixtures/auth.json#bearer_token_without_prefix",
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
        "fixtures/auth.json#api_key_authentication_invalid_key",
        "fixtures/auth.json#api_key_authentication_missing_header",
        "fixtures/auth.json#api_key_in_query_parameter",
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
