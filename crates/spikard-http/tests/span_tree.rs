//! The spans below the span of a request: which there are, what their parents are, and what they record.
//!
//! The tests share one global subscriber, so each request has a path of its own.

#[path = "common/problems.rs"]
mod problems;

#[path = "common/websocket.rs"]
mod websocket;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spikard_core::di::{DependencyContainer, ValueDependency};
use spikard_http::__private::RouterBuilder;
use spikard_http::telemetry::names;
use spikard_http::{
    ApiKeyConfig, Error, EventStream, Handler, HandlerResult, HookOutcome, HttpResponse, JsonRpcConfig,
    JsonRpcMethodInfo, LifecycleHooks, Method, RequestData, Route, RouteMetadata, SchemaValidator, ServerConfig,
    SseContext, SseEvent, SseEventProducer, SseRoute, WebSocketRoute, error_hook, request_hook, response_hook,
};
use std::collections::BTreeMap;
use std::fmt::Debug;
use std::future::{Future, pending};
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;
use tower::ServiceExt;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Span, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;

/// A span of the server.
#[derive(Clone, Debug)]
struct Node {
    name: &'static str,
    /// The position of the parent in [`Spans`]
    parent: Option<usize>,
    /// Every field of the span, also one without a value
    declared: Vec<&'static str>,
    values: BTreeMap<&'static str, String>,
    is_closed: bool,
}

impl Node {
    fn field(&self, name: names::FieldName) -> Option<&str> {
        self.values.get(name.name).map(String::as_str)
    }
}

impl Visit for Node {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.values.insert(field.name(), value.to_string());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.values.insert(field.name(), format!("{value:?}"));
    }
}

/// The position of a span in [`Spans`]
#[derive(Clone, Copy)]
struct Position(usize);

#[derive(Clone, Default)]
struct Spans(Arc<Mutex<Vec<Node>>>);

impl Spans {
    fn change(&self, position: Option<Position>, change: impl FnOnce(&mut Node)) {
        if let Some(Position(position)) = position {
            change(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner)[position]);
        }
    }
}

impl<S> Layer<S> for Spans
where
    S: Subscriber + for<'span> LookupSpan<'span>,
{
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let metadata = attributes.metadata();
        if !metadata.target().starts_with("spikard") {
            return;
        }
        let span = context.span(id).expect("a new span is in the registry");
        let parent = span
            .parent()
            .and_then(|parent| parent.extensions().get::<Position>().copied());
        let mut node = Node {
            name: metadata.name(),
            parent: parent.map(|Position(position)| position),
            declared: metadata.fields().iter().map(|field| field.name()).collect(),
            values: BTreeMap::new(),
            is_closed: false,
        };
        attributes.record(&mut node);
        let mut spans = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        span.extensions_mut().insert(Position(spans.len()));
        spans.push(node);
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, context: Context<'_, S>) {
        let span = context.span(id).expect("an open span is in the registry");
        let position = span.extensions().get::<Position>().copied();
        self.change(position, |node| values.record(node));
    }

    fn on_close(&self, id: Id, context: Context<'_, S>) {
        let span = context.span(&id).expect("a closing span is in the registry");
        let position = span.extensions().get::<Position>().copied();
        self.change(position, |node| node.is_closed = true);
    }
}

static SPANS: LazyLock<Spans> = LazyLock::new(|| {
    let spans = Spans::default();
    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(spans.clone()))
        .expect("this test binary has no other global subscriber");
    spans
});

fn nodes() -> Vec<Node> {
    SPANS.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// The position of the only request for `path`.
fn request_of(nodes: &[Node], path: &str) -> usize {
    let mut requests = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.name == names::REQUEST_SPAN.name && node.field(names::URL_PATH) == Some(path));
    let (position, _) = requests.next().expect("the request has a span");
    assert!(requests.next().is_none(), "{path} has more than one request");
    position
}

/// The spans below the request for `path`, one line each, in the order in which they were opened. A line has the name of the
/// span and its fields; one without a value has only its name.
fn tree(path: &str) -> String {
    fn write_children(nodes: &[Node], parent: usize, indent: usize, lines: &mut Vec<String>) {
        for (position, node) in nodes.iter().enumerate().filter(|(_, node)| node.parent == Some(parent)) {
            let mut line = format!("{:indent$}{}", "", node.name);
            for &field in &node.declared {
                line.push(' ');
                line.push_str(field);
                if let Some(value) = node.values.get(field) {
                    line.push('=');
                    line.push_str(value);
                }
            }
            lines.push(line);
            write_children(nodes, position, indent + 2, lines);
        }
    }

    let nodes = nodes();
    let mut lines = Vec::new();
    write_children(&nodes, request_of(&nodes, path), 0, &mut lines);
    lines.join("\n")
}

