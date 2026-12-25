//! One authentication setting behaves the same for the whole server and for one route.

use axum::http::StatusCode;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use spikard_http::server::build_router_with_handlers_and_config;
use spikard_http::{ApiKeyConfig, Handler, HandlerResult, JwtAlgorithm, JwtConfig, RequestData, Route, ServerConfig};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const FIXTURES: &str = include_str!("../../../fixtures/auth.json");

struct OkHandler;

impl Handler for OkHandler {
    fn call(
        &self,
        _request: axum::http::Request<axum::body::Body>,
        _request_data: RequestData,
    ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(axum::http::Response::new(axum::body::Body::from("ok"))) })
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

fn router(server: ServerConfig, route: Route) -> Result<axum::Router, String> {
    let handler: Arc<dyn Handler> = Arc::new(OkHandler);
    build_router_with_handlers_and_config(vec![(route, handler)], server, Vec::new())
}

/// The setting on the server with a plain route, and on the route of a plain server.
fn both_scopes(
    path: &str,
    jwt_auth: Option<&JwtConfig>,
    api_key_auth: Option<&ApiKeyConfig>,
) -> [Result<axum::Router, String>; 2] {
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
    let server = axum_test::TestServer::new(app);
    let mut request = server.get(path);
    for (name, value) in headers {
        request = request.add_header(*name, *value);
    }
    let response = request.await;
    let body = serde_json::from_str(&response.text()).unwrap_or(Value::Null);
    (response.status_code(), body)
}

#[tokio::test]
async fn jwt_same_config_global_and_route() {
    let fixture = fixture("jwt_same_config_global_and_route");
    let request = &fixture["http"]["request"];
    let path = request["path"].as_str().expect("path");
    let bearer = request["headers"]["Authorization"].as_str().expect("token");
    let config: JwtConfig = setting(&fixture, "jwt_auth");
    let other_secret = JwtConfig {
        audience: config.audience.clone(),
        ..JwtConfig::from_secret("another-secret")
    };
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
        (JwtConfig::default(), "HS256 needs a key of type `secret`"),
        (
            JwtConfig::from_public_key_pem(JwtAlgorithm::Hs256, "PEM"),
            "HS256 needs a key of type `secret`",
        ),
        (
            JwtConfig::from_secret("secret").with_algorithm(JwtAlgorithm::Rs256),
            "RS256 needs a public key",
        ),
    ];
    for (config, reason) in unusable_jwt {
        for (scope, app) in ["server: ", "route '/data': "]
            .iter()
            .zip(both_scopes("/data", Some(&config), None))
        {
            let error = app.expect_err("the router is not built");
            assert!(error.starts_with(scope) && error.contains(reason), "{error}");
        }
    }

    let no_keys: ApiKeyConfig = serde_json::from_value(json!({ "keys": [] })).expect("config parses");
    for app in both_scopes("/data", None, Some(&no_keys)) {
        let error = app.expect_err("the router is not built");
        assert!(error.contains("empty `keys` list"), "{error}");
    }
}
