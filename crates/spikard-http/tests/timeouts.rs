//! The time limits of a server: the head of a request, the head of a response, and the silence of a stream.
//!
//! The tests over a real connection have short limits. The tests of the defaults pause the clock and call the router.

#[path = "common/problems.rs"]
mod problems;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum_test::{TestServer, TestServerConfig, TestWebSocket, Transport, WsMessage};
use bytes::Bytes;
use futures::StreamExt;
use serde_json::{Value, json};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    ByteStream, Error, EventStream, Handler, HandlerResult, HttpResponse, RequestData, ResponseBody, Route,
    RouteMetadata, Server, ServerConfig, ServerHandle, SseContext, SseEvent, SseEventProducer, SseRoute, StreamError,
    WebSocketContext, WebSocketHandler, WebSocketPayload, WebSocketRoute, WebSocketSender,
};
use std::future::{Future, pending};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;
use tungstenite::protocol::frame::coding::CloseCode;

const WAIT_LIMIT: Duration = Duration::from_secs(10);
const GET: &str = "GET /items HTTP/1.1\r\nHost: localhost\r\n\r\n";
const GET_AND_CLOSE: &str = "GET /items HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";

/// What the handler of `/items` does.
#[derive(Clone, Copy)]
enum Answer {
    Text,
    /// Never answers
    Hangs,
    /// Sends one chunk and then nothing
    SilentStream,
    /// Sends one event and then nothing
    SilentEvents,
    /// Sends its only chunk after an hour
    LateStream,
}

impl Handler for Answer {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let body = match self {
                Self::Text => return Ok(HttpResponse::text("done")),
                Self::Hangs => pending().await,
                Self::SilentStream => ResponseBody::Stream(ByteStream::from_boxed(Box::pin(
                    futures::stream::iter([Ok::<_, StreamError>(Bytes::from("first"))])
                        .chain(futures::stream::pending()),
                ))),
                Self::SilentEvents => ResponseBody::Events(EventStream::from_boxed(Box::pin(
                    futures::stream::iter([Ok::<_, StreamError>(SseEvent::new(json!("first")))])
                        .chain(futures::stream::pending()),
                ))),
                Self::LateStream => {
                    ResponseBody::Stream(ByteStream::from_boxed(Box::pin(futures::stream::once(async {
                        sleep(Duration::from_secs(3600)).await;
                        Ok::<_, StreamError>(Bytes::from("late"))
                    }))))
                }
            };
            Ok(HttpResponse::new(axum::http::StatusCode::OK).with_body(body))
        })
    }
}

/// Sends chunks without an end. The token is cancelled when the server drops the response.
struct Flood(CancellationToken);

impl Handler for Flood {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        let on_drop = self.0.clone().drop_guard();
        Box::pin(async move {
            let chunks = futures::stream::unfold(on_drop, |on_drop| async move {
                Some((Ok::<_, StreamError>(Bytes::from_static(&[0; 16 * 1024])), on_drop))
            });
            let body = ResponseBody::Stream(ByteStream::from_boxed(Box::pin(chunks)));
            Ok(HttpResponse::new(axum::http::StatusCode::OK).with_body(body))
        })
    }
}

/// Sends `count` events, one every 50 ms, and then ends or falls silent.
#[derive(Clone)]
struct Ticker {
    count: usize,
    ends: bool,
    sent: usize,
    disconnects: Arc<AtomicUsize>,
}

impl Ticker {
    fn new(count: usize, ends: bool) -> Self {
        Self {
            count,
            ends,
            sent: 0,
            disconnects: Arc::default(),
        }
    }
}

impl SseEventProducer for Ticker {
    async fn next_event(&mut self) -> Option<SseEvent> {
        let index = self.sent;
        self.sent += 1;
        if index < self.count {
            sleep(Duration::from_millis(50)).await;
            return Some(SseEvent::new(json!({"tick": index})));
        }
        if !self.ends {
            pending::<()>().await;
        }
        None
    }

    async fn on_disconnect(&mut self) {
        self.disconnects.fetch_add(1, Ordering::SeqCst);
    }
}

struct Echo;

