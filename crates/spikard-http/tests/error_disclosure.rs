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
use spikard_http::server::build_router_with_handlers_and_config;
use spikard_http::{
    Error, Handler, HandlerResult, HookError, JsonRpcConfig, JsonRpcMethodInfo, LifecycleHooks, Method, RequestData,
    Route, ServerConfig, request_hook,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock};
use tracing::Level;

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

/// The problem of a failed request with the ID `req-1`.
async fn failure(server: &axum_test::TestServer) -> Value {
    let response = server.post("/fail").add_header("x-request-id", "req-1").await;
    assert_eq!(response.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.header("content-type"), "application/problem+json");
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
    for (expose, marker, details) in [
        (false, "hidden-rpc-marker", HIDDEN),
        (true, "shown-rpc-marker", "the handler failed: shown-rpc-marker"),
    ] {
        let server = server(Failing::Error(marker), exposing(expose));

        let response: Value = server
            .post("/rpc")
            .json(&json!({"jsonrpc": "2.0", "method": "fail", "id": 1}))
            .await
            .json();

        assert_eq!(response["error"]["data"], json!({"details": details}));
        assert_eq!(logged(marker), 1, "{marker}");
    }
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
