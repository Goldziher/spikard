//! The client learns the cause of a failure only when `ServerConfig::expose_error_details` is on. The log always has it.
//!
//! The tests share one global subscriber, so each finds its own events by the marker of its failure.

#[path = "common/log_capture.rs"]
mod log_capture;
#[path = "common/problems.rs"]
mod problems;

use axum::http::StatusCode;
use log_capture::CapturedLogs;
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    Error, Handler, HandlerResult, HookError, JsonRpcConfig, JsonRpcMethodInfo, LifecycleHooks, Method, RequestData,
    Route, ServerConfig, request_hook,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock};
use tracing::Level;
use uuid::Uuid;

const HIDDEN: &str = "The server failed to process the request";

static LOGS: LazyLock<CapturedLogs> = LazyLock::new(CapturedLogs::install_globally);

/// Fails with this text, as an error or as a panic.
#[derive(Clone, Copy)]
enum Failing {
    Error(&'static str),
    Panic(&'static str),
}

impl Handler for Failing {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            match self {
                Self::Error(marker) => Err(Error::internal(*marker)),
                Self::Panic(marker) => panic!("{marker}"),
            }
        })
    }
}

fn server(handler: Failing, config: ServerConfig) -> axum_test::TestServer {
    LazyLock::force(&LOGS);
    let route = Route {
        method: Method::Post,
        path: "/fail".to_string(),
        handler_name: "fail".to_string(),
        jsonrpc_method: Some(JsonRpcMethodInfo {
            method_name: "fail".to_string(),
            description: None,
            params_schema: None,
            result_schema: None,
            deprecated: false,
            tags: Vec::new(),
        }),
        ..Route::default()
    };
    let handler: Arc<dyn Handler> = Arc::new(handler);
    let router = build_router_with_handlers_and_config(vec![(route, handler)], config, Vec::new()).expect("router");
    problems::server(router)
}

fn exposing(expose_error_details: bool) -> ServerConfig {
    ServerConfig {
        expose_error_details,
        enable_request_id: true,
        jsonrpc: Some(JsonRpcConfig::default()),
        ..ServerConfig::default()
    }
}

/// How many error events have `marker` in one of their fields.
fn logged(marker: &str) -> usize {
    LOGS.events()
        .iter()
        .filter(|event| event.level == Level::ERROR && event.fields.values().any(|value| value.contains(marker)))
        .count()
}

/// The request ID of the one log entry that has `marker`, from the spans around it.
fn logged_request_id(marker: &str) -> String {
    let events: Vec<_> = LOGS
        .events()
        .into_iter()
        .filter(|event| event.level == Level::ERROR && event.fields.values().any(|value| value.contains(marker)))
        .collect();
    assert_eq!(events.len(), 1, "{marker}: {events:?}");
    events[0]
        .span_fields
        .get("http.request.id")
        .expect("a request ID")
        .clone()
}

/// The problem of a failed request with the ID `req-1`.
async fn failure(server: &axum_test::TestServer) -> Value {
    let response = server.post("/fail").add_header("x-request-id", "req-1").await;
    assert_eq!(response.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        response.header("content-type"),
        "application/problem+json; charset=utf-8"
    );
    let problem: Value = response.json();
    assert_eq!(problem["code"], "internal_server_error");
    assert_eq!(problem["request_id"], "req-1");
    problem
}

#[tokio::test]
async fn a_failed_handler_is_explained_in_the_log_only() {
    for (handler, marker) in [
        (Failing::Error("hidden-error-marker"), "hidden-error-marker"),
        (Failing::Panic("hidden-panic-marker"), "hidden-panic-marker"),
    ] {
        let problem = failure(&server(handler, exposing(false))).await;

        assert_eq!(problem["detail"], HIDDEN, "{marker}");
        assert!(!problem.to_string().contains(marker), "{problem}");
        assert_eq!(logged(marker), 1, "{marker}");
    }
}

#[tokio::test]
async fn the_switch_sends_the_cause_and_the_log_still_has_it() {
    for (handler, marker, detail) in [
        (
            Failing::Error("shown-error-marker"),
            "shown-error-marker",
            "the handler failed: shown-error-marker",
        ),
        (
            Failing::Panic("shown-panic-marker"),
            "shown-panic-marker",
            "a task panicked: shown-panic-marker",
        ),
    ] {
        let problem = failure(&server(handler, exposing(true))).await;

        assert_eq!(problem["detail"], detail);
        assert_eq!(logged(marker), 1, "{marker}");
    }
}

