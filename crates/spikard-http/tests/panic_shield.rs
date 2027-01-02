//! A panic becomes a 500 problem or ends one stream connection, and the server goes on.
//!
//! The tests share one global subscriber, so each panic has a text of its own.

#[path = "common/problems.rs"]
mod problems;
#[path = "common/raw_http.rs"]
#[allow(dead_code, reason = "no test here repeats a request")]
mod raw_http;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::header::CONTENT_TYPE;
use axum::http::{Request, StatusCode};
use axum_test::{TestServer, TestServerConfig, Transport, WsMessage};
use raw_http::{Connection, serve};
use serde_json::{Value, json};
use spikard_core::di::{Dependency, DependencyContainer, DependencyError, ResolvedDependencies};
use spikard_core::router::JsonRpcMethodInfo;
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    CloseReason, Error, Handler, HandlerResult, HookOutcome, HttpResponse, JsonRpcConfig, LifecycleHooks, Method,
    RequestData, Route, RouteMetadata, ServerConfig, SseContext, SseEvent, SseEventProducer, SseRoute,
    WebSocketContext, WebSocketHandler, WebSocketPayload, WebSocketRoute, WebSocketSender, request_hook,
};
use std::any::Any;
use std::future::Future;
use std::io::{self, Write};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;
use tower::ServiceExt;
use tungstenite::protocol::frame::coding::CloseCode;

const IN_HANDLER: &str = "secret text of the handler";
const IN_HOOK: &str = "secret text of the hook";
const IN_FACTORY: &str = "secret text of the factory";
const IN_RPC_METHOD: &str = "secret text of the method";
const IN_WEBSOCKET: &str = "secret text of the socket";
const IN_PRODUCER: &str = "secret text of the producer";

/// The log of this process as text, one line for each event with the spans around it.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

static LOG: LazyLock<Log> = LazyLock::new(|| {
    let log = Log::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();
    log
});

/// The lines of the log that have `text`.
fn logged(text: &str) -> Vec<String> {
    let log = LOG.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
    String::from_utf8_lossy(&log)
        .lines()
        .filter(|line| line.contains(text))
        .map(ToString::to_string)
        .collect()
}

struct PanickingHandler(&'static str);

impl Handler for PanickingHandler {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { panic!("{}", self.0) })
    }
}

struct OkHandler;

impl Handler for OkHandler {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(HttpResponse::text("ok")) })
    }
}

struct PanickingDependency;

impl Dependency for PanickingDependency {
    fn resolve(
        &self,
        _request: &RequestData,
        _resolved: &ResolvedDependencies,
    ) -> Pin<Box<dyn Future<Output = Result<Arc<dyn Any + Send + Sync>, DependencyError>> + Send + '_>> {
        Box::pin(async move { panic!("{IN_FACTORY}") })
    }

    fn key(&self) -> &'static str {
        "broken"
    }

    fn depends_on(&self) -> Vec<String> {
        Vec::new()
    }
}

fn add_route(builder: &mut RouterBuilder, route: Route, handler: impl Handler + 'static) {
    let metadata = RouteMetadata {
        method: route.method.to_string(),
        path: route.path.clone(),
        handler_name: route.handler_name.clone(),
        ..RouteMetadata::default()
    };
    builder.route(route, metadata, Arc::new(handler)).expect("valid route");
}

fn get_route(path: &str) -> Route {
    Route {
        path: path.to_string(),
        handler_name: path.to_string(),
        ..Route::default()
    }
}

/// A server where each path but `/ok` panics in another place.
fn router() -> Router {
    LazyLock::force(&LOG);
    let mut hooks = LifecycleHooks::new();
    hooks.add_on_request(request_hook("panics", |request| async move {
        assert_ne!(request.path(), "/hook", "{IN_HOOK}");
        Ok(HookOutcome::Continue(request))
    }));
    let mut container = DependencyContainer::new();
    container
        .register("broken".to_string(), Arc::new(PanickingDependency))
        .expect("a new key");

    let mut builder = RouterBuilder::new(ServerConfig {
        enable_request_id: true,
        lifecycle_hooks: Some(Arc::new(hooks)),
        di_container: Some(Arc::new(container)),
        jsonrpc: Some(JsonRpcConfig::default()),
        ..ServerConfig::default()
    });
    add_route(&mut builder, get_route("/ok"), OkHandler);
    add_route(&mut builder, get_route("/hook"), OkHandler);
    add_route(&mut builder, get_route("/handler"), PanickingHandler(IN_HANDLER));
    let injected = Route {
        handler_dependencies: vec!["broken".to_string()],
        ..get_route("/dependency")
    };
    add_route(&mut builder, injected, OkHandler);
    let method = Route {
        method: Method::Post,
        jsonrpc_method: Some(JsonRpcMethodInfo {
            method_name: "fail".to_string(),
            description: None,
            params_schema: None,
            result_schema: None,
            deprecated: false,
            tags: Vec::new(),
        }),
        ..get_route("/method")
    };
    add_route(&mut builder, method, PanickingHandler(IN_RPC_METHOD));
    builder.build().expect("valid routes").into_router()
}

fn get(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).expect("request")
}

