//! The order of the request pipeline (ADR 0028), and what follows from it for a rejected request.

#[path = "common/problems.rs"]
mod problems;

use axum::body::Body;
use axum::http::header::{ACCESS_CONTROL_ALLOW_ORIGIN, ORIGIN};
use axum::http::{Request, Response, StatusCode};
use problems::read_problem;
use serde_json::json;
use spikard_http::__private::RouterBuilder;
use spikard_http::server::Step;
use spikard_http::{
    ApiKeyConfig, CorsConfig, Handler, HandlerResult, HttpResponse, ProblemCode, RateLimitConfig, RateLimitKey,
    RequestData, Route, RouteMetadata, SchemaRegistry, ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tower::ServiceExt;

const APP_ORIGIN: &str = "https://app.example.com";
const KEY: &str = "route-key";
const SERVER_KEY: &str = "server-key";

/// Answers after a delay.
struct After(Duration);

impl Handler for After {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            tokio::time::sleep(self.0).await;
            Ok(HttpResponse::json(json!({"done": true})))
        })
    }
}

const AT_ONCE: After = After(Duration::ZERO);

fn metadata(method: &str, path: &str) -> RouteMetadata {
    RouteMetadata {
        method: method.to_string(),
        path: path.to_string(),
        handler_name: "handler".to_string(),
        ..RouteMetadata::default()
    }
}

fn cors() -> CorsConfig {
    CorsConfig {
        allowed_origins: vec![APP_ORIGIN.to_string()],
        allowed_methods: vec!["GET".to_string(), "POST".to_string()],
        ..CorsConfig::default()
    }
}

/// Admits `size` requests, whoever sends them. No test lasts until the next one is admitted.
fn burst(size: u32) -> RateLimitConfig {
    RateLimitConfig {
        requests: 1,
        period_ms: 3_600_000,
        burst: Some(size),
        key: RateLimitKey::Global,
        ..RateLimitConfig::default()
    }
}

fn builder(config: ServerConfig, routes: Vec<(RouteMetadata, After)>) -> RouterBuilder {
    let registry = SchemaRegistry::new();
    let mut builder = RouterBuilder::new(config);
    for (metadata, handler) in routes {
        let route = Route::from_metadata(metadata.clone(), &registry).expect("route");
        builder.route(route, metadata, Arc::new(handler)).expect("route path");
    }
    builder
}

fn router(config: ServerConfig, routes: Vec<(RouteMetadata, After)>) -> axum::Router {
    builder(config, routes).build().expect("router").into_router()
}

/// A router that records its steps.
fn traced(config: ServerConfig, metadata: RouteMetadata) -> (axum::Router, Arc<Mutex<Vec<Step>>>) {
    let steps = Arc::new(Mutex::new(Vec::new()));
    let mut builder = builder(config, vec![(metadata, AT_ONCE)]);
    builder.trace(Arc::clone(&steps));
    (builder.build().expect("router").into_router(), steps)
}

fn take(steps: &Mutex<Vec<Step>>) -> Vec<Step> {
    std::mem::take(&mut *steps.lock().expect("steps"))
}

async fn send(router: &axum::Router, request: Request<Body>) -> Response<Body> {
    problems::checked(router.clone())
        .oneshot(request)
        .await
        .expect("response")
}

fn get(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).expect("request")
}

async fn status_of(router: &axum::Router, path: &str) -> StatusCode {
    send(router, get(path)).await.status()
}

/// ADR 0028. A change of this list is a change of that decision.
const ORDER: [Step; 13] = [
    Step::PanicShield,
    Step::RequestId,
    Step::Cors,
    Step::Timeout,
    Step::BodyLimit,
    Step::RateLimit,
    Step::OnRequest,
    Step::Authentication,
    Step::Compression,
    Step::BodyRead,
    Step::Validation,
    Step::Handler,
    Step::ResponseValidation,
];

#[tokio::test]
async fn a_request_enters_the_thirteen_steps_in_order() {
    let (router, steps) = traced(ServerConfig::default(), metadata("GET", "/items"));

    assert_eq!(status_of(&router, "/items").await, StatusCode::OK);

    assert_eq!(take(&steps), ORDER);
}

/// The settings of a route do not move a step.
#[tokio::test]
async fn the_order_is_the_same_for_a_route_with_its_own_settings() {
    let route = RouteMetadata {
        cors: Some(cors()),
        request_timeout_secs: Some(5),
        body_limit: Some(1024),
        rate_limit: Some(burst(1)),
        request_id: Some(true.into()),
        api_key_auth: Some(ApiKeyConfig::from_keys([KEY])),
        ..metadata("POST", "/items")
    };
    let (router, steps) = traced(ServerConfig::default(), route);

    let request = Request::post("/items")
        .header("x-api-key", KEY)
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .expect("request");
    assert_eq!(send(&router, request).await.status(), StatusCode::OK);

    assert_eq!(take(&steps), ORDER);
}