impl WebSocketHandler for Echo {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        socket.send(message).await.map_err(Error::internal)
    }
}

fn config() -> ServerConfig {
    ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        ..ServerConfig::default()
    }
}

/// An application with `answer` at `/items`, whose route has its own idle timeout for `Some`.
fn items(config: ServerConfig, answer: impl Handler + 'static, route_idle_ms: Option<u64>) -> RouterBuilder {
    let route = Route {
        path: "/items".to_string(),
        handler_name: "items".to_string(),
        stream_idle_timeout_ms: route_idle_ms,
        ..Route::default()
    };
    let metadata = RouteMetadata {
        path: "/items".to_string(),
        handler_name: "items".to_string(),
        ..RouteMetadata::default()
    };
    let mut builder = RouterBuilder::new(config);
    builder.route(route, metadata, Arc::new(answer)).expect("a valid route");
    builder
}

fn events(config: ServerConfig, producer: Ticker) -> RouterBuilder {
    let mut builder = RouterBuilder::new(config);
    builder.sse(SseRoute::new("/items", move |_: SseContext| {
        let producer = producer.clone();
        async move { Ok(producer) }
    }));
    builder
}

fn router(builder: RouterBuilder) -> Router {
    builder.build().expect("a valid application").into_router()
}

async fn start(builder: RouterBuilder) -> ServerHandle {
    Server::start(builder.build().expect("a valid application"))
        .await
        .expect("the server starts")
}

async fn send(server: &ServerHandle, request: &str) -> TcpStream {
    let mut stream = TcpStream::connect(server.local_addr()).await.expect("connect");
    stream.write_all(request.as_bytes()).await.expect("write request");
    stream
}

/// Everything that the server sends until it closes the connection.
async fn read_to_close(mut stream: TcpStream) -> String {
    let mut received = Vec::new();
    timeout(WAIT_LIMIT, stream.read_to_end(&mut received))
        .await
        .expect("the server closes the connection")
        .expect("read response");
    String::from_utf8(received).expect("a text response")
}

async fn get_items(builder: RouterBuilder) -> Body {
    let request = Request::get("/items").body(Body::empty()).expect("a valid request");
    let response = router(builder)
        .oneshot(request)
        .await
        .expect("the router is infallible");
    assert_eq!(response.status(), 200);
    response.into_body()
}

async fn connect_websocket(idle_ms: u64) -> (TestServer, TestWebSocket) {
    let mut builder = RouterBuilder::new(ServerConfig {
        stream_idle_timeout_ms: Some(idle_ms),
        ..config()
    });
    builder.websocket(WebSocketRoute::new("/ws", |_: WebSocketContext| async { Ok(Echo) }));
    let server = TestServer::new_with_config(
        router(builder),
        TestServerConfig {
            transport: Some(Transport::HttpRandomPort),
            ..TestServerConfig::default()
        },
    );
    let socket = server.get_websocket("/ws").await.into_websocket().await;
    (server, socket)
}

#[tokio::test]
async fn a_connection_without_a_complete_request_head_is_closed() {
    let limit = Duration::from_millis(500);
    let server = start(items(
        ServerConfig {
            header_read_timeout_ms: Some(500),
            ..config()
        },
        Answer::Text,
        None,
    ))
    .await;

    for sent in ["", "GET", "GET /items HTTP/1.1\r\nHost: loc"] {
        let start = Instant::now();
        let received = read_to_close(send(&server, sent).await).await;

        assert_eq!(received, "", "{sent:?}");
        assert!(start.elapsed() >= limit, "{sent:?}: {:?}", start.elapsed());
    }

    let received = read_to_close(send(&server, GET).await).await;
    assert!(received.starts_with("HTTP/1.1 200 "), "{received}");
    assert!(received.ends_with("done"), "{received}");
}

