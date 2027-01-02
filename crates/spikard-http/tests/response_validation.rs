//! Step 13 checks a response against the response schema of its route, as `ServerConfig::response_validation` says.
//!
//! The tests share one global subscriber, so each finds its own events by a property that only its schema has.

mod common;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::header::{CONTENT_ENCODING, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode};
use common::load_fixture;
use common::problems::parse_problem;
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    ByteStream, EventStream, Handler, HandlerCapabilities, HandlerResult, HttpResponse, JsonRpcConfig,
    JsonRpcMethodInfo, LifecycleHooks, Method, ProblemCode, RequestData, ResponseValidationMode, Route, RouteMetadata,
    SchemaRegistry, ServerConfig, SseEvent, StaticResponse, error_hook, response_hook,
};
use std::fmt::Debug;
use std::future::Future;
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use tower::ServiceExt;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;

const MODES: [ResponseValidationMode; 3] = [
    ResponseValidationMode::Off,
    ResponseValidationMode::Log,
    ResponseValidationMode::Enforce,
];

static MISMATCHES: LazyLock<Mismatches> = LazyLock::new(|| {
    let mismatches = Mismatches::default();
    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(mismatches.clone()))
        .expect("this test binary has no other global subscriber");
    mismatches
});

/// An event that has the field `failures`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Mismatch {
    level: Level,
    code: String,
    failures: String,
    /// Whether the event is in the span of a request
    in_request: bool,
}

/// Keeps every mismatch that the server logs.
#[derive(Clone, Default)]
struct Mismatches(Arc<Mutex<Vec<Mismatch>>>);

impl Mismatches {
    /// The mismatches whose failures name `property`.
    fn about(&self, property: &str) -> Vec<Mismatch> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|mismatch| mismatch.failures.contains(property))
            .cloned()
            .collect()
    }
}

impl<S> Layer<S> for Mismatches
where
    S: Subscriber + for<'span> LookupSpan<'span>,
{
    fn on_event(&self, event: &Event<'_>, context: Context<'_, S>) {
        let mut fields = MismatchFields::default();
        event.record(&mut fields);
        let Some(failures) = fields.failures else {
            return;
        };
        let in_request = context
            .event_scope(event)
            .is_some_and(|mut scope| scope.any(|span| span.name() == "http.server.request"));
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(Mismatch {
            level: *event.metadata().level(),
            code: fields.code,
            failures,
            in_request,
        });
    }
}

#[derive(Default)]
struct MismatchFields {
    code: String,
    failures: Option<String>,
}

impl Visit for MismatchFields {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "code" {
            self.code = value.to_string();
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "failures" {
            self.failures = Some(format!("{value:?}"));
        }
    }
}

/// Answers with what the function returns.
struct Respond<F>(F);

impl<F> Handler for Respond<F>
where
    F: Fn() -> HttpResponse + Send + Sync,
{
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok((self.0)()) })
    }
}

/// Makes the response of a [`Respond`].
type Answer = Arc<dyn Fn() -> HttpResponse + Send + Sync>;

/// A schema of an object that needs the integer `property`.
fn needs(property: &str) -> Value {
    json!({
        "type": "object",
        "properties": {property: {"type": "integer"}},
        "required": [property]
    })
}

fn route(path: &str, response_schema: Option<Value>) -> Route {
    let metadata = RouteMetadata {
        path: path.to_string(),
        handler_name: "answer".to_string(),
        response_schema,
        ..RouteMetadata::default()
    };
    Route::from_metadata(metadata, &SchemaRegistry::new()).expect("the route is valid")
}

fn app(route: Route, handler: impl Handler + 'static, config: ServerConfig) -> Router {
    LazyLock::force(&MISMATCHES);
    let handler: Arc<dyn Handler> = Arc::new(handler);
    build_router_with_handlers_and_config(vec![(route, handler)], config, Vec::new()).expect("the router builds")
}

fn with_mode(response_validation: ResponseValidationMode) -> ServerConfig {
    ServerConfig {
        response_validation,
        ..ServerConfig::default()
    }
}

