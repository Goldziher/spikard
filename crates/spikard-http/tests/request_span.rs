//! Every request has one span, whatever step answers it.
//!
//! The tests share one global subscriber, so each request has a path of its own.

#[path = "common/problems.rs"]
mod problems;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderName, Request, StatusCode};
use axum::response::Response;
use futures::FutureExt;
use serde_json::Value;
use spikard_http::__private::RouterBuilder;
use spikard_http::telemetry::names;
use spikard_http::{
    Error, Handler, HandlerResult, HttpResponse, RateLimitConfig, RateLimitKey, RequestData, Route, RouteMetadata,
    ServerConfig,
};
use std::collections::BTreeMap;
use std::fmt::Debug;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;
use tower::ServiceExt;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;

const FIXTURES: &str = include_str!("../../../fixtures/server_config.json");

/// A request span with the fields that it was created with and those that were recorded later.
#[derive(Clone, Debug)]
struct Recorded {
    level: Level,
    target: String,
    fields: BTreeMap<String, String>,
}

impl Recorded {
    fn field(&self, name: names::FieldName) -> Option<&str> {
        self.fields.get(name.name).map(String::as_str)
    }
}

impl Visit for Recorded {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.fields.insert(field.name().to_string(), value.to_string());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.fields.insert(field.name().to_string(), format!("{value:?}"));
    }
}

/// The position of a span in [`Spans`]
struct Position(usize);

#[derive(Clone, Default)]
struct Spans(Arc<Mutex<Vec<Recorded>>>);

impl<S> Layer<S> for Spans
where
    S: Subscriber + for<'span> LookupSpan<'span>,
{
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let metadata = attributes.metadata();
        if metadata.name() != names::REQUEST_SPAN.name {
            return;
        }
        let mut recorded = Recorded {
            level: *metadata.level(),
            target: metadata.target().to_string(),
            fields: BTreeMap::new(),
        };
        attributes.record(&mut recorded);
        let mut spans = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let span = context.span(id).expect("a new span is in the registry");
        span.extensions_mut().insert(Position(spans.len()));
        spans.push(recorded);
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, context: Context<'_, S>) {
        let span = context.span(id).expect("an open span is in the registry");
        let position = span.extensions().get::<Position>().map(|Position(position)| *position);
        if let Some(position) = position {
            values.record(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner)[position]);
        }
    }
}

static SPANS: LazyLock<Spans> = LazyLock::new(|| {
    let spans = Spans::default();
    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(spans.clone()))
        .expect("this test binary has no other global subscriber");
    spans
});

/// The spans of the requests for `path`.
fn spans_of(path: &str) -> Vec<Recorded> {
    SPANS
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|span| span.field(names::URL_PATH) == Some(path))
        .cloned()
        .collect()
}

/// The only span of the requests for `path`.
fn span_of(path: &str) -> Recorded {
    let mut spans = spans_of(path);
    assert_eq!(spans.len(), 1, "{path}: {spans:?}");
    spans.remove(0)
}

/// What the handler of a route does.
enum Answer {
    TraceId,
    Hangs,
    Panics,
    Fails,
}

impl Handler for Answer {
    fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            match self {
                Self::TraceId => Ok(HttpResponse::text(request.trace_context().trace_id())),
                Self::Hangs => std::future::pending().await,
                Self::Panics => panic!("the handler panics on purpose"),
                Self::Fails => Err(Error::internal("the handler fails on purpose")),
            }
        })
    }
}

fn router(config: ServerConfig, path: &str, answer: Answer) -> Router {
    LazyLock::force(&SPANS);
    let route = Route {
        path: path.to_string(),
        ..Route::default()
    };
    let mut builder = RouterBuilder::new(config);
    builder
        .route(route, RouteMetadata::default(), Arc::new(answer))
        .expect("a valid path");
    builder.build().expect("valid settings").into_router()
}

async fn send(router: &Router, request: Request<Body>) -> Response {
    problems::checked(router.clone())
        .oneshot(request)
        .await
        .expect("the router cannot fail")
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).expect("a valid request")
}

#[tokio::test]
async fn one_span_with_method_route_status_and_id() {
    let config = ServerConfig {
        enable_request_id: true,
        ..ServerConfig::default()
    };
    let router = router(config, "/one/{id}", Answer::TraceId);
    let mut request = get("/one/1");
    request
        .headers_mut()
        .insert("x-request-id", "req-1".parse().expect("a header value"));

    let response = send(&router, request).await;

    assert_eq!(response.status(), StatusCode::OK);
    let span = span_of("/one/1");
    assert_eq!(span.level, Level::INFO);
    assert_eq!(span.target, names::REQUEST_TARGET);
    assert_eq!(span.field(names::OTEL_KIND), Some("server"));
    assert_eq!(span.field(names::HTTP_REQUEST_METHOD), Some("GET"));
    assert_eq!(span.field(names::HTTP_ROUTE), Some("/one/{id}"));
    assert_eq!(span.field(names::HTTP_RESPONSE_STATUS_CODE), Some("200"));
    assert_eq!(span.field(names::HTTP_REQUEST_ID), Some("req-1"));
    assert_eq!(span.field(names::ERROR_TYPE), None);
    let duration = span.field(names::REQUEST_DURATION_MS).expect("a duration");
    assert!(duration.parse::<f64>().is_ok_and(|millis| millis >= 0.0), "{duration}");
}

#[tokio::test]
async fn the_handler_and_the_span_have_the_same_trace_id() {
    let router = router(ServerConfig::default(), "/trace", Answer::TraceId);

    let response = send(&router, get("/trace")).await;

    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body reads");
    let trace_id = String::from_utf8(body.to_vec()).expect("a text body");
    assert_eq!(trace_id.len(), 32);
    assert_eq!(span_of("/trace").field(names::TRACE_ID), Some(trace_id.as_str()));
}

