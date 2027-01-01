//! What a server does with its work between `ServerHandle::stop` and its end.
//!
//! The clock is not paused, because the bytes pass through the operating system.

#[path = "common/raw_http.rs"]
#[allow(dead_code, reason = "these tests serve with `Server::start`")]
mod raw_http;

use raw_http::Connection;
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    BackgroundHandle, BackgroundTaskConfig, CloseReason, Error, Handler, HandlerResult, HttpResponse, Method,
    RequestData, Route, RouteMetadata, Server, ServerConfig, ServerError, ServerHandle, ServerState, SseContext,
    SseEvent, SseEventProducer, SseRoute, WebSocketContext, WebSocketHandler, WebSocketPayload, WebSocketRoute,
    WebSocketSender,
};
use std::future::Future;
use std::io::ErrorKind;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// A text message `{}`, with a mask of zeros.
const MESSAGE: &[u8] = &[0x81, 0x82, 0, 0, 0, 0, b'{', b'}'];

/// A close frame of the server with code 1001.
const GOING_AWAY: &[u8] = b"\x88\x11\x03\xe9server shutdown";

/// Longer than anything here takes, and shorter than the default shutdown timeout.
const WAIT_LIMIT: Duration = Duration::from_secs(10);
const SHORT_TIMEOUT_MS: u64 = 300;
const SHORT_TIMEOUT: Duration = Duration::from_millis(SHORT_TIMEOUT_MS);
const REQUEST: &str = "GET /work HTTP/1.1\r\nHost: localhost\r\n\r\n";
const EVENTS: &str = "GET /events HTTP/1.1\r\nHost: localhost\r\n\r\n";
const HANDSHAKE: &str = "GET /ws HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
                         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n";

struct Ready;

impl Handler for Ready {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Ok(HttpResponse::text("ready")) })
    }
}

/// Answers when the test allows it.
#[derive(Default)]
struct Held {
    started: Notify,
    release: Notify,
}

impl Handler for Held {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            self.started.notify_one();
            self.release.notified().await;
            Ok(HttpResponse::text("finished"))
        })
    }
}

/// Queues two background tasks and answers at once.
struct Enqueue {
    task_duration: Duration,
    finished: Arc<AtomicUsize>,
}

impl Handler for Enqueue {
    fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let background = request
                .extensions()
                .get::<BackgroundHandle>()
                .ok_or_else(|| Error::internal("background tasks are off"))?;
            for _ in 0..2 {
                let task_duration = self.task_duration;
                let finished = Arc::clone(&self.finished);
                background
                    .spawn(move || async move {
                        tokio::time::sleep(task_duration).await;
                        finished.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    })
                    .map_err(Error::internal)?;
            }
            Ok(HttpResponse::text("queued"))
        })
    }
}

struct Ticker;

impl SseEventProducer for Ticker {
    async fn next_event(&mut self) -> Option<SseEvent> {
        tokio::time::sleep(Duration::from_millis(10)).await;
        Some(SseEvent::new(serde_json::json!({"tick": true})))
    }
}

struct Echo;

impl WebSocketHandler for Echo {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        socket.send(message).await.map_err(Error::internal)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Open,
    Message,
}

/// A handler that never returns from one of its calls.
#[derive(Clone)]
struct Stuck {
    phase: Phase,
    started: Arc<Notify>,
    dropped: CancellationToken,
    disconnected: CancellationToken,
}

impl Stuck {
    async fn wait_in(&self, phase: Phase) {
        if self.phase == phase {
            let _on_drop = self.dropped.clone().drop_guard();
            self.started.notify_one();
            std::future::pending::<()>().await;
        }
    }
}

impl WebSocketHandler for Stuck {
    async fn on_open(&mut self, _socket: &WebSocketSender) -> Result<(), Error> {
        self.wait_in(Phase::Open).await;
        Ok(())
    }

    async fn on_message(&mut self, _socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        self.wait_in(Phase::Message).await;
        Ok(())
    }

    async fn on_close(&mut self, reason: CloseReason) {
        if reason == CloseReason::Shutdown {
            self.disconnected.cancel();
        }
    }
}

/// Never sends anything. Its last call takes a moment, and then counts.
struct SlowGoodbye(Arc<AtomicUsize>);

