//! The request span explains a failure that the client gets no details of, and nothing that is recorded has a credential.
//!
//! The tests share one global subscriber, so each request has a path of its own.

#[path = "common/problems.rs"]
mod problems;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::header::{AUTHORIZATION, COOKIE, PROXY_AUTHORIZATION, USER_AGENT};
use axum::http::{Request, StatusCode};
use spikard_core::HostException;
use spikard_http::__private::RouterBuilder;
use spikard_http::telemetry::names;
use spikard_http::{
    ApiKeyConfig, Error, Handler, HandlerResult, HttpResponse, JwtConfig, RequestData, Route, RouteMetadata,
    ServerConfig,
};
use std::collections::BTreeMap;
use std::fmt::Debug;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use tower::ServiceExt;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;

const JWT_SECRET: &str = "a-test-secret-that-has-32-bytes!";

/// The start of every value that nothing may record.
const SENTINEL: &str = "sentinel-";
const API_KEY: &str = "sentinel-api-key";

/// A span or an event with its fields, also those that were recorded later. The message is the field `message`.
#[derive(Clone, Debug)]
struct Entry {
    name: &'static str,
    fields: BTreeMap<String, String>,
}

impl Entry {
    const fn new(name: &'static str) -> Self {
        Self {
            name,
            fields: BTreeMap::new(),
        }
    }

    fn field(&self, name: names::FieldName) -> Option<&str> {
        self.fields.get(name.name).map(String::as_str)
    }

    fn contains(&self, text: &str) -> bool {
        self.fields.values().any(|value| value.contains(text))
    }
}

impl Visit for Entry {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.fields.insert(field.name().to_string(), value.to_string());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.fields.insert(field.name().to_string(), format!("{value:?}"));
    }
}

/// The position of a span in [`Recorder`]
#[derive(Clone, Copy)]
struct Position(usize);

/// Keeps every span and event, of every level and target.
#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Vec<Entry>>>);

impl Recorder {
    fn entries(&self) -> Vec<Entry> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn push(&self, entry: Entry) -> Position {
        let mut entries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        entries.push(entry);
        Position(entries.len() - 1)
    }
}

impl<S> Layer<S> for Recorder
where
    S: Subscriber + for<'span> LookupSpan<'span>,
{
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let mut entry = Entry::new(attributes.metadata().name());
        attributes.record(&mut entry);
        let position = self.push(entry);
        let span = context.span(id).expect("a new span is in the registry");
        span.extensions_mut().insert(position);
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, context: Context<'_, S>) {
        let span = context.span(id).expect("an open span is in the registry");
        let position = span.extensions().get::<Position>().copied();
        if let Some(Position(position)) = position {
            values.record(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner)[position]);
        }
    }

    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut entry = Entry::new(event.metadata().name());
        event.record(&mut entry);
        self.push(entry);
    }
}

static RECORDER: LazyLock<Recorder> = LazyLock::new(|| {
    let recorder = Recorder::default();
    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(recorder.clone()))
        .expect("this test binary has no other global subscriber");
    recorder
});

/// The only request span for `path`.
fn span_of(path: &str) -> Entry {
    let mut spans = RECORDER.entries();
    spans.retain(|entry| entry.name == names::REQUEST_SPAN.name && entry.field(names::URL_PATH) == Some(path));
    assert_eq!(spans.len(), 1, "{path}: {spans:?}");
    spans.remove(0)
}

/// What the handler of a route does.
#[derive(Clone, Copy)]
enum Answer {
    Succeeds,
    Hangs,
    Fails(&'static str),
    Panics(&'static str),
    Raises {
        type_name: &'static str,
        message: &'static str,
    },
}

impl Handler for Answer {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            match *self {
                Self::Succeeds => Ok(HttpResponse::text("ok")),
                Self::Hangs => std::future::pending().await,
                Self::Fails(message) => Err(Error::internal(message)),
                Self::Panics(message) => panic!("{message}"),
                Self::Raises { type_name, message } => Err(Error::internal(HostException {
                    type_name: type_name.to_string(),
                    message: message.to_string(),
                })),
            }
        })
    }
}

fn router(config: ServerConfig, path: &str, answer: Answer) -> Router {
    LazyLock::force(&RECORDER);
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

/// The status and the text of the response.
async fn send(router: Router, request: Request<Body>) -> (StatusCode, String) {
    let response = problems::checked(router)
        .oneshot(request)
        .await
        .expect("the router cannot fail");
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body reads");
    (status, String::from_utf8(body.to_vec()).expect("a text body"))
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).expect("a valid request")
}

#[tokio::test]
async fn failure_detail_is_on_the_span_not_in_the_body() {
    for (path, answer, text, detail) in [
        (
            "/fails",
            Answer::Fails("cannot open orders.db"),
            "orders.db",
            "the handler failed: cannot open orders.db",
        ),
        (
            "/panics",
            Answer::Panics("index 7 of prices"),
            "prices",
            "a task panicked: index 7 of prices",
        ),
    ] {
        let (status, body) = send(router(ServerConfig::default(), path, answer), get(path)).await;

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{path}");
        assert!(!body.contains(text), "{body}");
        let span = span_of(path);
        assert_eq!(span.field(names::PROBLEM_CODE), Some("internal_server_error"), "{path}");
        assert_eq!(span.field(names::ERROR_DETAIL), Some(detail), "{path}");
        assert_eq!(span.field(names::EXCEPTION_TYPE), None, "{path}");
    }
}

