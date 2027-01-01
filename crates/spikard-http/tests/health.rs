//! The liveness and the readiness endpoint of `ServerConfig::health`.

#[path = "common/problems.rs"]
mod problems;
#[path = "common/raw_http.rs"]
#[allow(dead_code, reason = "these tests serve with `Server::start`")]
mod raw_http;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::header::CACHE_CONTROL;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use problems::{checked, read_problem};
use raw_http::Connection;
use serde_json::{Value, json};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    ApiKeyConfig, BuildError, Error, Handler, HandlerResult, HealthConfig, HttpResponse, ProblemDetails, RequestData,
    Route, RouteMetadata, Server, ServerConfig, ServerState,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Notify;
use tokio::time::Instant;
use tower::ServiceExt;

const FIXTURES: &str = include_str!("../../../fixtures/health.json");

/// Change it together with the fixtures, so that a case cannot get lost.
const FIXTURE_COUNT: usize = 7;

const SECRET: &str = "postgres://admin:secret-marker@db.internal";
const WAIT_LIMIT: Duration = Duration::from_secs(10);
const LIVENESS: &str = "GET /livez HTTP/1.1\r\nHost: localhost\r\n\r\n";
const READINESS: &str = "GET /readyz HTTP/1.1\r\nHost: localhost\r\n\r\n";
const HELD: &str = "GET /held HTTP/1.1\r\nHost: localhost\r\n\r\n";

struct Reached;

impl Handler for Reached {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Ok(HttpResponse::json(json!({"handler": "reached"}))) })
    }
}

/// Answers when the test allows it.
#[derive(Default)]
struct Held {
    started: Notify,
    release: Notify,
}

impl Handler for Held {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            self.started.notify_one();
            self.release.notified().await;
            Ok(HttpResponse::text("finished"))
        })
    }
}

async fn passes() -> Result<(), Error> {
    Ok(())
}

async fn fails() -> Result<(), Error> {
    Err(Error::internal(SECRET))
}

async fn hangs() -> Result<(), Error> {
    std::future::pending().await
}

async fn panics() -> Result<(), Error> {
    panic!("{SECRET}")
}

fn with_health() -> ServerConfig {
    ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        health: Some(HealthConfig::default()),
        ..ServerConfig::default()
    }
}

fn builder(config: ServerConfig, path: &str, handler: Arc<dyn Handler>) -> RouterBuilder {
    let route = Route {
        path: path.to_string(),
        ..Route::default()
    };
    let mut builder = RouterBuilder::new(config);
    builder
        .route(route, RouteMetadata::default(), handler)
        .expect("a valid route");
    builder
}

fn router(builder: RouterBuilder) -> Router {
    checked(builder.build().expect("a valid application").into_router())
}

async fn get(router: &Router, path: &str) -> Response {
    let request = Request::get(path).body(Body::empty()).expect("a valid request");
    router.clone().oneshot(request).await.expect("a router is infallible")
}

/// The names of the checks that a 503 of the readiness endpoint lists.
fn failed_checks(problem: &ProblemDetails) -> Vec<&str> {
    problem
        .errors
        .iter()
        .map(|failure| {
            assert_eq!(failure.error_type, "readiness_check_failed");
            assert_eq!(failure.loc.len(), 2, "{failure:?}");
            assert_eq!(failure.loc[0], "readiness");
            failure.loc[1].as_str()
        })
        .collect()
}

/// Assert that the readiness endpoint answers 503, and return the problem.
async fn read_not_ready(response: Response) -> ProblemDetails {
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[CACHE_CONTROL], "no-store");
    let problem = read_problem(response).await;
    assert_eq!(problem.code, "service_unavailable");
    problem
}

/// Whether the head of a response and as many bytes as its `Content-Length` says have arrived.
fn is_complete(received: &str) -> bool {
    let Some((head, body)) = received.split_once("\r\n\r\n") else {
        return false;
    };
    head.to_ascii_lowercase()
        .lines()
        .find_map(|line| line.strip_prefix("content-length: ")?.parse::<usize>().ok())
        .is_some_and(|length| body.len() >= length)
}