/// A step that answers is the last one that the request enters.
#[tokio::test]
async fn a_rejected_request_does_not_enter_the_later_steps() {
    let route = RouteMetadata {
        cors: Some(cors()),
        body_limit: Some(8),
        rate_limit: Some(burst(1)),
        api_key_auth: Some(ApiKeyConfig::from_keys([KEY])),
        ..metadata("POST", "/items")
    };
    let (router, steps) = traced(ServerConfig::default(), route);
    let post = |body: &'static str| {
        Request::post("/items")
            .header("content-type", "application/json")
            .header("content-length", body.len())
            .body(Body::from(body))
            .expect("request")
    };

    let preflight = Request::options("/items")
        .header(ORIGIN, APP_ORIGIN)
        .header("access-control-request-method", "POST")
        .body(Body::empty())
        .expect("request");
    let response = send(&router, preflight).await;
    assert!(response.status().is_success(), "{}", response.status());
    assert_eq!(response.headers()[ACCESS_CONTROL_ALLOW_ORIGIN], APP_ORIGIN);
    assert_eq!(take(&steps), ORDER[..3], "preflight");

    let response = send(&router, post(r#"{"note": "long"}"#)).await;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(take(&steps), ORDER[..5], "body limit");

    // Neither the preflight nor the large body took the only token. ~keep
    let response = send(&router, post("{}")).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(take(&steps), ORDER[..8], "authentication");

    let response = send(&router, post("{}")).await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(take(&steps), ORDER[..6], "rate limit");
}

/// A browser hides a response without these headers from the script, so the script could not read the reason.
#[tokio::test(start_paused = true)]
async fn cors_headers_on_rejections() {
    let with_cors = |method: &str, path: &str| RouteMetadata {
        cors: Some(cors()),
        ..metadata(method, path)
    };
    let router = router(
        ServerConfig::default(),
        vec![
            (
                RouteMetadata {
                    api_key_auth: Some(ApiKeyConfig::from_keys([KEY])),
                    ..with_cors("GET", "/protected")
                },
                AT_ONCE,
            ),
            (
                RouteMetadata {
                    request_timeout_secs: Some(1),
                    ..with_cors("GET", "/slow")
                },
                After(Duration::from_secs(60)),
            ),
            (
                RouteMetadata {
                    body_limit: Some(8),
                    ..with_cors("POST", "/small")
                },
                AT_ONCE,
            ),
            (
                RouteMetadata {
                    rate_limit: Some(burst(1)),
                    ..with_cors("GET", "/limited")
                },
                AT_ONCE,
            ),
        ],
    );
    let request = |method: &str, path: &str, body: &'static str| {
        Request::builder()
            .method(method)
            .uri(path)
            .header(ORIGIN, APP_ORIGIN)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("request")
    };
    assert_eq!(
        send(&router, request("GET", "/limited", "")).await.status(),
        StatusCode::OK
    );

    for (method, path, body, code) in [
        ("GET", "/protected", "", ProblemCode::Unauthorized),
        ("GET", "/slow", "", ProblemCode::RequestTimeout),
        ("POST", "/small", r#"{"note": "long"}"#, ProblemCode::PayloadTooLarge),
        ("GET", "/limited", "", ProblemCode::RateLimited),
    ] {
        let response = send(&router, request(method, path, body)).await;

        assert_eq!(response.status(), code.status(), "{path}");
        let origins: Vec<_> = response.headers().get_all(ACCESS_CONTROL_ALLOW_ORIGIN).iter().collect();
        assert_eq!(origins, [APP_ORIGIN], "{path}");
        assert_eq!(read_problem(response).await.code, code.as_str(), "{path}");
    }
}

/// Were both settings in effect, the lower one would refuse these requests.
#[tokio::test(start_paused = true)]
async fn route_overrides_replace_globals() {
    let config = ServerConfig {
        response_headers_timeout_ms: Some(1_000),
        rate_limit: Some(burst(1)),
        max_body_size: Some(8),
        api_key_auth: Some(ApiKeyConfig::from_keys([SERVER_KEY])),
        ..ServerConfig::default()
    };
    let slow = || After(Duration::from_secs(2));
    let own = RouteMetadata {
        request_timeout_secs: Some(3),
        rate_limit: Some(burst(3)),
        body_limit: Some(64),
        api_key_auth: Some(ApiKeyConfig::from_keys([KEY])),
        ..metadata("POST", "/own")
    };
    let router = router(config, vec![(own, slow()), (metadata("POST", "/shared"), slow())]);
    let post = async |path: &str, key: &str, body: &'static str| {
        let request = Request::post(path)
            .header("x-api-key", key)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("request");
        send(&router, request).await.status()
    };
    let long = r#"{"note": "long"}"#;

    assert_eq!(post("/own", SERVER_KEY, long).await, StatusCode::UNAUTHORIZED);
    assert_eq!(post("/own", KEY, long).await, StatusCode::OK);
    assert_eq!(post("/own", KEY, long).await, StatusCode::OK);
    assert_eq!(post("/own", KEY, long).await, StatusCode::TOO_MANY_REQUESTS);

    // The requests above took no token of the server, whose settings still apply to the other route. ~keep
    assert_eq!(post("/shared", SERVER_KEY, "{}").await, StatusCode::REQUEST_TIMEOUT);
    assert_eq!(post("/shared", SERVER_KEY, "{}").await, StatusCode::TOO_MANY_REQUESTS);
}
