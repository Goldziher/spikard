//! Runs `fixtures/trace_context.json`: a handler and the bindings see the trace of the caller.
//!
//! The fixtures have a `probe` in place of an `http` block, because the IDs of a new trace are random and no expected
//! response can name them.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    Handler, HandlerResult, HttpResponse, RequestData, Route, RouteMetadata, ServerConfig, TraceContext,
};
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tower::ServiceExt;

const FIXTURES: &str = include_str!("../../../fixtures/trace_context.json");
/// Change it together with the fixtures, so that a case cannot get lost.
const CASE_COUNT: usize = 4;

#[derive(Deserialize)]
struct Case {
    id: String,
    probe: Probe,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Probe {
    TraceContext {
        /// The headers of each request
        requests: Vec<Vec<(String, String)>>,
        /// What the handler reads for each request, or nothing if a new trace starts
        continues: Option<Continued>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Continued {
    trace_id: String,
    parent_span_id: String,
    sampled: bool,
    tracestate: Option<String>,
}

/// Answers with the trace context in the form that the bindings get, and the header for a call of its own.
struct Echo;

impl Handler for Echo {
    fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let wire = serde_json::to_value(&request).expect("a request serializes");
            Ok(HttpResponse::json(json!({
                "trace_context": wire["trace_context"],
                "outbound": request.trace_context().child().to_traceparent(),
            })))
        })
    }
}

fn router() -> Router {
    let route = Route {
        path: "/trace".to_string(),
        ..Route::default()
    };
    let mut builder = RouterBuilder::new(ServerConfig::default());
    builder
        .route(route, RouteMetadata::default(), Arc::new(Echo))
        .expect("a valid path");
    builder.build().expect("valid settings").into_router()
}

async fn echo(router: &Router, headers: &[(String, String)]) -> Value {
    let mut request = Request::get("/trace");
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let request = request.body(Body::empty()).expect("a valid request");
    let response = router.clone().oneshot(request).await.expect("the router cannot fail");
    assert_eq!(response.status(), StatusCode::OK, "{headers:?}");
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body reads");
    serde_json::from_slice(&body).expect("a JSON body")
}

fn assert_continues(context: &Value, expected: &Continued, at: &str) {
    assert_eq!(context["trace_id"], expected.trace_id, "{at}");
    assert_eq!(context["parent_span_id"], expected.parent_span_id, "{at}");
    assert_ne!(context["span_id"], expected.parent_span_id, "{at}");
    assert_eq!(context["sampled"], expected.sampled, "{at}");
    assert_eq!(context["tracestate"], json!(expected.tracestate), "{at}");
}

fn assert_new_trace(context: &Value, headers: &[(String, String)], at: &str) {
    let trace_id = text(context, "trace_id");
    assert!(!headers.iter().any(|(_, value)| value.contains(&trace_id)), "{at}");
    assert_eq!(context["parent_span_id"], Value::Null, "{at}");
    assert_eq!(context["sampled"], false, "{at}");
    assert_eq!(context["tracestate"], Value::Null, "{at}");
}

fn text(object: &Value, key: &str) -> String {
    object[key].as_str().expect("a text").to_string()
}

#[tokio::test]
async fn handler_reads_incoming_trace_id() {
    let cases: Vec<Case> = serde_json::from_str(FIXTURES).expect("valid fixtures");
    assert_eq!(cases.len(), CASE_COUNT);
    let router = router();

    for Case { id, probe } in cases {
        let Probe::TraceContext { requests, continues } = probe;
        assert!(!requests.is_empty(), "{id} has no request");
        let mut span_ids = BTreeSet::new();
        let mut trace_ids = BTreeSet::new();
        for headers in &requests {
            let answer = echo(&router, headers).await;
            let context = &answer["trace_context"];
            let at = format!("{id}: {headers:?}");
            if let Some(expected) = &continues {
                assert_continues(context, expected, &at);
            } else {
                assert_new_trace(context, headers, &at);
            }
            span_ids.insert(text(context, "span_id"));
            trace_ids.insert(text(context, "trace_id"));
        }
        assert_eq!(
            span_ids.len(),
            requests.len(),
            "{id}: each request has a span of its own"
        );
        let traces = if continues.is_some() { 1 } else { requests.len() };
        assert_eq!(trace_ids.len(), traces, "{id}");
    }
}

#[tokio::test]
async fn an_outbound_call_joins_the_trace_with_a_new_span() {
    let sent = "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01";

    let answer = echo(&router(), &[("traceparent".to_string(), sent.to_string())]).await;

    let call = TraceContext::parse(&text(&answer, "outbound"), None).expect("a valid header");
    assert_eq!(call.trace_id(), "0af7651916cd43dd8448eb211c80319c");
    assert_ne!(call.span_id(), "b7ad6b7169203331");
    assert_ne!(call.span_id(), text(&answer["trace_context"], "span_id"));
    assert!(call.is_sampled());
}