#[tokio::test]
async fn a_handler_that_does_not_answer_gets_408() {
    let server = start(items(
        ServerConfig {
            response_headers_timeout_ms: Some(200),
            ..config()
        },
        Answer::Hangs,
        None,
    ))
    .await;

    let received = read_to_close(send(&server, GET_AND_CLOSE).await).await;

    let (head, body) = received.split_once("\r\n\r\n").expect("a complete head");
    assert!(head.starts_with("HTTP/1.1 408 "), "{received}");
    let problem: Value = serde_json::from_str(body).expect("a JSON body");
    assert_eq!(problem["code"], "request_timeout");
}

#[tokio::test(start_paused = true)]
async fn the_default_time_to_the_response_headers_is_30_seconds() {
    let start = Instant::now();
    let request = Request::get("/items").body(Body::empty()).expect("a valid request");

    let response = problems::checked(router(items(config(), Answer::Hangs, None)))
        .oneshot(request)
        .await
        .expect("the router is infallible");

    assert_eq!(response.status(), 408);
    assert_eq!(start.elapsed().as_secs(), 30);
}

#[tokio::test]
async fn an_event_stream_that_keeps_sending_outlives_both_limits() {
    let config = ServerConfig {
        response_headers_timeout_ms: Some(200),
        stream_idle_timeout_ms: Some(1_000),
        ..config()
    };
    let server = start(events(config, Ticker::new(30, true))).await;
    let start = Instant::now();

    let received = read_to_close(send(&server, GET_AND_CLOSE).await).await;

    assert!(start.elapsed() >= Duration::from_millis(1_500), "{:?}", start.elapsed());
    assert!(received.contains("data: {\"tick\":29}"), "{received}");
    assert!(received.ends_with("\r\n0\r\n\r\n"), "{received}");
}

