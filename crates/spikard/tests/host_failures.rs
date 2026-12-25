//! What a client receives, and what the server logs, when a call into a host language fails.
//!
//! The tests share one global subscriber, so each finds its own events by the text of its failure.

#[path = "../../spikard-http/tests/common/log_capture.rs"]
mod log_capture;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use log_capture::{CapturedEvent, CapturedLogs};
use serde_json::Value;
use spikard::host::{HostBody, HostException, HostFailure, HostRequest, HostResponse, Reply};
use spikard::{App, Handler, HandlerCapabilities, HandlerResult, ProblemCode, ProblemDetails, RequestData, post};
use spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock};
use tower::util::ServiceExt;
use tracing::Level;

/// Text that must stay on the server.
const MARKER: &str = "secret-marker";
const FIXED_DETAIL: &str = "The server failed to process the request";
const MAX_BODY: usize = 64 * 1024;

static LOGS: LazyLock<CapturedLogs> = LazyLock::new(CapturedLogs::install_globally);

type HostFunction = fn(&HostRequest, &Reply<HostResponse>);

/// A handler as a binding writes it: it calls the host on another thread and waits for the reply.
struct HostHandler(HostFunction);

impl Handler for HostHandler {
    fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        let function = self.0;
        Box::pin(async move {
            let (reply, call) = Reply::channel();
            let request = HostRequest::new(request);
            let host = std::thread::spawn(move || function(&request, &reply));
            let response = call.await?.into_http()?;
            host.join().expect("host thread");
            Ok(response)
        })
    }

    fn capabilities(&self) -> HandlerCapabilities {
        HandlerCapabilities::builder().parsed_body(false).build()
    }
}

struct Answer {
    status: StatusCode,
    content_type: Option<String>,
    cookies: Vec<String>,
    body: Vec<u8>,
}

async fn send(function: HostFunction, content_type: &str, body: &'static [u8]) -> Answer {
    LazyLock::force(&LOGS);
    let mut app = App::new();
    let handler: Arc<dyn Handler> = Arc::new(HostHandler(function));
    app.route(post("/route"), handler).expect("route");
    let request = Request::post("/route")
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .expect("request");
    let response = app
        .into_router()
        .expect("router")
        .oneshot(request)
        .await
        .expect("the router answers every request");
    let text = |value: &axum::http::HeaderValue| value.to_str().expect("a text header").to_string();
    Answer {
        status: response.status(),
        content_type: response.headers().get(header::CONTENT_TYPE).map(text),
        cookies: response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(text)
            .collect(),
        body: to_bytes(response.into_body(), MAX_BODY).await.expect("body").to_vec(),
    }
}

/// Assert that the answer is the problem of `code`, and return the document.
fn assert_problem(answer: &Answer, code: ProblemCode) -> Value {
    assert_eq!(answer.status, code.status());
    assert_eq!(answer.content_type.as_deref(), Some(CONTENT_TYPE_PROBLEM_JSON));
    let problem: Value = serde_json::from_slice(&answer.body).expect("a problem document");
    assert_eq!(problem["code"], code.as_str());
    problem
}

/// The error events whose cause is `source`.
fn errors_with(source: &str) -> Vec<CapturedEvent> {
    LOGS.events()
        .into_iter()
        .filter(|event| event.level == Level::ERROR && event.field("source") == Some(source))
        .collect()
}

fn respond(status: i64, headers: &[(&str, &str)], body: HostBody) -> HostResponse {
    HostResponse {
        status,
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect(),
        body,
    }
}

#[tokio::test]
async fn an_exception_is_in_the_log_and_not_in_the_response() {
    let answer = send(
        |_, reply| {
            reply.fail(HostFailure::Exception(HostException {
                type_name: "OperationalError".to_string(),
                message: "secret-marker in a host call".to_string(),
            }));
        },
        "application/json",
        b"{}",
    )
    .await;

    let problem = assert_problem(&answer, ProblemCode::InternalServerError);
    assert_eq!(problem["detail"], FIXED_DETAIL);
    let body = problem.to_string();
    assert!(!body.contains(MARKER), "{body}");
    assert!(!body.contains("OperationalError"), "{body}");
    assert_eq!(errors_with("OperationalError: secret-marker in a host call").len(), 1);
}

