#[path = "common/problems.rs"]
mod problems;

use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderValue, StatusCode};
use bytes::Bytes;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    CONTENT_TYPE_PROBLEM_JSON, Handler, HandlerResult, HttpResponse, RequestData, ResponseBody, Route, ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

/// Handler that always succeeds, echoing a small JSON acknowledgement.
struct AcceptHandler;

impl Handler for AcceptHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            Ok(HttpResponse::new(StatusCode::OK)
                .with_header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
                .with_body(ResponseBody::Bytes(Bytes::from("{\"accepted\":true}"))))
        })
    }
}

/// Handler that sleeps for a configurable duration before responding, used to
/// exercise the per-route request timeout.
struct SleepingHandler {
    sleep: Duration,
}

impl Handler for SleepingHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        let sleep = self.sleep;
        Box::pin(async move {
            tokio::time::sleep(sleep).await;
            Ok(HttpResponse::new(StatusCode::OK)
                .with_header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
                .with_body(ResponseBody::Bytes(Bytes::from(r#"{"status":"ok","duration":"fast"}"#))))
        })
    }
}

fn body_limit_route(max_bytes: usize) -> Route {
    Route {
        method: "POST".parse().unwrap(),
        path: "/body-limit".to_string(),
        handler_name: "accept".to_string(),
        body_limit: Some(max_bytes),
        ..Default::default()
    }
}

fn timeout_route(timeout_secs: u64) -> Route {
    Route {
        method: "GET".parse().unwrap(),
        path: "/timeout".to_string(),
        handler_name: "sleepy".to_string(),
        request_timeout_secs: Some(timeout_secs),
        ..Default::default()
    }
}

#[tokio::test]
async fn body_under_limit_succeeds_with_route_override() {
    let route = body_limit_route(64);
    let config = ServerConfig::default();
    let router = build_router_with_handlers_and_config(vec![(route, Arc::new(AcceptHandler))], config, Vec::new())
        .expect("router");

    let server = problems::server(router);

    let response = server
        .post("/body-limit")
        .add_header("content-type", "application/json")
        .text(r#"{"note":"small"}"#)
        .await;

    assert_eq!(response.status_code(), StatusCode::OK);
}

#[tokio::test]
async fn body_over_limit_returns_413_with_route_override() {
    let route = body_limit_route(64);
    let config = ServerConfig::default();
    let router = build_router_with_handlers_and_config(vec![(route, Arc::new(AcceptHandler))], config, Vec::new())
        .expect("router");

    let server = problems::server(router);

    let oversized_note = "x".repeat(200);
    let response = server
        .post("/body-limit")
        .add_header("content-type", "application/json")
        .text(format!(r#"{{"note":"{oversized_note}"}}"#))
        .await;

    assert_eq!(response.status_code(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        response.header("content-type").to_str().unwrap(),
        CONTENT_TYPE_PROBLEM_JSON
    );

    let body: serde_json::Value = response.json();
    assert_eq!(body["status"], 413);
    assert_eq!(body["code"], "payload_too_large");
}

/// The server reads the body of a route with a request schema in another place than the body of a route without one.
#[tokio::test]
async fn server_limit_applies_to_every_route_that_reads_a_body() {
    let router = |expects_json_body, body_limit| {
        let route = Route {
            expects_json_body,
            body_limit,
            method: "POST".parse().unwrap(),
            path: "/body-limit".to_string(),
            handler_name: "accept".to_string(),
            ..Default::default()
        };
        let config = ServerConfig {
            max_body_size: Some(64),
            ..Default::default()
        };
        let router = build_router_with_handlers_and_config(vec![(route, Arc::new(AcceptHandler))], config, Vec::new())
            .expect("router");
        problems::server(router)
    };
    let body = |size: usize| format!(r#"{{"note":"{}"}}"#, "x".repeat(size));

    for expects_json_body in [false, true] {
        let post = async |body_limit, size| {
            router(expects_json_body, body_limit)
                .post("/body-limit")
                .bytes(Bytes::from(body(size)))
                .content_type("application/json")
                .await
        };

        assert_eq!(post(None, 32).await.status_code(), StatusCode::OK);

        let rejected = post(None, 200).await;
        assert_eq!(
            rejected.status_code(),
            StatusCode::PAYLOAD_TOO_LARGE,
            "{expects_json_body}"
        );
        let problem: serde_json::Value = rejected.json();
        assert_eq!(problem["code"], "payload_too_large");
        assert_eq!(problem["detail"], "The request body exceeds the limit of 64 bytes");

        let raised = post(Some(512), 200).await;
        assert_eq!(
            raised.status_code(),
            StatusCode::OK,
            "the limit of the route replaces the one of the server"
        );
        assert_eq!(
            post(Some(0), 200).await.status_code(),
            StatusCode::OK,
            "0 turns the limit off"
        );
    }
}

#[tokio::test]
async fn fast_handler_completes_before_route_timeout() {
    let route = timeout_route(2);
    let handler = SleepingHandler {
        sleep: Duration::from_millis(100),
    };
    let config = ServerConfig::default();
    let router =
        build_router_with_handlers_and_config(vec![(route, Arc::new(handler))], config, Vec::new()).expect("router");

    let server = problems::server(router);

    let response = server.get("/timeout").await;

    assert_eq!(response.status_code(), StatusCode::OK);
    let body: serde_json::Value = response.json();
    assert_eq!(body["status"], "ok");
    assert_eq!(body["duration"], "fast");
}

#[tokio::test]
async fn slow_handler_exceeds_route_timeout_returns_408() {
    let route = timeout_route(1);
    let handler = SleepingHandler {
        sleep: Duration::from_millis(1500),
    };
    let config = ServerConfig::default();
    let router =
        build_router_with_handlers_and_config(vec![(route, Arc::new(handler))], config, Vec::new()).expect("router");

    let server = problems::server(router);

    let response = server.get("/timeout").await;

    assert_eq!(response.status_code(), StatusCode::REQUEST_TIMEOUT);
    assert_eq!(response.json::<serde_json::Value>()["code"], "request_timeout");
}

#[tokio::test]
async fn route_level_body_limit_overrides_looser_server_global_limit() {
    let route = body_limit_route(64);
    let config = ServerConfig {
        max_body_size: Some(10 * 1024 * 1024),
        ..ServerConfig::default()
    };
    let router = build_router_with_handlers_and_config(vec![(route, Arc::new(AcceptHandler))], config, Vec::new())
        .expect("router");

    let server = problems::server(router);

    let oversized_note = "x".repeat(200);
    let response = server
        .post("/body-limit")
        .add_header("content-type", "application/json")
        .text(format!(r#"{{"note":"{oversized_note}"}}"#))
        .await;

    assert_eq!(response.status_code(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn route_level_timeout_overrides_unset_server_global_timeout() {
    let route = timeout_route(1);
    let handler = SleepingHandler {
        sleep: Duration::from_millis(1500),
    };
    let config = ServerConfig {
        response_headers_timeout_ms: Some(0),
        ..ServerConfig::default()
    };
    let router =
        build_router_with_handlers_and_config(vec![(route, Arc::new(handler))], config, Vec::new()).expect("router");

    let server = problems::server(router);

    let response = server.get("/timeout").await;

    assert_eq!(response.status_code(), StatusCode::REQUEST_TIMEOUT);
    assert_eq!(response.json::<serde_json::Value>()["code"], "request_timeout");
}
