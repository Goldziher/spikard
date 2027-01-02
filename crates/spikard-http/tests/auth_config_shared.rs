//! One authentication setting behaves the same for the whole server and for one route.

#[path = "common/problems.rs"]
mod problems;

use axum::http::StatusCode;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    ApiKeyConfig, Handler, HandlerResult, HttpResponse, JwtAlgorithm, JwtConfig, RequestData, Route, ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const FIXTURES: &str = include_str!("../../../fixtures/auth.json");
const CLAIMS_SECRET: &str = "test-secret-key-do-not-use-in-production";

struct OkHandler;

impl Handler for OkHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Ok(HttpResponse::text("ok")) })
    }
}

fn fixture(id: &str) -> Value {
    let fixtures: Vec<Value> = serde_json::from_str(FIXTURES).expect("fixtures/auth.json parses");
    fixtures
        .into_iter()
        .find(|fixture| fixture["id"] == id)
        .unwrap_or_else(|| panic!("fixtures/auth.json has no {id}"))
}

/// The middleware setting `name` of a fixture, parsed once into the type both scopes take.
fn setting<T: DeserializeOwned>(fixture: &Value, name: &str) -> T {
    let value = fixture["http"]["handler"]["middleware"][name].clone();
    serde_json::from_value(value).expect("the setting parses")
}

fn router(server: ServerConfig, route: Route) -> Result<axum::Router, spikard_http::BuildError> {
    let handler: Arc<dyn Handler> = Arc::new(OkHandler);
    build_router_with_handlers_and_config(vec![(route, handler)], server, Vec::new())
}

/// The setting on the server with a plain route, and on the route of a plain server.
fn both_scopes(
    path: &str,
    jwt_auth: Option<&JwtConfig>,
    api_key_auth: Option<&ApiKeyConfig>,
) -> [Result<axum::Router, spikard_http::BuildError>; 2] {
    let plain_route = || Route {
        path: path.to_string(),
        handler_name: "ok".to_string(),
        ..Default::default()
    };
    let global = ServerConfig {
        jwt_auth: jwt_auth.cloned(),
        api_key_auth: api_key_auth.cloned(),
        ..Default::default()
    };
    let route = Route {
        jwt_auth: jwt_auth.cloned(),
        api_key_auth: api_key_auth.cloned(),
        ..plain_route()
    };
    [router(global, plain_route()), router(ServerConfig::default(), route)]
}

/// Status and JSON body of one request.
async fn send(app: axum::Router, path: &str, headers: &[(&str, &str)]) -> (StatusCode, Value) {
    let server = problems::server(app);
    let mut request = server.get(path);
    for (name, value) in headers {
        request = request.add_header(*name, *value);
    }
    let response = request.await;
    let body = serde_json::from_str(&response.text()).unwrap_or(Value::Null);
    (response.status_code(), body)
}

/// An `Authorization` value with a valid token that has these claims, a subject and an expiry time.
fn bearer(claims: &Value) -> String {
    let mut claims = claims.clone();
    claims["sub"] = json!("user123");
    claims["exp"] = json!(4_102_444_800_u64);
    let key = EncodingKey::from_secret(CLAIMS_SECRET.as_bytes()).expect("non-empty secret");
    let token = encode(&Header::default(), &claims, &key).expect("token encodes");
    format!("Bearer {token}")
}

#[tokio::test]
async fn jwt_same_config_global_and_route() {
    let fixture = fixture("jwt_same_config_global_and_route");
    let request = &fixture["http"]["request"];
    let path = request["path"].as_str().expect("path");
    let bearer = request["headers"]["Authorization"].as_str().expect("token");
    let config: JwtConfig = setting(&fixture, "jwt_auth");
    let other_secret =
        JwtConfig::from_secret("another-secret-that-has-32-bytes").with_audience(config.audience.clone());
    let other_audience = config.clone().with_audience(["https://other.example.com"]);

    let mut statuses = Vec::new();
    for (config, headers) in [
        (&config, vec![("authorization", bearer)]),
        (&config, vec![]),
        (&other_secret, vec![("authorization", bearer)]),
        (&other_audience, vec![("authorization", bearer)]),
    ] {
        let [global, route] = both_scopes(path, Some(config), None).map(|app| app.expect("router"));
        let global = send(global, path, &headers).await;
        assert_eq!(global, send(route, path, &headers).await);
        statuses.push(global.0);
    }
    assert_eq!(
        statuses,
        [
            StatusCode::OK,
            StatusCode::UNAUTHORIZED,
            StatusCode::UNAUTHORIZED,
            StatusCode::UNAUTHORIZED
        ]
    );
}