#[tokio::test]
async fn a_panic_in_any_step_is_a_500_problem_and_the_server_goes_on() {
    let router = router();
    let requests = [
        (get("/hook"), IN_HOOK),
        (get("/dependency"), IN_FACTORY),
        (get("/handler"), IN_HANDLER),
    ];

    for (request, text) in requests {
        let response = router.clone().oneshot(request).await.expect("response");

        let (parts, body) = response.into_parts();
        let body = to_bytes(body, usize::MAX).await.expect("body");
        assert_eq!(parts.status, StatusCode::INTERNAL_SERVER_ERROR, "{text}");
        let problem = problems::parse_problem(parts.status, &parts.headers, &body).expect(text);
        assert_eq!(problem.code, "internal_server_error", "{text}");
        assert!(!String::from_utf8_lossy(&body).contains(text), "{text}");

        let id = parts.headers["x-request-id"].to_str().expect("ASCII");
        let lines = logged(text);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains(&format!("http.request.id=\"{id}\"")), "{}", lines[0]);

        let next = router.clone().oneshot(get("/ok")).await.expect("response");
        assert_eq!(next.status(), StatusCode::OK, "after {text}");
    }
}

#[tokio::test]
async fn a_panic_in_a_json_rpc_method_ends_its_call_only() {
    let call = |method: &str, id: u32| json!({"jsonrpc": "2.0", "method": method, "id": id});
    let request = Request::post("/rpc")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(json!([call("fail", 1), call("unknown", 2)]).to_string()))
        .expect("request");

    let response = router().oneshot(request).await.expect("response");

    let (parts, body) = response.into_parts();
    let body = to_bytes(body, usize::MAX).await.expect("body");
    assert_eq!(parts.status, StatusCode::OK);
    assert!(!String::from_utf8_lossy(&body).contains(IN_RPC_METHOD));
    let answers: Value = serde_json::from_slice(&body).expect("JSON");
    assert_eq!(answers[0]["error"]["code"], -32603);
    assert_eq!(answers[0]["error"]["data"]["code"], "internal_server_error");
    assert_eq!(answers[1]["error"]["code"], -32601);

    let id = parts.headers["x-request-id"].to_str().expect("ASCII");
    let lines = logged(IN_RPC_METHOD);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains(&format!("http.request.id=\"{id}\"")), "{}", lines[0]);
}

/// Echoes a message, but panics when it is the word "panic".
struct FragileSocket {
    disconnected: Arc<AtomicUsize>,
}

impl WebSocketHandler for FragileSocket {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        assert_ne!(message.json::<Value>()?, "panic", "{IN_WEBSOCKET}");
        socket.send(message).await.map_err(Error::internal)
    }

    async fn on_close(&mut self, reason: CloseReason) {
        if reason == CloseReason::HandlerFailed {
            self.disconnected.fetch_add(1, Ordering::SeqCst);
        }
    }
}

#[tokio::test]
async fn a_panic_in_a_websocket_handler_closes_that_connection_only() {
    LazyLock::force(&LOG);
    let disconnected = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&disconnected);
    let factory = move |_: WebSocketContext| {
        let disconnected = Arc::clone(&counter);
        async move { Ok(FragileSocket { disconnected }) }
    };
    let mut builder = RouterBuilder::new(ServerConfig::default());
    builder.websocket(WebSocketRoute::new("/ws", factory));
    let server = TestServer::new_with_config(
        builder.build().expect("valid routes").into_router(),
        TestServerConfig {
            transport: Some(Transport::HttpRandomPort),
            ..TestServerConfig::default()
        },
    );
    let mut failing = server.get_websocket("/ws").await.into_websocket().await;
    let mut healthy = server.get_websocket("/ws").await.into_websocket().await;

    failing.send_json(&json!("panic")).await;

    match failing.receive_message().await {
        WsMessage::Close(Some(frame)) => {
            assert_eq!(frame.code, CloseCode::Error);
            assert_eq!(frame.reason.as_str(), "");
        }
        other => panic!("expected a close frame, got {other:?}"),
    }
    let told = async {
        while disconnected.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), told)
        .await
        .expect("the handler learns that the client is gone");
    assert_eq!(logged(IN_WEBSOCKET).len(), 1);

    healthy.send_json(&json!("still here")).await;
    assert_eq!(healthy.receive_json::<Value>().await, "still here");
    assert_eq!(disconnected.load(Ordering::SeqCst), 1);
}

/// Sends events without an end. The next one panics when the flag is set, which resets it.
struct FragileProducer {
    panics: Arc<AtomicBool>,
}

impl SseEventProducer for FragileProducer {
    async fn next_event(&mut self) -> Option<SseEvent> {
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(!self.panics.swap(false, Ordering::SeqCst), "{IN_PRODUCER}");
        Some(SseEvent::new(json!({"tick": true})))
    }
}

#[tokio::test]
async fn a_panic_in_an_sse_producer_ends_that_stream_only() {
    const REQUEST: &str = "GET /events HTTP/1.1\r\nHost: localhost\r\n\r\n";
    const EVENT: &str = "data: {\"tick\":true}";
    const END: &str = "\r\n0\r\n\r\n";

    LazyLock::force(&LOG);
    let panics = Arc::new(AtomicBool::new(false));
    let mut builder = RouterBuilder::new(ServerConfig::default());
    let flag = Arc::clone(&panics);
    builder.sse(SseRoute::new("/events", move |_: SseContext| {
        let panics = Arc::clone(&flag);
        async move { Ok(FragileProducer { panics }) }
    }));
    let address = serve(builder.build().expect("valid routes").into_router()).await;
    let mut first = Connection::open(address, REQUEST).await;
    let mut second = Connection::open(address, REQUEST).await;
    first.read_until(EVENT).await;
    second.read_until(EVENT).await;

    panics.store(true, Ordering::SeqCst);

    let survivor = tokio::select! {
        () = first.read_until(END) => &mut second,
        () = second.read_until(END) => &mut first,
    };
    assert_eq!(logged(IN_PRODUCER).len(), 1);
    survivor.received.clear();
    survivor.read_until(EVENT).await;
}