#[tokio::test]
async fn the_name_has_the_template_and_not_the_path() {
    let router = router(ServerConfig::default(), "/users/{id}", Answer::TraceId);

    send(&router, get("/users/42?token=query-secret")).await;

    let span = span_of("/users/42");
    assert_eq!(span.field(names::OTEL_NAME), Some("GET /users/{id}"));
    for (name, value) in &span.fields {
        assert!(
            name == names::URL_PATH.name || !value.contains("/users/42"),
            "{name}: {value}"
        );
        assert!(!value.contains("query-secret"), "{name}: {value}");
    }
}

#[tokio::test(start_paused = true)]
async fn timeout_rejection_still_has_a_span() {
    let config = ServerConfig {
        response_headers_timeout_ms: Some(50),
        ..ServerConfig::default()
    };
    let router = router(config, "/slow", Answer::Hangs);

    let response = send(&router, get("/slow")).await;

    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    let span = span_of("/slow");
    assert_eq!(span.field(names::HTTP_RESPONSE_STATUS_CODE), Some("408"));
    assert_eq!(span.field(names::HTTP_ROUTE), Some("/slow"));
}

#[tokio::test]
async fn a_refusal_of_the_rate_limit_has_a_span() {
    let config = ServerConfig {
        rate_limit: Some(RateLimitConfig::per_period(1, Duration::from_secs(3600)).with_key(RateLimitKey::Global)),
        ..ServerConfig::default()
    };
    let router = router(config, "/limited", Answer::TraceId);

    for _ in 0..2 {
        send(&router, get("/limited")).await;
    }

    let spans = spans_of("/limited");
    let statuses: Vec<_> = spans
        .iter()
        .map(|span| span.field(names::HTTP_RESPONSE_STATUS_CODE))
        .collect();
    assert_eq!(statuses, [Some("200"), Some("429")]);
}

#[tokio::test]
async fn a_request_without_a_route_has_a_span_without_a_route() {
    let router = router(ServerConfig::default(), "/known", Answer::TraceId);
    let request = Request::builder()
        .method("PURGE")
        .uri("/unknown")
        .body(Body::empty())
        .expect("a valid request");

    send(&router, request).await;

    let span = span_of("/unknown");
    assert_eq!(span.field(names::HTTP_RESPONSE_STATUS_CODE), Some("404"));
    assert_eq!(span.field(names::HTTP_ROUTE), None);
    assert_eq!(span.field(names::HTTP_REQUEST_METHOD), Some(names::OTHER_METHOD));
    assert_eq!(span.field(names::OTEL_NAME), Some(names::OTHER_METHOD));
}

#[tokio::test]
async fn a_failure_of_the_server_has_its_type_on_the_span() {
    for (path, answer) in [("/panics", Answer::Panics), ("/fails", Answer::Fails)] {
        let router = router(ServerConfig::default(), path, answer);

        let response = send(&router, get(path)).await;

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR, "{path}");
        let span = span_of(path);
        assert_eq!(span.field(names::HTTP_RESPONSE_STATUS_CODE), Some("500"), "{path}");
        assert_eq!(span.field(names::ERROR_TYPE), Some("internal_server_error"), "{path}");
    }
}

#[tokio::test]
async fn only_the_listed_headers_are_on_the_span() {
    let router = router(ServerConfig::default(), "/headers", Answer::TraceId);
    let mut request = get("/headers");
    for (name, value) in [("user-agent", "curl/8"), ("authorization", "Bearer header-secret")] {
        request
            .headers_mut()
            .insert(name, value.parse().expect("a header value"));
    }

    send(&router, request).await;

    let span = span_of("/headers");
    assert_eq!(
        span.field(names::HTTP_REQUEST_HEADERS),
        Some(r#"{"user-agent": "curl/8"}"#)
    );
}

/// `accept` is in the default list, so the span has it when the setting does nothing.
#[tokio::test]
async fn the_list_of_the_fixture_replaces_the_default() {
    let fixtures: Vec<Value> = serde_json::from_str(FIXTURES).expect("valid fixtures");
    let fixture = fixtures
        .iter()
        .find(|fixture| fixture["id"] == "server_recorded_headers_setting")
        .expect("the fixture of the setting");
    let config: ServerConfig = serde_json::from_value(fixture["server_config"].clone()).expect("valid settings");
    let sent = &fixture["http"]["request"];
    let path = sent["path"].as_str().expect("a path");
    let router = router(config, path, Answer::TraceId);
    let mut request = get(path);
    for (name, value) in sent["headers"].as_object().expect("headers") {
        let name: HeaderName = name.parse().expect("a header name");
        let value = value.as_str().and_then(|value| value.parse().ok());
        request.headers_mut().insert(name, value.expect("a header value"));
    }
    assert!(request.headers().contains_key("accept"));

    let response = send(&router, request).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        span_of(path).field(names::HTTP_REQUEST_HEADERS),
        Some(r#"{"user-agent": "spikard-fixture/1.0"}"#)
    );
}

#[tokio::test]
async fn a_request_that_is_dropped_has_a_duration_and_the_status_499() {
    let router = router(ServerConfig::default(), "/dropped", Answer::Hangs);

    // `now_or_never` polls the request once and drops it.
    assert!(send(&router, get("/dropped")).now_or_never().is_none());

    let span = span_of("/dropped");
    assert_eq!(span.field(names::HTTP_RESPONSE_STATUS_CODE), Some("499"));
    assert_eq!(span.field(names::ERROR_TYPE), None);
    let duration = span.field(names::REQUEST_DURATION_MS).expect("a duration");
    assert!(duration.parse::<f64>().is_ok_and(|millis| millis >= 0.0), "{duration}");
}