/// Send a request over a connection that stays open, and read one response.
async fn exchange(stream: &mut TcpStream, request: &str) -> String {
    let exchange = async {
        stream.write_all(request.as_bytes()).await.expect("write request");
        let mut received = Vec::new();
        loop {
            let size = stream.read_buf(&mut received).await.expect("read response");
            let text = String::from_utf8_lossy(&received);
            if is_complete(&text) {
                return text.into_owned();
            }
            assert_ne!(size, 0, "closed too early: {text}");
        }
    };
    tokio::time::timeout(WAIT_LIMIT, exchange)
        .await
        .expect("a response in time")
}

#[tokio::test]
async fn the_fixtures_hold() {
    let fixtures: Vec<Value> = serde_json::from_str(FIXTURES).expect("valid fixtures");
    assert_eq!(fixtures.len(), FIXTURE_COUNT);

    for fixture in &fixtures {
        let id = &fixture["id"];
        let settings = fixture["server_config"].as_object().cloned().unwrap_or_default();
        let config: ServerConfig = serde_json::from_value(Value::Object(settings)).expect("valid settings");
        let http = &fixture["http"];
        let route = http["handler"]["route"].as_str().expect("a route");
        let router = router(builder(config, route, Arc::new(Reached)));

        let response = get(&router, http["request"]["path"].as_str().expect("a path")).await;

        let expected = &http["expected_response"];
        assert_eq!(expected["status_code"], response.status().as_u16(), "{id}");
        for (name, value) in expected["headers"].as_object().expect("headers") {
            let received = response.headers().get(name).and_then(|value| value.to_str().ok());
            let value = value.as_str().filter(|value| *value != "<<absent>>");
            assert_eq!(received, value, "{id}: {name}");
        }
        let body = to_bytes(response.into_body(), usize::MAX).await.expect("a body");
        let body: Value = serde_json::from_slice(&body).expect("a JSON body");
        assert_eq!(body, expected["body"], "{id}");
    }
}

/// The accept window has its default, which is long enough for a new connection because `health` is set.
#[tokio::test]
async fn a_stopping_server_is_alive_and_not_ready() {
    let held = Arc::new(Held::default());
    let app = builder(with_health(), "/held", held.clone()).build();
    let server = Server::start(app.expect("a valid application"))
        .await
        .expect("a free port");
    let address = server.local_addr();
    let mut open = TcpStream::connect(address).await.expect("connect");
    let ready = exchange(&mut open, READINESS).await;
    assert!(ready.starts_with("HTTP/1.1 200 "), "{ready}");
    let request = tokio::spawn(async move {
        let mut client = TcpStream::connect(address).await.expect("connect");
        exchange(&mut client, HELD).await
    });
    held.started.notified().await;

    server.stop();

    assert_eq!(server.state(), ServerState::Stopping);
    let mut new = Connection::open(address, READINESS).await;
    assert_eq!(new.status(), "503");
    new.read_until("The server is stopping").await;
    new.read_until("\"code\":\"service_unavailable\"").await;
    let not_ready = exchange(&mut open, READINESS).await;
    assert!(not_ready.starts_with("HTTP/1.1 503 "), "{not_ready}");
    assert!(not_ready.contains("The server is stopping"), "{not_ready}");
    assert!(not_ready.contains("\"code\":\"service_unavailable\""), "{not_ready}");
    let alive = exchange(&mut open, LIVENESS).await;
    assert!(alive.starts_with("HTTP/1.1 200 "), "{alive}");

    assert!(!request.is_finished());
    held.release.notify_one();
    let received = request.await.expect("the client");
    assert!(received.starts_with("HTTP/1.1 200 "), "{received}");
    assert!(received.ends_with("finished"), "{received}");
    tokio::time::timeout(WAIT_LIMIT, server.wait())
        .await
        .expect("the server ends")
        .expect("the request ended in time");
}

