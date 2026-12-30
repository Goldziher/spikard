//! What a client receives, and what the server logs, when the handler of an application fails.
//!
//! The tests share one global subscriber, so each finds its own events by the text of its failure.

#[path = "../../spikard-http/tests/common/log_capture.rs"]
mod log_capture;

use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use log_capture::{CapturedEvent, CapturedLogs};
use serde_json::{Value, json};
use spikard::{
    App, AppError, HandlerError, HandlerResult, HttpResponse, JsonRpcConfig, JsonRpcMethodInfo, ProblemCode,
    RequestContext, ServerConfig, get, handler_result_from_response, post,
};
use spikard_core::HostException;
use spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON;
use std::collections::HashMap;
use std::sync::LazyLock;
use tower::util::ServiceExt;
use tracing::Level;

/// Text that must stay on the server.
const MARKER: &str = "secret-marker";
const FIXED_DETAIL: &str = "The server failed to process the request";
const MAX_BODY: usize = 64 * 1024;

static LOGS: LazyLock<CapturedLogs> = LazyLock::new(CapturedLogs::install_globally);

async fn send(app: App, request: Request<Body>) -> Response<Body> {
    LazyLock::force(&LOGS);
    app.into_router()
        .expect("router")
        .oneshot(request)
        .await
        .expect("the router answers every request")
}

/// The response of a route whose handler returns `outcome`.
async fn respond_with(outcome: fn() -> HandlerResult) -> Response<Body> {
    let mut app = App::new();
    app.route(get("/route"), move |_ctx: RequestContext| async move { outcome() })
        .expect("route");
    let request = Request::get("/route").body(Body::empty()).expect("request");
    send(app, request).await
}

async fn text(response: Response<Body>) -> String {
    let bytes = to_bytes(response.into_body(), MAX_BODY).await.expect("body");
    String::from_utf8(bytes.to_vec()).expect("UTF-8 body")
}

/// Assert that the response is the problem of `code`, and return its text.
async fn assert_problem(response: Response<Body>, code: ProblemCode, detail: &str) -> String {
    assert_eq!(response.status(), code.status());
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).expect("content type"),
        CONTENT_TYPE_PROBLEM_JSON
    );
    let body = text(response).await;
    let problem: Value = serde_json::from_str(&body).expect("a problem document");
    assert_eq!(problem["code"], code.as_str());
    assert_eq!(problem["type"], code.type_uri());
    assert_eq!(problem["title"], code.title());
    assert_eq!(problem["status"], code.status().as_u16());
    assert_eq!(problem["detail"], detail);
    body
}

/// The error events that have `text` in one of their fields.
fn errors_with(text: &str) -> Vec<CapturedEvent> {
    LOGS.events()
        .into_iter()
        .filter(|event| event.level == Level::ERROR && event.fields.values().any(|value| value.contains(text)))
        .collect()
}

fn host_response(status_code: u16, headers: &[(&str, &str)]) -> spikard::Response {
    spikard::Response {
        content: Some(json!({ "ok": true })),
        status_code,
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect::<HashMap<_, _>>(),
    }
}

#[tokio::test]
async fn an_internal_error_hides_its_text_from_the_client_and_logs_it() {
    let response = respond_with(|| Err(HandlerError::internal("secret-marker in a Rust handler"))).await;

    let body = assert_problem(response, ProblemCode::InternalServerError, FIXED_DETAIL).await;
    assert!(!body.contains(MARKER), "{body}");

    let events = errors_with("secret-marker in a Rust handler");
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].field("code"), Some("internal_server_error"));
    assert_eq!(events[0].field("source"), Some("secret-marker in a Rust handler"));
}

#[tokio::test]
async fn an_application_error_other_than_decode_hides_its_text() {
    let outcomes: [fn() -> HandlerResult; 2] = [
        || Err(AppError::Route(MARKER.to_string()).into()),
        || Err(AppError::Server(MARKER.to_string()).into()),
    ];
    for outcome in outcomes {
        let response = respond_with(outcome).await;
        let body = assert_problem(response, ProblemCode::InternalServerError, FIXED_DETAIL).await;
        assert!(!body.contains(MARKER), "{body}");
    }
}

#[tokio::test]
async fn a_host_exception_hides_its_type_and_message_from_the_client() {
    let response = respond_with(|| {
        handler_result_from_response(Err(Box::new(HostException {
            type_name: "OperationalError".to_string(),
            message: "secret-marker in a host exception".to_string(),
        })))
    })
    .await;

    let body = assert_problem(response, ProblemCode::InternalServerError, FIXED_DETAIL).await;
    assert!(!body.contains(MARKER), "{body}");
    assert!(!body.contains("OperationalError"), "{body}");

    let events = errors_with("secret-marker in a host exception");
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(
        events[0].field("source"),
        Some("OperationalError: secret-marker in a host exception")
    );
}