/// The only span below the request for `path`.
fn only_child(path: &str) -> Node {
    let nodes = nodes();
    let request = request_of(&nodes, path);
    let mut children = nodes.iter().filter(|node| node.parent == Some(request));
    let child = children.next().expect("the request has a child");
    assert!(children.next().is_none(), "{path} has more than one child");
    child.clone()
}

/// Wait until the only span below the request for `path` is closed.
async fn closed_child(path: &str) -> Node {
    let closed = async {
        loop {
            let child = only_child(path);
            if child.is_closed {
                return child;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    websocket::within(closed).await
}

/// Answers with the name of the span that it runs in.
struct NameSpan;

impl Handler for NameSpan {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async {
            tokio::task::yield_now().await;
            let name = Span::current().metadata().map_or("none", tracing::Metadata::name);
            Ok(HttpResponse::text(name))
        })
    }
}

struct Fails;

impl Handler for Fails {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Err(Error::internal("the handler fails on purpose")) })
    }
}

/// Answers with two events.
struct TwoEvents;

impl Handler for TwoEvents {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async {
            let (sender, events) = EventStream::channel(NonZeroUsize::new(2).expect("not zero"));
            for number in 1..=2 {
                sender.try_send(SseEvent::new(json!(number))).map_err(Error::internal)?;
            }
            Ok(HttpResponse::events(events))
        })
    }
}

/// Sends some events, and then waits for ever or ends.
struct Numbers {
    left: u32,
    ends: bool,
}

impl SseEventProducer for Numbers {
    async fn next_event(&mut self) -> Option<SseEvent> {
        if let Some(left) = self.left.checked_sub(1) {
            self.left = left;
            return Some(SseEvent::new(json!(left)));
        }
        if self.ends { None } else { pending().await }
    }
}

fn router(config: ServerConfig, add: impl FnOnce(&mut RouterBuilder)) -> Router {
    LazyLock::force(&SPANS);
    let mut builder = RouterBuilder::new(config);
    add(&mut builder);
    builder.build().expect("valid settings").into_router()
}

fn handler_router(config: ServerConfig, route: Route, handler: impl Handler + 'static) -> Router {
    router(config, |builder| {
        builder
            .route(route, RouteMetadata::default(), Arc::new(handler))
            .expect("a valid path");
    })
}

async fn send(router: Router, request: Request<Body>) -> Response {
    problems::checked(router)
        .oneshot(request)
        .await
        .expect("the router cannot fail")
}

fn get(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).expect("a valid request")
}

fn post(path: &str, body: &Value) -> Request<Body> {
    Request::post(path)
        .header("content-type", "application/json")
        .header("x-api-key", "valid-key")
        .body(Body::from(body.to_string()))
        .expect("a valid request")
}

async fn text_of(response: Response) -> String {
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body reads");
    String::from_utf8(body.to_vec()).expect("a text body")
}

/// A route whose body needs the property `name`.
fn named(path: &str) -> Route {
    let schema = json!({"type": "object", "required": ["name"]});
    Route {
        method: Method::Post,
        path: path.to_string(),
        handler_name: "create_order".to_string(),
        request_validator: Some(Arc::new(SchemaValidator::new(schema).expect("a valid schema"))),
        ..Route::default()
    }
}