#[tokio::test]
async fn a_failed_hook_follows_the_switch() {
    for (expose, detail) in [(false, HIDDEN), (true, "hook tenant failed: no tenant database")] {
        let hooks = LifecycleHooks::builder()
            .on_request(request_hook("tenant", |_request| async {
                Err(HookError::new("no tenant database"))
            }))
            .build();
        let config = ServerConfig {
            lifecycle_hooks: Some(Arc::new(hooks)),
            ..exposing(expose)
        };

        let problem = failure(&server(Failing::Error("not reached"), config)).await;

        assert_eq!(problem["detail"], detail);
    }
}

#[tokio::test]
async fn a_failed_json_rpc_call_follows_the_switch() {
    for (expose, marker, detail) in [
        (false, "hidden-rpc-marker", HIDDEN),
        (true, "shown-rpc-marker", "the handler failed: shown-rpc-marker"),
    ] {
        let server = server(Failing::Error(marker), exposing(expose));

        let response: Value = server
            .post("/rpc")
            .json(&json!({"jsonrpc": "2.0", "method": "fail", "id": 1}))
            .await
            .json();

        let problem = &response["error"]["data"];
        assert_eq!(problem["code"], "internal_server_error");
        assert_eq!(problem["detail"], detail);
        assert_eq!(logged(marker), 1, "{marker}");
    }
}

#[tokio::test]
async fn the_log_entry_has_the_request_id_of_the_client() {
    for (handler, marker) in [
        (Failing::Error("joined-error-marker"), "joined-error-marker"),
        (Failing::Panic("joined-panic-marker"), "joined-panic-marker"),
    ] {
        failure(&server(handler, exposing(false))).await;

        assert_eq!(logged_request_id(marker), "req-1", "{marker}");
    }
}

/// Request IDs are off by default. A failure has one nevertheless, so that the client can quote it.
#[tokio::test]
async fn the_default_server_returns_the_id_of_the_log_entry_with_a_failure_only() {
    let config = || ServerConfig {
        jsonrpc: Some(JsonRpcConfig::default()),
        ..ServerConfig::default()
    };
    for (path, handler, marker) in [
        ("/fail", Failing::Error("default-error-marker"), "default-error-marker"),
        ("/fail", Failing::Panic("default-panic-marker"), "default-panic-marker"),
        ("/rpc", Failing::Error("default-rpc-marker"), "default-rpc-marker"),
    ] {
        let response = server(handler, config())
            .post(path)
            .add_header("x-request-id", "req-1")
            .json(&json!({"jsonrpc": "2.0", "method": "fail", "id": 1}))
            .await;

        let id = response.header("x-request-id");
        let id = id.to_str().expect("ASCII request ID");
        assert!(Uuid::parse_str(id).is_ok(), "{marker}: {id}");
        assert_eq!(logged_request_id(marker), id, "{marker}");
        assert!(!response.text().contains(marker), "{marker}");
    }

    let response = server(Failing::Error("not reached"), config()).get("/unknown").await;
    assert_eq!(response.status_code(), StatusCode::NOT_FOUND);
    assert!(!response.contains_header("x-request-id"));
}

#[tokio::test]
async fn an_error_of_the_client_is_the_same_with_the_switch() {
    let mut problems = Vec::new();
    for expose in [false, true] {
        let response = server(Failing::Error("not reached"), exposing(expose))
            .get("/unknown")
            .await;
        assert_eq!(response.status_code(), StatusCode::NOT_FOUND);
        problems.push(response.json::<Value>());
    }

    assert_eq!(problems[0], problems[1]);
}

#[tokio::test]
async fn building_a_server_that_sends_causes_logs_a_warning() {
    const WARNING: &str = "the server sends the cause of a failure to the client; turn `expose_error_details` off";

    let _server = server(Failing::Error("not reached"), exposing(true));

    assert!(
        LOGS.events()
            .iter()
            .any(|event| event.level == Level::WARN && event.has_message(WARNING))
    );
}