#[tokio::test]
async fn a_boxed_host_failure_answers_a_fixed_problem() {
    let response =
        respond_with(|| handler_result_from_response(Err("ValueError: refused by the handler".into()))).await;

    let body = assert_problem(response, ProblemCode::InternalServerError, FIXED_DETAIL).await;
    assert!(!body.contains("refused"), "{body}");
}

#[test]
fn a_host_failure_is_an_internal_error_with_the_name_of_the_exception() {
    let exception = HostException {
        type_name: "KeyError".to_string(),
        message: MARKER.to_string(),
    };
    let error = handler_result_from_response(Err(Box::new(exception))).expect_err("a host exception is an error");
    assert!(
        matches!(&error, HandlerError::Internal { host_exception: Some(name), .. } if name == "KeyError"),
        "{error:?}"
    );

    let error = handler_result_from_response(Err(MARKER.into())).expect_err("a boxed string is an error");
    assert!(
        matches!(
            &error,
            HandlerError::Internal {
                host_exception: None,
                ..
            }
        ),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_host_response_keeps_its_status_headers_and_body() {
    let response = respond_with(|| {
        handler_result_from_response(Ok(host_response(StatusCode::CREATED.as_u16(), &[("x-id", "7")])))
    })
    .await;

    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers().get("x-id").expect("x-id"), "7");
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).expect("content type"),
        "application/json"
    );
    assert_eq!(text(response).await, r#"{"ok":true}"#);
}

#[tokio::test]
async fn a_host_response_that_http_does_not_allow_is_an_internal_error() {
    type Outcome = fn() -> HandlerResult;
    let cases: [(Outcome, &str); 4] = [
        (
            || handler_result_from_response(Ok(host_response(0, &[]))),
            "the handler returned 0, which is not an HTTP status",
        ),
        (
            || handler_result_from_response(Ok(host_response(1000, &[]))),
            "the handler returned 1000, which is not an HTTP status",
        ),
        (
            || handler_result_from_response(Ok(host_response(200, &[("bad name", "1")]))),
            r#"the handler returned a header with the invalid name "bad name""#,
        ),
        (
            || handler_result_from_response(Ok(host_response(200, &[("x-token", "secret-marker\r\nx-injected: 1")]))),
            "the handler returned an invalid value for the header `x-token`",
        ),
    ];

    for (outcome, cause) in cases {
        let response = respond_with(outcome).await;
        assert!(response.headers().get("x-injected").is_none());
        let body = assert_problem(response, ProblemCode::InternalServerError, FIXED_DETAIL).await;
        assert!(!body.contains(MARKER), "{body}");

        let events = errors_with(cause);
        assert_eq!(events.len(), 1, "{cause}: {events:?}");
        assert_eq!(
            events[0].field("source"),
            Some(cause),
            "the value of a header is not logged"
        );
    }
}

#[tokio::test]
async fn a_body_that_the_handler_cannot_decode_is_a_bad_request() {
    #[derive(Debug, serde::Deserialize)]
    #[allow(dead_code, reason = "only the failure to decode it matters")]
    struct Order {
        quantity: u32,
    }

    let mut app = App::new();
    app.route(post("/orders"), |ctx: RequestContext| async move {
        let _order: Order = ctx.json()?;
        Ok(HttpResponse::new(StatusCode::OK))
    })
    .expect("route");
    let request = Request::post("/orders")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .expect("request");

    let response = send(app, request).await;

    assert_problem(
        response,
        ProblemCode::BadRequest,
        "the request body does not match the expected type: missing field `quantity`",
    )
    .await;
}

#[tokio::test]
async fn a_failed_json_rpc_call_hides_the_host_exception() {
    let mut app = App::new().config(ServerConfig {
        jsonrpc: Some(JsonRpcConfig::default()),
        ..ServerConfig::default()
    });
    let method = JsonRpcMethodInfo {
        method_name: "orders.create".to_string(),
        description: None,
        params_schema: None,
        result_schema: None,
        deprecated: false,
        tags: Vec::new(),
    };
    app.route(
        post("/orders").jsonrpc_method(method),
        |_ctx: RequestContext| async move {
            handler_result_from_response(Err(Box::new(HostException {
                type_name: "OperationalError".to_string(),
                message: "secret-marker in a JSON-RPC call".to_string(),
            })))
        },
    )
    .expect("route");
    let call = json!({ "jsonrpc": "2.0", "method": "orders.create", "id": 1 });
    let request = Request::post("/rpc")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(call.to_string()))
        .expect("request");

    let body = text(send(app, request).await).await;

    assert!(!body.contains(MARKER), "{body}");
    assert!(!body.contains("OperationalError"), "{body}");
    let document: Value = serde_json::from_str(&body).expect("a JSON-RPC response");
    assert_eq!(document["id"], 1);
    assert_eq!(document["error"]["code"], -32603);
    assert_eq!(document["error"]["data"]["code"], "internal_server_error");
    assert_eq!(document["error"]["data"]["detail"], FIXED_DETAIL);
    assert_eq!(errors_with("secret-marker in a JSON-RPC call").len(), 1);
}