async fn send(router: Router, request: Request<Body>) -> (StatusCode, HeaderMap, Bytes) {
    let (parts, body) = router
        .oneshot(request)
        .await
        .expect("a router is infallible")
        .into_parts();
    let body = axum::body::to_bytes(body, usize::MAX).await.expect("the body reads");
    (parts.status, parts.headers, body)
}

async fn get(router: Router, path: &str) -> (StatusCode, HeaderMap, Bytes) {
    send(router, Request::get(path).body(Body::empty()).expect("a valid request")).await
}

/// The generated e2e suites cannot change the server for one fixture, so this is where these fixtures run.
#[tokio::test]
async fn the_fixtures_hold() {
    let fixtures = load_fixture("fixtures/response_validation.json").expect("the fixtures");
    let fixtures = fixtures.as_array().expect("a list of fixtures");
    assert_eq!(fixtures.len(), 5, "update the count together with the fixtures");

    for fixture in fixtures {
        let id = fixture["id"].as_str().expect("an ID");
        let handler = &fixture["http"]["handler"];
        let expected = &fixture["http"]["expected_response"];
        let mode = serde_json::from_value(fixture["server_config"]["response_validation"].clone()).expect("a mode");
        let schema = handler["response_schema"].clone();
        assert!(schema.is_object(), "{id}");
        let answer = fixture["behaviour"]["body"].clone();
        let app = app(
            route(handler["route"].as_str().expect("a route"), Some(schema)),
            Respond(move || HttpResponse::json(answer.clone())),
            with_mode(mode),
        );

        let path = fixture["http"]["request"]["path"].as_str().expect("a path");
        let (status, headers, body) = get(app, path).await;

        assert_eq!(expected["status_code"], status.as_u16(), "{id}");
        if let Some(expected) = expected.get("body") {
            let body: Value = serde_json::from_slice(&body).expect("a JSON body");
            assert_eq!(&body, expected, "{id}");
        }
        for (name, expected) in expected["headers"].as_object().into_iter().flatten() {
            let received = headers.get(name).and_then(|value| value.to_str().ok());
            let expected = expected.as_str().filter(|value| *value != "<<absent>>");
            assert_eq!(received, expected, "{id}: {name}");
        }
    }
}

#[tokio::test]
async fn the_log_has_the_location_and_the_client_has_nothing() {
    for (mode, property, level, status) in [
        (ResponseValidationMode::Log, "logged_id", Level::WARN, StatusCode::OK),
        (
            ResponseValidationMode::Enforce,
            "enforced_id",
            Level::ERROR,
            StatusCode::INTERNAL_SERVER_ERROR,
        ),
    ] {
        let app = app(
            route("/", Some(needs(property))),
            Respond(|| HttpResponse::json(json!({"secret": "response-value"}))),
            with_mode(mode),
        );

        let (received, headers, body) = get(app, "/").await;

        assert_eq!(received, status, "{mode:?}");
        if mode == ResponseValidationMode::Enforce {
            let problem = parse_problem(received, &headers, &body).expect("a problem");
            assert_eq!(problem.code, "response_validation_failed");
            let body = String::from_utf8_lossy(&body);
            assert!(!body.contains(property) && !body.contains("response-value"), "{body}");
        }
        assert_eq!(
            MISMATCHES.about(property),
            [Mismatch {
                level,
                code: "response_validation_failed".to_string(),
                failures: format!(r#"["body.{property}: missing"]"#),
                in_request: true,
            }],
            "{mode:?}"
        );
    }
}

#[tokio::test]
async fn a_server_does_not_check_responses_by_default() {
    assert_eq!(ServerConfig::default().response_validation, ResponseValidationMode::Off);
    assert_eq!(
        ServerConfig::development().response_validation,
        ResponseValidationMode::Log
    );
    let app = app(
        route("/", Some(needs("default_id"))),
        Respond(|| HttpResponse::json(json!({}))),
        ServerConfig::default(),
    );

    let (status, _, body) = get(app, "/").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "{}");
    assert!(MISMATCHES.about("default_id").is_empty());
}