#[tokio::test]
async fn a_dropped_reply_is_an_internal_error() {
    let answer = send(|_, _| {}, "application/json", b"{}").await;

    let problem = assert_problem(&answer, ProblemCode::InternalServerError);
    assert_eq!(problem["detail"], FIXED_DETAIL);
    assert_eq!(errors_with("the host dropped the call without an answer").len(), 1);
}

#[tokio::test]
async fn a_problem_of_the_host_is_sent_as_it_is() {
    let answer = send(
        |_, reply| {
            reply.fail(HostFailure::Problem(Box::new(ProblemDetails::not_found("no order 7"))));
        },
        "application/json",
        b"{}",
    )
    .await;

    let problem = assert_problem(&answer, ProblemCode::NotFound);
    assert_eq!(problem["detail"], "no order 7");
}

#[tokio::test]
async fn an_invalid_response_is_an_internal_error_with_a_logged_cause() {
    let cases: [(HostFunction, &str); 4] = [
        (
            |_, reply| {
                reply.resolve(respond(99, &[], HostBody::Empty));
            },
            "InvalidResponse: the handler returned the status 99, which is not between 200 and 599",
        ),
        (
            |_, reply| {
                reply.resolve(respond(199, &[], HostBody::Empty));
            },
            "InvalidResponse: the handler returned the status 199, which is not between 200 and 599",
        ),
        (
            |_, reply| {
                reply.resolve(respond(600, &[], HostBody::Empty));
            },
            "InvalidResponse: the handler returned the status 600, which is not between 200 and 599",
        ),
        (
            |_, reply| {
                reply.resolve(respond(200, &[("bad name", "1")], HostBody::Empty));
            },
            r#"InvalidResponse: the handler returned a header with the invalid name "bad name""#,
        ),
    ];

    for (function, cause) in cases {
        let answer = send(function, "application/json", b"{}").await;

        let problem = assert_problem(&answer, ProblemCode::InternalServerError);
        assert_eq!(problem["detail"], FIXED_DETAIL, "{cause}");
        assert_eq!(errors_with(cause).len(), 1, "{cause}");
    }
}

#[tokio::test]
async fn binary_bytes_and_repeated_cookies_survive() {
    let bytes: &'static [u8] = &[0, 159, 146, 150, 255];
    let answer = send(
        |request, reply| {
            let body = request.with(|request| request.body().clone()).expect("the request");
            let cookies = [("set-cookie", "a=1"), ("set-cookie", "b=2")];
            reply.resolve(respond(200, &cookies, HostBody::Bytes(body)));
        },
        "application/octet-stream",
        bytes,
    )
    .await;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.content_type.as_deref(), Some("application/octet-stream"));
    assert_eq!(answer.cookies, ["a=1", "b=2"]);
    assert_eq!(answer.body, bytes);
}

#[tokio::test]
async fn malformed_json_fails_only_when_the_host_reads_it() {
    let malformed = b"{";
    let ignored = send(
        |_, reply| {
            reply.resolve(respond(204, &[], HostBody::Empty));
        },
        "application/json",
        malformed,
    )
    .await;
    assert_eq!(ignored.status, StatusCode::NO_CONTENT);

    let read = send(
        |request, reply| {
            let bytes = request.json_bytes().expect("the bytes of the body");
            // The JSON parser of the host rejects the bytes.
            let error = serde_json::from_slice::<Value>(&bytes).expect_err("malformed JSON");
            reply.fail(HostFailure::InvalidBody(spikard::BodyError::InvalidJson {
                line: error.line(),
                column: error.column(),
            }));
        },
        "application/json",
        malformed,
    )
    .await;
    assert_problem(&read, ProblemCode::BadRequest);
}

#[tokio::test]
async fn a_body_of_another_type_is_refused_when_the_host_reads_it_as_json() {
    let answer = send(
        |request, reply| {
            let error = request.json_bytes().expect_err("the body is text");
            reply.fail(error.into());
        },
        "text/plain",
        b"hi",
    )
    .await;

    assert_problem(&answer, ProblemCode::UnsupportedMediaType);
}