#[tokio::test]
async fn full_request() {
    let mut container = DependencyContainer::new();
    container
        .register(
            "database".to_string(),
            Arc::new(ValueDependency::new("database", "memory".to_string())),
        )
        .expect("a new key");
    let hooks = LifecycleHooks::builder()
        .pre_validation(request_hook("first", |request| async {
            Ok(HookOutcome::Continue(request))
        }))
        .pre_handler(request_hook("second", |request| async {
            Ok(HookOutcome::Continue(request))
        }))
        .pre_handler(request_hook("third", |request| async {
            Ok(HookOutcome::Continue(request))
        }))
        .on_response(response_hook("fourth", |response| async { Ok(response) }))
        .build();
    let config = ServerConfig {
        lifecycle_hooks: Some(Arc::new(hooks)),
        di_container: Some(Arc::new(container)),
        ..ServerConfig::default()
    };
    let route = Route {
        handler_dependencies: vec!["database".to_string()],
        api_key_auth: Some(ApiKeyConfig::from_keys(["valid-key"])),
        ..named("/full")
    };

    let response = send(
        handler_router(config, route, NameSpan),
        post("/full", &json!({"name": "Ada"})),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(text_of(response).await, names::HANDLER_SPAN.name);
    assert_eq!(
        tree("/full"),
        "\
spikard.auth spikard.auth.scheme=api_key
spikard.hook spikard.hook.phase=pre_validation
spikard.validation spikard.validation.error_count=0
spikard.hook spikard.hook.phase=pre_handler
spikard.dependencies spikard.dependencies.count=1
spikard.handler code.function.name=create_order
spikard.hook spikard.hook.phase=on_response"
    );
}

#[tokio::test]
async fn a_request_that_uses_no_step_has_only_the_span_of_its_handler() {
    let route = Route {
        path: "/plain".to_string(),
        ..Route::default()
    };

    send(handler_router(ServerConfig::default(), route, NameSpan), get("/plain")).await;

    assert_eq!(tree("/plain"), "spikard.handler code.function.name");
}

#[tokio::test]
async fn a_refused_body_has_the_number_of_its_failures() {
    let router = handler_router(ServerConfig::default(), named("/refused"), NameSpan);

    let response = send(router, post("/refused", &json!({}))).await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(tree("/refused"), "spikard.validation spikard.validation.error_count=1");
}

#[tokio::test]
async fn the_hooks_around_the_route_have_a_span_for_each_phase() {
    let hooks = LifecycleHooks::builder()
        .on_request(request_hook("first", |request| async {
            Ok(HookOutcome::Continue(request))
        }))
        .on_error(error_hook("last", |_code, response| async { Ok(response) }))
        .build();
    let config = ServerConfig {
        lifecycle_hooks: Some(Arc::new(hooks)),
        ..ServerConfig::default()
    };
    let route = Route {
        path: "/outer-hooks".to_string(),
        ..Route::default()
    };

    let response = send(handler_router(config, route, Fails), get("/outer-hooks")).await;

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        tree("/outer-hooks"),
        "\
spikard.hook spikard.hook.phase=on_request
spikard.handler code.function.name
spikard.hook spikard.hook.phase=on_error"
    );
}

#[tokio::test]
async fn each_json_rpc_call_has_a_span_around_its_steps() {
    let route = Route {
        method: Method::Post,
        path: "/count".to_string(),
        handler_name: "count_orders".to_string(),
        jsonrpc_method: Some(JsonRpcMethodInfo {
            method_name: "count".to_string(),
            description: None,
            params_schema: None,
            result_schema: None,
            deprecated: false,
            tags: Vec::new(),
        }),
        ..Route::default()
    };
    let config = ServerConfig {
        jsonrpc: Some(JsonRpcConfig {
            enable_batch: true,
            ..JsonRpcConfig::default()
        }),
        ..ServerConfig::default()
    };
    let calls = json!([
        {"jsonrpc": "2.0", "method": "count", "id": 1},
        {"jsonrpc": "2.0", "method": "name-of-the-client", "id": 2},
    ]);

    let response = send(handler_router(config, route, NameSpan), post("/rpc", &calls)).await;

    assert_eq!(response.status(), StatusCode::OK);
    let mut spans: Vec<_> = tree("/rpc").lines().map(str::to_string).collect();
    spans.sort();
    assert_eq!(
        spans,
        [
            "  spikard.handler code.function.name=count_orders",
            "spikard.jsonrpc.call rpc.system=jsonrpc rpc.method=_OTHER rpc.jsonrpc.error_code=-32601",
            "spikard.jsonrpc.call rpc.system=jsonrpc rpc.method=count rpc.jsonrpc.error_code",
        ]
    );
}

#[tokio::test]
async fn an_event_stream_has_one_span_until_the_client_is_gone() {
    let router = router(ServerConfig::default(), |builder| {
        builder.sse(SseRoute::new("/events", |_: SseContext| async {
            Ok(Numbers { left: 1, ends: false })
        }));
    });

    let mut body = send(router, get("/events")).await.into_body();
    body.frame().await.expect("an event").expect("the body reads");

    let open = only_child("/events");
    assert_eq!(open.name, names::SSE_CONNECTION_SPAN.name);
    assert!(!open.is_closed);
    drop(body);
    let closed = closed_child("/events").await;
    assert!(closed.field(names::CONNECTION_ID).is_some());
    assert_eq!(closed.field(names::CONNECTION_EVENTS), Some("1"));
    assert_eq!(closed.field(names::CONNECTION_END), Some("dropped"));
}