#[tokio::test]
async fn bytes_and_text_are_checked_when_they_are_declared_as_json() {
    let cases = [
        ("application/json", r#"{"id":1}"#, StatusCode::OK),
        ("application/json", r#"{"id":"x"}"#, StatusCode::INTERNAL_SERVER_ERROR),
        (
            "Application/JSON; charset=utf-8",
            r#"{"id":"x"}"#,
            StatusCode::INTERNAL_SERVER_ERROR,
        ),
        (
            "application/vnd.api+json",
            r#"{"id":"x"}"#,
            StatusCode::INTERNAL_SERVER_ERROR,
        ),
        ("application/json", r#"{"id":"#, StatusCode::INTERNAL_SERVER_ERROR),
    ];
    for (content_type, body, expected) in cases {
        for as_text in [false, true] {
            let answer = move || {
                let response = if as_text {
                    HttpResponse::text(body)
                } else {
                    HttpResponse::bytes(body)
                };
                response.with_header(CONTENT_TYPE, HeaderValue::from_static(content_type))
            };
            let app = app(
                route("/", Some(needs("id"))),
                Respond(answer),
                with_mode(ResponseValidationMode::Enforce),
            );

            let (status, _, received) = get(app, "/").await;

            assert_eq!(status, expected, "{content_type}: {body}");
            if status == StatusCode::OK {
                assert_eq!(received, body);
            }
        }
    }
}

#[tokio::test]
async fn a_static_response_is_checked() {
    /// Declares a response that takes the place of the handler.
    struct Declares;

    impl Handler for Declares {
        fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async { panic!("the handler must not run") })
        }

        fn capabilities(&self) -> HandlerCapabilities {
            HandlerCapabilities::builder()
                .static_response(StaticResponse {
                    body: Bytes::from_static(b"{}"),
                    content_type: HeaderValue::from_static("application/json"),
                    ..StaticResponse::default()
                })
                .build()
        }
    }

    let app = app(
        route("/", Some(needs("id"))),
        Declares,
        with_mode(ResponseValidationMode::Enforce),
    );

    let (status, headers, body) = get(app, "/").await;

    let problem = parse_problem(status, &headers, &body).expect("a problem");
    assert_eq!(problem.code, "response_validation_failed");
}

/// A stream whose items are all there.
fn byte_stream() -> ByteStream {
    let (sender, stream) = ByteStream::channel(NonZeroUsize::MIN);
    sender.try_send(Bytes::from_static(b"{}")).expect("the stream has room");
    stream
}

fn event_stream() -> EventStream {
    let (sender, stream) = EventStream::channel(NonZeroUsize::MIN);
    sender
        .try_send(SseEvent::new(json!({"event": "sent"})))
        .expect("the stream has room");
    stream
}

/// Responses that the schema does not describe, with the status and the body that the client receives.
fn undescribed_responses() -> Vec<(&'static str, Answer, StatusCode, &'static str)> {
    let json_type = || HeaderValue::from_static("application/json");
    let mut cases: Vec<(&'static str, Answer, StatusCode, &'static str)> = vec![
        (
            "byte stream",
            Arc::new(move || HttpResponse::stream(byte_stream()).with_header(CONTENT_TYPE, json_type())),
            StatusCode::OK,
            "{}",
        ),
        (
            "event stream",
            Arc::new(|| HttpResponse::events(event_stream())),
            StatusCode::OK,
            "data: {\"event\":\"sent\"}\n\n",
        ),
        (
            "text",
            Arc::new(|| HttpResponse::text("hello")),
            StatusCode::OK,
            "hello",
        ),
        (
            "encoded body",
            Arc::new(move || {
                HttpResponse::bytes("encoded")
                    .with_header(CONTENT_TYPE, json_type())
                    .with_header(CONTENT_ENCODING, HeaderValue::from_static("br"))
            }),
            StatusCode::OK,
            "encoded",
        ),
        (
            "no body",
            Arc::new(move || HttpResponse::new(StatusCode::OK).with_header(CONTENT_TYPE, json_type())),
            StatusCode::OK,
            "",
        ),
    ];
    for (name, status, body) in [
        ("client error", StatusCode::NOT_FOUND, "{}"),
        ("redirect", StatusCode::SEE_OTHER, "{}"),
        ("no content", StatusCode::NO_CONTENT, ""),
        ("part of a document", StatusCode::PARTIAL_CONTENT, "{}"),
    ] {
        let answer: Answer = Arc::new(move || HttpResponse::json(json!({})).with_status(status));
        cases.push((name, answer, status, body));
    }
    cases
}

#[tokio::test]
async fn a_response_that_the_schema_does_not_describe_passes_in_every_mode() {
    for (name, answer, status, body) in undescribed_responses() {
        for mode in MODES {
            let answer = Arc::clone(&answer);
            let app = app(
                route("/", Some(needs("undescribed_id"))),
                Respond(move || answer()),
                with_mode(mode),
            );

            let (received, _, received_body) = get(app, "/").await;

            assert_eq!(received, status, "{name}, {mode:?}");
            assert_eq!(received_body, body, "{name}, {mode:?}");
        }
    }
    assert!(MISMATCHES.about("undescribed_id").is_empty());
}

#[tokio::test]
async fn a_route_without_a_response_schema_is_not_checked() {
    for schema in [None, Some(json!({}))] {
        let app = app(
            route("/", schema),
            Respond(|| HttpResponse::json(json!("anything"))),
            with_mode(ResponseValidationMode::Enforce),
        );

        assert_eq!(get(app, "/").await.0, StatusCode::OK);
    }
}

#[tokio::test]
async fn a_mismatch_runs_the_error_hooks_and_not_the_response_hooks() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let on_response = {
        let calls = Arc::clone(&calls);
        response_hook("mark", move |response: HttpResponse| {
            calls.lock().expect("the calls").push("on_response".to_string());
            async move { Ok(response) }
        })
    };
    let on_error = {
        let calls = Arc::clone(&calls);
        error_hook("report", move |code: ProblemCode, response: HttpResponse| {
            calls.lock().expect("the calls").push(code.as_str().to_string());
            async move { Ok(response) }
        })
    };
    let hooks = Arc::new(
        LifecycleHooks::builder()
            .on_response(on_response)
            .on_error(on_error)
            .build(),
    );

    for (mode, expected) in [
        (ResponseValidationMode::Log, "on_response"),
        (ResponseValidationMode::Enforce, "response_validation_failed"),
    ] {
        let config = ServerConfig {
            lifecycle_hooks: Some(Arc::clone(&hooks)),
            ..with_mode(mode)
        };
        let app = app(
            route("/", Some(needs("id"))),
            Respond(|| HttpResponse::json(json!({}))),
            config,
        );

        get(app, "/").await;

        let calls = std::mem::take(&mut *calls.lock().expect("the calls"));
        assert_eq!(calls, [expected], "{mode:?}");
    }
}