#[tokio::test]
async fn a_server_that_stops_during_the_checks_is_not_ready() {
    let (started, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let mut builder = RouterBuilder::new(with_health());
    let (check_started, check_release) = (Arc::clone(&started), Arc::clone(&release));
    builder.readiness_check("slow", move || {
        let (started, release) = (Arc::clone(&check_started), Arc::clone(&check_release));
        async move {
            started.notify_one();
            release.notified().await;
            Ok::<(), Error>(())
        }
    });
    let server = Server::start(builder.build().expect("a valid application"))
        .await
        .expect("a free port");
    let probe = tokio::spawn(Connection::open(server.local_addr(), READINESS));
    started.notified().await;

    server.stop();
    release.notify_one();

    let mut refused = probe.await.expect("the client");
    assert_eq!(refused.status(), "503");
    refused.read_until("\"code\":\"service_unavailable\"").await;
    server.wait().await.expect("nothing is in progress");
}

#[tokio::test]
async fn a_failing_check_is_a_503_problem_with_its_name() {
    let mut builder = builder(with_health(), "/orders", Arc::new(Reached));
    builder
        .readiness_check("cache", passes)
        .readiness_check("database", fails)
        .readiness_check("queue", panics);
    let router = router(builder);

    let problem = read_not_ready(get(&router, "/readyz").await).await;

    assert_eq!(problem.detail.as_deref(), Some("A readiness check failed"));
    assert_eq!(failed_checks(&problem), ["database", "queue"]);
    // The checks do not touch the liveness: a restart does not bring the database back.
    assert_eq!(get(&router, "/livez").await.status(), StatusCode::OK);
}

#[tokio::test]
async fn passing_checks_are_a_200() {
    let mut builder = RouterBuilder::new(with_health());
    builder
        .readiness_check("cache", passes)
        .readiness_check("database", passes);

    let response = get(&router(builder), "/readyz").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[CACHE_CONTROL], "no-store");
}

/// `expose_error_details` describes other failures from their cause. A failed check shows its name all the same, and only
/// that.
#[tokio::test]
async fn the_error_of_a_check_is_not_in_the_body() {
    for expose_error_details in [false, true] {
        let mut builder = RouterBuilder::new(ServerConfig {
            expose_error_details,
            enable_request_id: true,
            ..with_health()
        });
        builder
            .readiness_check("database", fails)
            .readiness_check("queue", panics);

        let problem = read_not_ready(get(&router(builder), "/readyz").await).await;

        assert_eq!(failed_checks(&problem), ["database", "queue"]);
        assert!(problem.extensions["request_id"].is_string());
        let body = problem.to_json().expect("a problem serializes");
        assert!(!body.contains("secret-marker"), "{body}");
    }
}

#[tokio::test(start_paused = true)]
async fn hanging_checks_time_out_together() {
    let mut builder = RouterBuilder::new(with_health());
    builder
        .readiness_check("database", hangs)
        .readiness_check("queue", hangs)
        .readiness_check("cache", passes);
    let router = router(builder);
    let started = Instant::now();

    let problem = read_not_ready(get(&router, "/readyz").await).await;

    assert_eq!(failed_checks(&problem), ["database", "queue"]);
    let elapsed = started.elapsed();
    assert!(
        (Duration::from_secs(2)..Duration::from_secs(3)).contains(&elapsed),
        "{elapsed:?}"
    );
}

#[tokio::test]
async fn a_probe_needs_no_credentials() {
    let config = ServerConfig {
        api_key_auth: Some(ApiKeyConfig::from_keys(["server-key"])),
        ..with_health()
    };
    let router = router(builder(config, "/orders", Arc::new(Reached)));

    for path in ["/livez", "/readyz"] {
        assert_eq!(get(&router, path).await.status(), StatusCode::OK, "{path}");
    }
    assert_eq!(get(&router, "/orders").await.status(), StatusCode::UNAUTHORIZED);
}

#[test]
fn a_route_with_the_path_of_an_endpoint_is_an_error() {
    for path in ["/livez", "/readyz"] {
        let error = builder(with_health(), path, Arc::new(Reached))
            .build()
            .err()
            .expect("two routes have the path");

        assert!(
            matches!(&error, BuildError::DuplicateRoute { path: taken, .. } if taken == path),
            "{error}"
        );
    }
}