#[tokio::test]
async fn an_event_stream_that_ends_is_completed() {
    let router = router(ServerConfig::default(), |builder| {
        builder.sse(SseRoute::new("/countdown", |_: SseContext| async {
            Ok(Numbers { left: 3, ends: true })
        }));
    });

    text_of(send(router, get("/countdown")).await).await;

    let closed = closed_child("/countdown").await;
    assert_eq!(closed.field(names::CONNECTION_EVENTS), Some("3"));
    assert_eq!(closed.field(names::CONNECTION_END), Some("completed"));
}

#[tokio::test]
async fn the_events_of_an_ordinary_handler_have_the_span_of_a_connection() {
    let route = Route {
        path: "/handler-events".to_string(),
        ..Route::default()
    };
    let router = handler_router(ServerConfig::default(), route, TwoEvents);

    text_of(send(router, get("/handler-events")).await).await;

    let nodes = nodes();
    let request = request_of(&nodes, "/handler-events");
    let connections: Vec<_> = nodes
        .iter()
        .filter(|node| node.parent == Some(request) && node.name == names::SSE_CONNECTION_SPAN.name)
        .collect();
    assert_eq!(connections.len(), 1, "{connections:?}");
    assert!(connections[0].is_closed);
    assert_eq!(connections[0].field(names::CONNECTION_EVENTS), Some("2"));
    assert_eq!(connections[0].field(names::CONNECTION_END), Some("completed"));
}

#[tokio::test]
async fn a_websocket_connection_has_one_span_until_it_closes() {
    LazyLock::force(&SPANS);
    let (factory, _closed) = websocket::reported(|| websocket::Echo);
    let server = websocket::server(ServerConfig::default(), WebSocketRoute::new("/socket", factory));
    let mut socket = websocket::connect(&server, "/socket").await;
    socket.send_text("hello").await;
    assert_eq!(websocket::within(socket.receive_text()).await, "hello");

    let open = only_child("/socket");
    assert_eq!(open.name, names::WEBSOCKET_CONNECTION_SPAN.name);
    assert!(!open.is_closed);
    socket.close().await;

    let closed = closed_child("/socket").await;
    assert!(closed.field(names::CONNECTION_ID).is_some());
    assert_eq!(closed.field(names::MESSAGES_RECEIVED), Some("1"));
    assert_eq!(closed.field(names::MESSAGES_SENT), Some("1"));
    assert_eq!(closed.field(names::CONNECTION_END), Some("client"));
}

#[cfg(feature = "unstable-grpc")]
mod grpc {
    use super::*;
    use spikard_http::grpc::{
        GrpcConfig, GrpcHandler, GrpcHandlerResult, GrpcRequestData, GrpcResponseData, GrpcService, RpcMode,
    };

    /// Sends the message back.
    struct Say;

    impl GrpcHandler for Say {
        fn call(&self, request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send + '_>> {
            Box::pin(async move {
                Ok(GrpcResponseData {
                    payload: request.payload,
                    metadata: tonic::metadata::MetadataMap::new(),
                })
            })
        }

        fn service_name(&self) -> &'static str {
            "test.Echo"
        }
    }

    async fn call(path: &str) {
        let service = GrpcService::new("test.Echo")
            .and_then(|service| service.method("Say", RpcMode::Unary, Arc::new(Say)))
            .expect("valid names");
        let router = router(ServerConfig::default(), |builder| {
            builder.grpc(service, GrpcConfig::default());
        });
        // An uncompressed message of two bytes.
        let request = Request::post(path)
            .header("content-type", "application/grpc")
            .body(Body::from(&b"\0\0\0\0\x02hi"[..]))
            .expect("a valid request");
        send(router, request)
            .await
            .into_body()
            .collect()
            .await
            .expect("the body reads");
    }

    #[tokio::test]
    async fn a_call_has_a_span_with_its_status() {
        call("/test.Echo/Say").await;
        call("/test.Echo/NameOfTheClient").await;

        assert_eq!(
            tree("/test.Echo/Say"),
            "spikard.grpc.call rpc.system=grpc rpc.service=test.Echo rpc.method=Say rpc.grpc.status_code=0"
        );
        assert_eq!(
            tree("/test.Echo/NameOfTheClient"),
            "spikard.grpc.call rpc.system=grpc rpc.service rpc.method=_OTHER rpc.grpc.status_code=12"
        );
    }
}