#[tokio::test]
async fn the_answer_to_a_json_rpc_call_is_checked() {
    for (mode, expected) in [
        (
            ResponseValidationMode::Off,
            json!({"jsonrpc": "2.0", "result": {}, "id": 1}),
        ),
        (
            ResponseValidationMode::Enforce,
            json!({
                "jsonrpc": "2.0",
                "error": {
                    "code": -32603,
                    "message": "Internal error",
                    "data": {
                        "type": "https://goldziher.github.io/spikard/errors/response-validation-failed",
                        "title": "Response Validation Failed",
                        "status": 500,
                        "detail": "The response does not match its schema",
                        "code": "response_validation_failed"
                    }
                },
                "id": 1
            }),
        ),
    ] {
        let route = Route {
            method: Method::Post,
            jsonrpc_method: Some(JsonRpcMethodInfo {
                method_name: "answer".to_string(),
                description: None,
                params_schema: None,
                result_schema: None,
                deprecated: false,
                tags: Vec::new(),
            }),
            ..route("/answer", Some(needs("id")))
        };
        let config = ServerConfig {
            jsonrpc: Some(JsonRpcConfig::default()),
            ..with_mode(mode)
        };
        let app = app(route, Respond(|| HttpResponse::json(json!({}))), config);
        let request = Request::post("/rpc")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"jsonrpc":"2.0","method":"answer","id":1}"#))
            .expect("a valid request");

        let (status, _, body) = send(app, request).await;

        assert_eq!(status, StatusCode::OK, "{mode:?}");
        let answer: Value = serde_json::from_slice(&body).expect("a JSON-RPC response");
        assert_eq!(answer, expected, "{mode:?}");
    }
}