impl SlowGoodbye {
    async fn finish(&self) {
        tokio::time::sleep(Duration::from_millis(200)).await;
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl WebSocketHandler for SlowGoodbye {
    async fn on_message(&mut self, _socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        Ok(())
    }

    async fn on_close(&mut self, _reason: CloseReason) {
        self.finish().await;
    }
}

impl SseEventProducer for SlowGoodbye {
    async fn next_event(&mut self) -> Option<SseEvent> {
        std::future::pending().await
    }

    async fn on_disconnect(&mut self) {
        self.finish().await;
    }
}

/// Serve [`SlowGoodbye`] at `/ws` and `/events`. The count is that of the finished handlers.
async fn start_slow_goodbyes(config: ServerConfig) -> (ServerHandle, Arc<AtomicUsize>) {
    let finished = Arc::new(AtomicUsize::new(0));
    let (of_websocket, of_sse) = (Arc::clone(&finished), Arc::clone(&finished));
    let mut builder = RouterBuilder::new(config);
    builder.websocket(WebSocketRoute::new("/ws", move |_: WebSocketContext| {
        let handler = SlowGoodbye(Arc::clone(&of_websocket));
        async move { Ok(handler) }
    }));
    builder.sse(SseRoute::new("/events", move |_: SseContext| {
        let producer = SlowGoodbye(Arc::clone(&of_sse));
        async move { Ok(producer) }
    }));
    (start(builder).await, finished)
}

fn on_a_free_port() -> ServerConfig {
    ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        ..ServerConfig::default()
    }
}

/// One background task at a time, so that the second one waits for the first.
fn with_background_tasks(config: ServerConfig) -> ServerConfig {
    ServerConfig {
        background_tasks: BackgroundTaskConfig {
            enabled: true,
            max_concurrent_tasks: 1,
            ..BackgroundTaskConfig::default()
        },
        ..config
    }
}

fn with_handler(config: ServerConfig, handler: Arc<dyn Handler>) -> RouterBuilder {
    let route = Route {
        method: Method::Get,
        path: "/work".to_string(),
        handler_name: "work".to_string(),
        ..Route::default()
    };
    let mut builder = RouterBuilder::new(config);
    builder
        .route(route, RouteMetadata::default(), handler)
        .expect("a valid route");
    builder
}

async fn start(builder: RouterBuilder) -> ServerHandle {
    Server::start(builder.build().expect("a valid application"))
        .await
        .expect("a free port")
}

/// Everything that the server sends until it closes the connection.
async fn exchange(address: SocketAddr) -> String {
    let read = async {
        let mut stream = TcpStream::connect(address).await.expect("connect");
        stream.write_all(REQUEST.as_bytes()).await.expect("write request");
        let mut received = String::new();
        stream.read_to_string(&mut received).await.expect("read response");
        received
    };
    tokio::time::timeout(WAIT_LIMIT, read)
        .await
        .expect("the server closes the connection")
}

async fn end_of(server: &ServerHandle) -> Result<(), Arc<ServerError>> {
    tokio::time::timeout(WAIT_LIMIT, server.wait())
        .await
        .expect("the server ends")
}

async fn wait_until_refused(address: SocketAddr) {
    let retry = async {
        loop {
            match TcpStream::connect(address).await {
                Err(error) if error.kind() == ErrorKind::ConnectionRefused => return,
                _ => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    };
    tokio::time::timeout(WAIT_LIMIT, retry)
        .await
        .expect("the server refuses connections");
}

/// Stop a server that has one connection open, which does not end by itself.
async fn assert_aborts_one_connection(server: &ServerHandle) {
    let start = Instant::now();
    server.stop();

    let error = end_of(server).await.expect_err("a connection is open");

    assert!(
        matches!(&*error, ServerError::DrainTimeout { aborted_connections: 1 }),
        "{error:?}"
    );
    assert!(start.elapsed() >= SHORT_TIMEOUT, "{:?}", start.elapsed());
}

fn with_short_timeout() -> ServerConfig {
    ServerConfig {
        shutdown_timeout_ms: Some(SHORT_TIMEOUT_MS),
        ..on_a_free_port()
    }
}

#[tokio::test]
async fn a_request_in_progress_completes_after_a_stop() {
    let held = Arc::new(Held::default());
    let server = start(with_handler(on_a_free_port(), held.clone())).await;
    let request = tokio::spawn(exchange(server.local_addr()));
    held.started.notified().await;

    server.stop();
    // The stop has closed the listener, and the request still runs.
    wait_until_refused(server.local_addr()).await;
    assert_eq!(server.state(), ServerState::Stopping);
    assert!(!request.is_finished());
    held.release.notify_one();

    let received = request.await.expect("the client");
    assert!(received.starts_with("HTTP/1.1 200 "), "{received}");
    assert!(received.contains("finished"), "{received}");
    end_of(&server).await.expect("the request ended in time");
}

#[tokio::test]
async fn a_request_that_does_not_end_is_aborted() {
    let held = Arc::new(Held::default());
    let server = start(with_handler(with_short_timeout(), held.clone())).await;
    let request = tokio::spawn(exchange(server.local_addr()));
    held.started.notified().await;

    assert_aborts_one_connection(&server).await;

    // The connection closes without a response, or the client sees a reset.
    if let Ok(received) = request.await {
        assert_eq!(received, "");
    }
}

#[tokio::test]
async fn an_event_stream_ends_with_the_shutdown_timeout() {
    let mut builder = RouterBuilder::new(with_short_timeout());
    builder.sse(SseRoute::new("/events", |_: SseContext| async { Ok(Ticker) }));
    let server = start(builder).await;
    let mut events = Connection::open(server.local_addr(), EVENTS).await;
    assert_eq!(events.status(), "200");
    events.read_until("data: {\"tick\":true}").await;

    assert_aborts_one_connection(&server).await;
}

#[tokio::test]
async fn a_websocket_ends_with_the_shutdown_timeout() {
    let mut builder = RouterBuilder::new(with_short_timeout());
    builder.websocket(WebSocketRoute::new("/ws", |_: WebSocketContext| async { Ok(Echo) }));
    let server = start(builder).await;
    let socket = Connection::open(server.local_addr(), HANDSHAKE).await;
    assert_eq!(socket.status(), "101");

    assert_aborts_one_connection(&server).await;
}

#[tokio::test]
async fn an_aborted_websocket_gets_a_close_frame() {
    let mut builder = RouterBuilder::new(with_short_timeout());
    builder.websocket(WebSocketRoute::new("/ws", |_: WebSocketContext| async { Ok(Echo) }));
    let server = start(builder).await;
    let mut client = TcpStream::connect(server.local_addr()).await.expect("connect");
    client.write_all(HANDSHAKE.as_bytes()).await.expect("write handshake");
    let mut received = Vec::new();
    let read_head = async {
        while !received.ends_with(b"\r\n\r\n") {
            let size = client.read_buf(&mut received).await.expect("read handshake");
            assert_ne!(size, 0, "the server closed the connection");
        }
    };
    tokio::time::timeout(WAIT_LIMIT, read_head)
        .await
        .expect("the server accepts the handshake");
    assert!(received.starts_with(b"HTTP/1.1 101 "));
    received.clear();

    assert_aborts_one_connection(&server).await;

    // The client never answers the close, and the server closes the connection all the same.
    tokio::time::timeout(WAIT_LIMIT, client.read_to_end(&mut received))
        .await
        .expect("the server closes the connection")
        .expect("read close frame");
    assert_eq!(received, GOING_AWAY);
}

#[tokio::test]
async fn a_websocket_handler_that_does_not_return_is_dropped_with_the_connection() {
    for phase in [Phase::Open, Phase::Message] {
        let handler = Stuck {
            phase,
            started: Arc::default(),
            dropped: CancellationToken::new(),
            disconnected: CancellationToken::new(),
        };
        let started = Arc::clone(&handler.started);
        let dropped = handler.dropped.clone();
        let disconnected = handler.disconnected.clone();
        let mut builder = RouterBuilder::new(with_short_timeout());
        builder.websocket(WebSocketRoute::new("/ws", move |_: WebSocketContext| {
            let handler = handler.clone();
            async move { Ok(handler) }
        }));
        let server = start(builder).await;
        let mut client = TcpStream::connect(server.local_addr()).await.expect("connect");
        client.write_all(HANDSHAKE.as_bytes()).await.expect("write handshake");
        client.write_all(MESSAGE).await.expect("write message");
        tokio::time::timeout(WAIT_LIMIT, started.notified())
            .await
            .expect("the handler is called");

        assert_aborts_one_connection(&server).await;

        tokio::time::timeout(WAIT_LIMIT, dropped.cancelled())
            .await
            .unwrap_or_else(|_| panic!("{phase:?}: the call still runs"));
        tokio::time::timeout(WAIT_LIMIT, disconnected.cancelled())
            .await
            .unwrap_or_else(|_| panic!("{phase:?}: the handler does not learn that the connection is over"));
    }
}

#[tokio::test]
async fn the_server_waits_for_the_last_call_of_a_handler() {
    for (request, status) in [(HANDSHAKE, "101"), (EVENTS, "200")] {
        // The client goes away before the stop.
        let (server, finished) = start_slow_goodbyes(on_a_free_port()).await;
        let client = Connection::open(server.local_addr(), request).await;
        assert_eq!(client.status(), status);
        drop(client);
        server.stop();
        end_of(&server).await.expect("the handler ends in time");
        assert_eq!(finished.load(Ordering::SeqCst), 1, "{status}: the client went away");

        // The server aborts the connection.
        let (server, finished) = start_slow_goodbyes(with_short_timeout()).await;
        let client = Connection::open(server.local_addr(), request).await;
        assert_eq!(client.status(), status);
        assert_aborts_one_connection(&server).await;
        assert_eq!(finished.load(Ordering::SeqCst), 1, "{status}: the server aborted");
    }
}

#[tokio::test]
async fn an_idle_connection_does_not_delay_the_end() {
    let server = start(with_handler(on_a_free_port(), Arc::new(Ready))).await;
    let mut idle = Connection::open(server.local_addr(), REQUEST).await;
    assert_eq!(idle.status(), "200");
    idle.read_until("ready").await;

    server.stop();

    end_of(&server).await.expect("nothing is in progress");
}

#[tokio::test]
async fn queued_background_tasks_finish_before_the_end() {
    let finished = Arc::new(AtomicUsize::new(0));
    let handler = Enqueue {
        task_duration: Duration::from_millis(100),
        finished: Arc::clone(&finished),
    };
    let server = start(with_handler(with_background_tasks(on_a_free_port()), Arc::new(handler))).await;
    let mut client = Connection::open(server.local_addr(), REQUEST).await;
    client.read_until("queued").await;

    server.stop();
    end_of(&server).await.expect("the tasks fit in the timeout");

    assert_eq!(finished.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn background_tasks_end_with_the_shutdown_timeout() {
    let finished = Arc::new(AtomicUsize::new(0));
    let handler = Enqueue {
        task_duration: Duration::from_secs(60),
        finished: Arc::clone(&finished),
    };
    let server = start(with_handler(
        with_background_tasks(with_short_timeout()),
        Arc::new(handler),
    ))
    .await;
    let mut client = Connection::open(server.local_addr(), REQUEST).await;
    client.read_until("queued").await;

    server.stop();
    let error = end_of(&server).await.expect_err("the tasks take longer");

    assert!(matches!(&*error, ServerError::Background(_)), "{error:?}");
    assert_eq!(finished.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn connections_are_refused_only_after_the_accept_window() {
    let window = Duration::from_secs(1);
    let config = ServerConfig {
        stop_accept_window_ms: Some(1_000),
        ..on_a_free_port()
    };
    let server = start(with_handler(config, Arc::new(Ready))).await;
    assert_eq!(server.state(), ServerState::Ready);

    let stopped = Instant::now();
    server.stop();
    assert_eq!(server.state(), ServerState::Stopping);
    let mut late = Connection::open(server.local_addr(), REQUEST).await;
    late.read_until("ready").await;

    wait_until_refused(server.local_addr()).await;
    assert!(stopped.elapsed() >= window, "{:?}", stopped.elapsed());
    end_of(&server).await.expect("nothing is in progress");
}

#[tokio::test]
async fn port_0_gives_each_server_a_port_of_its_own() {
    let first = start(with_handler(on_a_free_port(), Arc::new(Ready))).await;
    let second = start(with_handler(on_a_free_port(), Arc::new(Ready))).await;

    assert_ne!(first.local_addr().port(), 0);
    assert_ne!(first.local_addr().port(), second.local_addr().port());
    for server in [&first, &second] {
        assert_eq!(Connection::open(server.local_addr(), REQUEST).await.status(), "200");
    }

    first.stop();
    end_of(&first).await.expect("nothing is in progress");
    assert_eq!(second.state(), ServerState::Ready);
    assert_eq!(Connection::open(second.local_addr(), REQUEST).await.status(), "200");
}

#[tokio::test]
async fn a_port_that_is_in_use_is_an_error() {
    let first = start(with_handler(on_a_free_port(), Arc::new(Ready))).await;
    let config = ServerConfig {
        port: first.local_addr().port(),
        ..on_a_free_port()
    };
    let app = RouterBuilder::new(config).build().expect("a valid application");

    let error = Server::start(app).await.expect_err("the port is in use");

    assert!(
        matches!(&error, ServerError::Bind { address, .. } if *address == first.local_addr()),
        "{error:?}"
    );
}

#[tokio::test]
async fn run_with_config_reports_a_bind_failure_as_a_typed_error() {
    fn assert_thread_safe<T: std::error::Error + Send + Sync + 'static>(_: &T) {}

    let first = start(with_handler(on_a_free_port(), Arc::new(Ready))).await;
    let config = ServerConfig {
        port: first.local_addr().port(),
        ..on_a_free_port()
    };

    let error = Server::run_with_config(axum::Router::new(), config)
        .await
        .expect_err("the port is in use");

    assert_thread_safe(&error);
    assert!(
        matches!(&error, ServerError::Bind { address, .. } if *address == first.local_addr()),
        "{error:?}"
    );
}

#[tokio::test]
async fn every_clone_of_the_handle_controls_the_server() {
    let server = start(with_handler(on_a_free_port(), Arc::new(Ready))).await;
    let other = server.clone();

    other.stop();
    other.stop();

    end_of(&server).await.expect("nothing is in progress");
    end_of(&other).await.expect("the result stays");
}

#[tokio::test]
async fn a_server_runs_on_without_its_handle() {
    let server = start(with_handler(on_a_free_port(), Arc::new(Ready))).await;
    let address = server.local_addr();

    drop(server);

    assert_eq!(Connection::open(address, REQUEST).await.status(), "200");
}