#[tokio::test]
async fn the_type_of_a_host_exception_is_on_the_span_and_in_the_log() {
    let answer = Answer::Raises {
        type_name: "OperationalError",
        message: "no such table: orders",
    };

    let (status, body) = send(router(ServerConfig::default(), "/raises", answer), get("/raises")).await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!body.contains("OperationalError"), "{body}");
    assert!(!body.contains("no such table"), "{body}");
    let span = span_of("/raises");
    assert_eq!(span.field(names::EXCEPTION_TYPE), Some("OperationalError"));
    assert_eq!(span.field(names::ERROR_TYPE), Some("OperationalError"));
    assert_eq!(
        span.field(names::ERROR_DETAIL),
        Some("the handler failed: OperationalError: no such table: orders")
    );

    let mut events = RECORDER.entries();
    events.retain(|entry| {
        entry
            .fields
            .get("message")
            .is_some_and(|message| message == "request failed")
    });
    events.retain(|entry| entry.contains("no such table"));
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].field(names::EXCEPTION_TYPE), Some("OperationalError"));
}

#[tokio::test(start_paused = true)]
async fn a_refused_request_has_its_code_on_the_span() {
    let limited = ServerConfig {
        response_headers_timeout_ms: Some(50),
        ..ServerConfig::default()
    };
    let locked = ServerConfig {
        jwt_auth: Some(JwtConfig::from_secret(JWT_SECRET)),
        ..ServerConfig::default()
    };
    for (path, config, expected, code, detail) in [
        ("/slow", limited, StatusCode::REQUEST_TIMEOUT, "request_timeout", None),
        (
            "/locked",
            locked,
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            Some("authentication failed: the request has no readable Authorization header"),
        ),
    ] {
        let (status, _) = send(router(config, path, Answer::Hangs), get(path)).await;

        assert_eq!(status, expected, "{path}");
        let span = span_of(path);
        assert_eq!(span.field(names::PROBLEM_CODE), Some(code), "{path}");
        assert_eq!(span.field(names::ERROR_DETAIL), detail, "{path}");
        assert_eq!(span.field(names::ERROR_TYPE), None, "{path}");
    }
}

#[tokio::test]
async fn an_answered_request_has_no_failure_on_the_span() {
    let (status, _) = send(
        router(ServerConfig::default(), "/succeeds", Answer::Succeeds),
        get("/succeeds"),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let span = span_of("/succeeds");
    for name in [
        names::PROBLEM_CODE,
        names::ERROR_DETAIL,
        names::EXCEPTION_TYPE,
        names::ERROR_TYPE,
    ] {
        assert_eq!(span.field(name), None, "{}", name.name);
    }
}

/// The user agent, which the default allowlist has, shows that the header did reach the span.
#[tokio::test]
async fn credentials_are_never_recorded_and_the_user_agent_is() {
    let open = ServerConfig::default;
    let api_key = |key: &str| ServerConfig {
        api_key_auth: Some(ApiKeyConfig::from_keys([key]).with_query_parameter("token")),
        ..ServerConfig::default()
    };
    let jwt = ServerConfig {
        jwt_auth: Some(JwtConfig::from_secret(JWT_SECRET)),
        ..ServerConfig::default()
    };
    let fails = Answer::Fails("the handler fails on purpose");
    for (path, config, answer, expected) in [
        ("/secret/open", open(), Answer::Succeeds, StatusCode::OK),
        ("/secret/failed", open(), fails, StatusCode::INTERNAL_SERVER_ERROR),
        ("/secret/key", api_key(API_KEY), Answer::Succeeds, StatusCode::OK),
        (
            "/secret/wrong-key",
            api_key("another-key"),
            Answer::Succeeds,
            StatusCode::UNAUTHORIZED,
        ),
        ("/secret/jwt", jwt, Answer::Succeeds, StatusCode::UNAUTHORIZED),
    ] {
        let request = Request::get(format!("{path}?token={SENTINEL}query"))
            .header(USER_AGENT, "curl/8")
            .header(AUTHORIZATION, format!("Bearer {SENTINEL}bearer"))
            .header(PROXY_AUTHORIZATION, format!("Basic {SENTINEL}proxy"))
            .header(COOKIE, format!("session={SENTINEL}cookie"))
            .header("x-api-key", API_KEY)
            .body(Body::empty())
            .expect("a valid request");

        let (status, _) = send(router(config, path, answer), request).await;

        assert_eq!(status, expected, "{path}");
        assert_eq!(
            span_of(path).field(names::HTTP_REQUEST_HEADERS),
            Some(r#"{"user-agent": "curl/8"}"#),
            "{path}"
        );
    }

    let mut leaks = RECORDER.entries();
    leaks.retain(|entry| entry.contains(SENTINEL));
    assert!(leaks.is_empty(), "{leaks:?}");
}
