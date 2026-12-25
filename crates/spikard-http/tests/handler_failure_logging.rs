//! The server logs what it hides from the client when a handler fails.
//!
//! The tests share one global subscriber, so each finds its own events by the text or the code of its failure.

#[path = "common/log_capture.rs"]
mod log_capture;
#[path = "common/problems.rs"]
mod problems;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use log_capture::{CapturedEvent, CapturedLogs};
use serde_json::{Value, json};
use spikard_core::ProblemFieldError;
use spikard_core::router::JsonRpcMethodInfo;
use spikard_http::server::build_router_with_handlers_and_config;
use spikard_http::{Error, Handler, HandlerResult, JsonRpcConfig, Method, RequestData, Route, ServerConfig};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock};
use tracing::Level;

static LOGS: LazyLock<CapturedLogs> = LazyLock::new(CapturedLogs::install_globally);

/// Fails with the error that the function returns.
struct FailingHandler(fn() -> Error);

impl Handler for FailingHandler {
    fn call(
        &self,
        _request: Request<Body>,
        _request_data: RequestData,
    ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Err((self.0)()) })
    }
}

fn server(route: Route, config: ServerConfig, error: fn() -> Error) -> axum_test::TestServer {
    LazyLock::force(&LOGS);
    let handler: Arc<dyn Handler> = Arc::new(FailingHandler(error));
    let router = build_router_with_handlers_and_config(vec![(route, handler)], config, Vec::new()).expect("router");
    problems::server(router)
}

/// The error events that have `text` in one of their fields.
fn errors_with(text: &str) -> Vec<CapturedEvent> {
    LOGS.events()
        .into_iter()
        .filter(|event| event.level == Level::ERROR && event.fields.values().any(|value| value.contains(text)))
        .collect()
}

#[tokio::test]
async fn a_failed_json_rpc_call_logs_the_cause_that_the_response_leaves_out() {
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
    let config = ServerConfig {
        jsonrpc: Some(JsonRpcConfig::default()),
        ..ServerConfig::default()
    };
    let server = server(route, config, || Error::internal("Handler error"));

    let response = server
        .post("/rpc")
        .json(&json!({"jsonrpc": "2.0", "method": "fail", "id": 1}))
        .await
        .text();

    assert!(!response.contains("Handler error"), "{response}");
    let document: Value = serde_json::from_str(&response).expect("a JSON-RPC response");
    assert_eq!(
        document["error"]["data"],
        json!({"details": "The server failed to process the request"})
    );

    let events = errors_with("Handler error");
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].field("code"), Some("internal_server_error"));
    assert_eq!(events[0].field("source"), Some("Handler error"));
}

#[tokio::test]
async fn a_response_that_fails_its_schema_logs_where_but_not_what() {
    let route = Route {
        method: Method::Get,
        path: "/price".to_string(),
        handler_name: "price".to_string(),
        ..Route::default()
    };
    let server = server(route, ServerConfig::default(), || Error::ResponseValidation {
        errors: vec![ProblemFieldError {
            error_type: "float_parsing".to_string(),
            loc: vec!["body".to_string(), "price".to_string()],
            msg: "response-value is not a number".to_string(),
            input: Some(json!("response-value")),
            ctx: None,
        }],
    });

    let response = server.get("/price").await;

    assert_eq!(response.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
    let body = response.text();
    assert!(!body.contains("price"), "{body}");
    assert!(!body.contains("response-value"), "{body}");

    let events = errors_with("response_validation_failed");
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].field("failures"), Some(r#"["body.price: float_parsing"]"#));
    assert!(errors_with("response-value").is_empty());
}