/// A token without a value for a configured claim is rejected, and a claim without a setting is not checked.
#[tokio::test]
async fn jwt_audience_and_issuer_are_checked_only_when_configured() {
    let audience = "https://api.example.com";
    let issuer = "https://auth.example.com";
    let plain = JwtConfig::from_secret(CLAIMS_SECRET);
    let with_audience = plain.clone().with_audience([audience]);
    let with_issuer = plain.clone().with_issuer(issuer);

    for (config, claims, expected) in [
        (&plain, json!({ "aud": [audience], "iss": issuer }), StatusCode::OK),
        (&plain, json!({}), StatusCode::OK),
        (&with_audience, json!({ "aud": [audience] }), StatusCode::OK),
        (&with_audience, json!({ "iss": issuer }), StatusCode::UNAUTHORIZED),
        (
            &with_issuer,
            json!({ "iss": issuer, "aud": [audience] }),
            StatusCode::OK,
        ),
        (&with_issuer, json!({ "aud": [audience] }), StatusCode::UNAUTHORIZED),
    ] {
        let bearer = bearer(&claims);
        for app in both_scopes("/data", Some(config), None) {
            let (status, body) = send(app.expect("router"), "/data", &[("authorization", bearer.as_str())]).await;
            assert_eq!(status, expected, "{claims}: {body}");
        }
    }
}

#[tokio::test]
async fn jwt_audience_is_not_checked_when_unset() {
    let fixture = fixture("jwt_audience_not_checked_when_unset");
    let request = &fixture["http"]["request"];
    let path = request["path"].as_str().expect("path");
    let bearer = request["headers"]["Authorization"].as_str().expect("token");
    let config: JwtConfig = setting(&fixture, "jwt_auth");
    assert!(config.audience.is_empty());

    for app in both_scopes(path, Some(&config), None) {
        let (status, body) = send(app.expect("router"), path, &[("authorization", bearer)]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
}

#[tokio::test]
async fn api_key_same_config_global_and_route() {
    let fixture = fixture("api_key_with_custom_header_name");
    let config: ApiKeyConfig = setting(&fixture, "api_key_auth");

    let mut statuses = Vec::new();
    for headers in [
        vec![("x-api-token", "sk_test_123456")],
        vec![("x-api-token", "unknown")],
        vec![("x-api-key", "sk_test_123456")],
    ] {
        let [global, route] = both_scopes("/data", None, Some(&config)).map(|app| app.expect("router"));
        let global = send(global, "/data", &headers).await;
        assert_eq!(global, send(route, "/data", &headers).await);
        statuses.push(global.0);
    }
    assert_eq!(
        statuses,
        [StatusCode::OK, StatusCode::UNAUTHORIZED, StatusCode::UNAUTHORIZED]
    );
}

#[test]
fn a_setting_that_accepts_nobody_is_rejected_in_both_scopes() {
    let unusable_jwt = [
        (JwtConfig::default(), "algorithm HS256 has no usable key; "),
        (
            JwtConfig::from_public_key_pem(JwtAlgorithm::Hs256, "PEM"),
            "algorithm HS256 has no usable key; ",
        ),
        (
            JwtConfig::from_secret(CLAIMS_SECRET).with_algorithm(JwtAlgorithm::Rs256),
            "algorithm RS256 has no usable key; ",
        ),
    ];
    for (config, reason) in unusable_jwt {
        for (field, app) in ["server.jwt_auth: ", "routes[GET /data].jwt_auth: "]
            .iter()
            .zip(both_scopes("/data", Some(&config), None))
        {
            let error = app.expect_err("the router is not built");
            assert!(error.to_string().starts_with(&format!("{field}{reason}")), "{error}");
        }
    }

    let no_keys: ApiKeyConfig = serde_json::from_value(json!({ "keys": [] })).expect("config parses");
    for (field, app) in ["server.api_key_auth.keys: ", "routes[GET /data].api_key_auth.keys: "]
        .iter()
        .zip(both_scopes("/data", None, Some(&no_keys)))
    {
        let error = app.expect_err("the router is not built");
        assert!(
            error.to_string().starts_with(&format!("{field}the list is empty; ")),
            "{error}"
        );
    }
}