#[tokio::test]
async fn a_silent_event_stream_is_closed_and_its_producer_learns_it() {
    let config = ServerConfig {
        stream_idle_timeout_ms: Some(300),
        ..config()
    };
    let producer = Ticker::new(1, false);
    let disconnects = Arc::clone(&producer.disconnects);
    let server = start(events(config, producer)).await;

    let received = read_to_close(send(&server, GET_AND_CLOSE).await).await;

    assert!(received.contains("data: {\"tick\":0}"), "{received}");
    let told = async {
        while disconnects.load(Ordering::SeqCst) == 0 {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(WAIT_LIMIT, told).await.expect("the producer learns it");
    assert_eq!(disconnects.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_client_can_tell_a_silent_stream_from_a_complete_one() {
    let config = ServerConfig {
        stream_idle_timeout_ms: Some(300),
        ..config()
    };
    let server = start(items(config, Answer::SilentStream, None)).await;

    let received = read_to_close(send(&server, GET_AND_CLOSE).await).await;

    assert!(received.contains("first"), "{received}");
    assert!(!received.contains("\r\n0\r\n"), "{received}");
}

/// The keep-alive comments go out every 15 seconds, so the 60 seconds of silence have three of them.
#[tokio::test(start_paused = true)]
async fn keep_alive_comments_do_not_keep_an_event_stream_open() {
    for builder in [
        events(config(), Ticker::new(0, false)),
        items(config(), Answer::SilentEvents, None),
    ] {
        let body = get_items(builder).await;
        let start = Instant::now();

        let body = to_bytes(body, usize::MAX)
            .await
            .expect("the stream ends without an error");

        assert_eq!(start.elapsed().as_secs(), 60);
        let text = std::str::from_utf8(&body).expect("text");
        let comments = text.lines().filter(|line| line.starts_with(':')).count();
        assert_eq!(comments, 3, "{text}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_idle_timeout_of_the_route_replaces_the_one_of_the_server() {
    for (server_ms, route_ms, seconds) in [
        (None, None, 60),
        (Some(5_000), None, 5),
        (Some(5_000), Some(90_000), 90),
        (Some(0), Some(1_000), 1),
    ] {
        let config = ServerConfig {
            stream_idle_timeout_ms: server_ms,
            ..config()
        };
        let body = get_items(items(config, Answer::SilentStream, route_ms)).await;
        let start = Instant::now();

        to_bytes(body, usize::MAX).await.expect_err("the stream is cut off");

        assert_eq!(
            start.elapsed().as_secs(),
            seconds,
            "server {server_ms:?}, route {route_ms:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn zero_turns_the_idle_timeout_off() {
    for (server_ms, route_ms) in [(Some(0), None), (None, Some(0))] {
        let config = ServerConfig {
            stream_idle_timeout_ms: server_ms,
            ..config()
        };
        let body = get_items(items(config, Answer::LateStream, route_ms)).await;

        let body = to_bytes(body, usize::MAX).await.expect("a complete stream");

        assert_eq!(body, "late", "server {server_ms:?}, route {route_ms:?}");
    }
}

#[tokio::test]
async fn a_client_that_stops_reading_is_disconnected() {
    for (server_ms, route_ms) in [(Some(300), None), (None, Some(300))] {
        let dropped = CancellationToken::new();
        let config = ServerConfig {
            stream_idle_timeout_ms: server_ms,
            ..config()
        };
        let server = start(items(config, Flood(dropped.clone()), route_ms)).await;

        let _client = send(&server, GET).await;

        timeout(WAIT_LIMIT, dropped.cancelled())
            .await
            .unwrap_or_else(|_| panic!("server {server_ms:?}, route {route_ms:?}: the response is still open"));
    }
}

#[tokio::test]
async fn a_route_without_an_idle_timeout_waits_for_a_client_that_stops_reading() {
    let dropped = CancellationToken::new();
    let config = ServerConfig {
        stream_idle_timeout_ms: Some(300),
        ..config()
    };
    let server = start(items(config, Flood(dropped.clone()), Some(0))).await;

    let _client = send(&server, GET).await;

    timeout(Duration::from_millis(1_500), dropped.cancelled())
        .await
        .expect_err("the response stays open");
}

#[tokio::test]
async fn pings_do_not_keep_a_silent_websocket_open() {
    let start = Instant::now();
    let (_server, mut socket) = connect_websocket(2_000).await;

    for _ in 0..4 {
        socket.send_message(WsMessage::Ping("ping".into())).await;
        sleep(Duration::from_millis(400)).await;
    }
    let close = loop {
        match timeout(WAIT_LIMIT, socket.receive_message())
            .await
            .expect("a message in time")
        {
            WsMessage::Pong(_) => {}
            WsMessage::Close(frame) => break frame.expect("a close frame with a code"),
            other => panic!("unexpected message: {other:?}"),
        }
    };

    assert_eq!(close.code, CloseCode::Away);
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_secs(2), "{elapsed:?}");
    // The last ping went out after 1.2 seconds, so a ping that counts would give 3.2 seconds.
    assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
}

#[tokio::test]
async fn messages_keep_a_websocket_open() {
    let (_server, mut socket) = connect_websocket(1_000).await;

    for index in 0..5 {
        socket.send_json(&json!({"index": index})).await;
        assert_eq!(socket.receive_json::<Value>().await, json!({"index": index}));
        sleep(Duration::from_millis(300)).await;
    }
}

#[tokio::test]
async fn a_connection_over_the_maximum_waits_for_a_free_place() {
    let server = start(items(
        ServerConfig {
            max_connections: Some(1),
            ..config()
        },
        Answer::Text,
        None,
    ))
    .await;
    let mut first = send(&server, GET).await;
    let mut byte = [0];
    first.read_exact(&mut byte).await.expect("the first client is served");

    let mut second = send(&server, GET_AND_CLOSE).await;
    timeout(Duration::from_millis(300), second.read_exact(&mut byte))
        .await
        .expect_err("the second client waits");
    drop(first);

    let received = read_to_close(second).await;
    assert!(received.starts_with("HTTP/1.1 200 "), "{received}");
}

#[tokio::test]
async fn a_maximum_of_zero_serves_any_number_of_connections() {
    let server = start(items(
        ServerConfig {
            max_connections: Some(0),
            ..config()
        },
        Answer::Text,
        None,
    ))
    .await;
    let mut first = send(&server, GET).await;
    let mut byte = [0];
    first.read_exact(&mut byte).await.expect("the first client is served");

    let received = read_to_close(send(&server, GET_AND_CLOSE).await).await;

    assert!(received.starts_with("HTTP/1.1 200 "), "{received}");
}
