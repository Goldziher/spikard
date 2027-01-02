//! Behavioral tests for Server-Sent Events (SSE) functionality
//!
//! Each test sends requests to a route, so it checks what a client gets:
//! - Connection establishment and event streaming
//! - Client reconnection with Last-Event-ID header
//! - Event ordering preservation
//! - Connection cleanup on disconnect
//! - Keep-alive behavior
//! - Backpressure handling for slow clients
//! - Graceful shutdown with active streams

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    Server, ServerConfig, SseConfig, SseContext, SseEvent, SseEventProducer, SseProducerFactory, SseRoute,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};
use tower::ServiceExt;

const WAIT_LIMIT: Duration = Duration::from_secs(100);

/// Sends the events of a list, each one after `delay`.
#[derive(Clone)]
struct Listed {
    events: std::vec::IntoIter<SseEvent>,
    delay: Duration,
    disconnects: Arc<AtomicUsize>,
}

impl Listed {
    fn new(events: Vec<SseEvent>) -> Self {
        Self::every(Duration::ZERO, events)
    }

    fn every(delay: Duration, events: Vec<SseEvent>) -> Self {
        Self {
            events: events.into_iter(),
            delay,
            disconnects: Arc::default(),
        }
    }
}

impl SseEventProducer for Listed {
    async fn next_event(&mut self) -> Option<SseEvent> {
        let event = self.events.next()?;
        if !self.delay.is_zero() {
            sleep(self.delay).await;
        }
        Some(event)
    }

    async fn on_disconnect(&mut self) {
        self.disconnects.fetch_add(1, Ordering::SeqCst);
    }
}

/// `count` events of the type `data` with the IDs `event-0`, `event-1` and so on.
fn sequence(count: usize) -> Vec<SseEvent> {
    (0..count)
        .map(|index| {
            SseEvent::with_type("data", json!({"sequence": index}))
                .and_then(|event| event.with_id(format!("event-{index}")))
                .expect("a valid event")
        })
        .collect()
}

/// A route that starts `producer` anew for each connection.
fn listed(producer: Listed) -> SseRoute<impl SseProducerFactory> {
    SseRoute::new("/events", move |_: SseContext| {
        let producer = producer.clone();
        async move { Ok(producer) }
    })
}

fn router(route: SseRoute<impl SseProducerFactory>) -> Router {
    let mut builder = RouterBuilder::new(ServerConfig::default());
    builder.sse(route);
    builder.build().expect("a valid application").into_router()
}

async fn connect(router: Router, last_event_id: Option<&str>) -> Body {
    let mut request = Request::get("/events");
    if let Some(id) = last_event_id {
        request = request.header("last-event-id", id);
    }
    let request = request.body(Body::empty()).expect("a valid request");
    let response = router.oneshot(request).await.expect("the router is infallible");
    assert_eq!(response.status(), 200);
    response.into_body()
}

async fn read_all(body: Body) -> String {
    let body = timeout(WAIT_LIMIT, to_bytes(body, usize::MAX))
        .await
        .expect("the stream ends in time")
        .expect("the stream ends without an error");
    String::from_utf8(body.to_vec()).expect("a text stream")
}

/// The values of one field, in order.
fn field<'a>(stream: &'a str, name: &str) -> Vec<&'a str> {
    stream
        .lines()
        .filter_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
        .collect()
}

fn data(stream: &str) -> Vec<Value> {
    field(stream, "data")
        .into_iter()
        .map(|data| serde_json::from_str(data).expect("JSON data"))
        .collect()
}

async fn wait_for_disconnect(disconnects: &AtomicUsize) {
    let told = async {
        while disconnects.load(Ordering::SeqCst) == 0 {
            sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(WAIT_LIMIT, told).await.expect("the producer is told");
    assert_eq!(disconnects.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn test_sse_connection_establishment_and_streaming() {
    let router = router(listed(Listed::new(sequence(5))));

    let stream = read_all(connect(router, None).await).await;

    let expected: Vec<Value> = (0..5).map(|index| json!({"sequence": index})).collect();
    assert_eq!(data(&stream), expected);
}

#[tokio::test]
async fn test_client_reconnection_with_last_event_id() {
    let router = router(SseRoute::new("/events", |context: SseContext| {
        let mut events = sequence(4);
        if let Some(last) = context.last_event_id() {
            let seen = events.iter().position(|event| event.id() == Some(last));
            events.drain(..=seen.expect("an ID of this stream"));
        }
        async move { Ok(Listed::new(events)) }
    }));

    let first = read_all(connect(router.clone(), None).await).await;
    let again = read_all(connect(router, Some("event-1")).await).await;

    assert_eq!(field(&first, "id"), ["event-0", "event-1", "event-2", "event-3"]);
    assert_eq!(field(&again, "id"), ["event-2", "event-3"]);
}

#[tokio::test]
async fn test_event_ordering_preservation() {
    let router = router(listed(Listed::new(sequence(100))));

    let stream = read_all(connect(router, None).await).await;

    let expected: Vec<Value> = (0..100).map(|index| json!({"sequence": index})).collect();
    assert_eq!(data(&stream), expected);
}

#[tokio::test]
async fn test_connection_cleanup_on_disconnect() {
    let producer = Listed::every(Duration::from_millis(20), sequence(3));
    let disconnects = Arc::clone(&producer.disconnects);
    let mut body = connect(router(listed(producer)), None).await;
    body.frame().await.expect("a frame").expect("no error");
    assert_eq!(disconnects.load(Ordering::SeqCst), 0);

    drop(body);

    wait_for_disconnect(&disconnects).await;
}

#[tokio::test(start_paused = true)]
async fn test_keep_alive_behavior() {
    let producer = Listed::every(Duration::from_millis(1_500), sequence(2));
    let route = listed(producer).config(SseConfig {
        keep_alive_ms: Some(1_000),
        ..SseConfig::default()
    });

    let stream = read_all(connect(router(route), None).await).await;

    // An event starts the interval again, so each silence of 1.5 seconds has one comment.
    let lines: Vec<&str> = stream
        .lines()
        .filter(|line| line.starts_with(':') || line.starts_with("id"))
        .collect();
    assert_eq!(lines, [": keep-alive", "id: event-0", ": keep-alive", "id: event-1"]);
}

#[tokio::test]
async fn test_backpressure_slow_client() {
    let route = listed(Listed::new(sequence(20))).config(SseConfig {
        buffer: Some(1),
        ..SseConfig::default()
    });
    let mut body = connect(router(route), None).await;

    let mut stream = String::new();
    while let Some(frame) = body.frame().await {
        let chunk = frame.expect("no error").into_data().expect("data");
        stream.push_str(std::str::from_utf8(&chunk).expect("text"));
        sleep(Duration::from_millis(2)).await;
    }

    let expected: Vec<Value> = (0..20).map(|index| json!({"sequence": index})).collect();
    assert_eq!(data(&stream), expected);
}

#[tokio::test]
async fn test_graceful_shutdown_with_active_streams() {
    let producer = Listed::every(Duration::from_millis(50), sequence(5));
    let disconnects = Arc::clone(&producer.disconnects);
    let mut builder = RouterBuilder::new(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        ..ServerConfig::default()
    });
    builder.sse(listed(producer));
    let server = Server::start(builder.build().expect("a valid application"))
        .await
        .expect("a free port");
    let mut client = TcpStream::connect(server.local_addr()).await.expect("connect");
    client
        .write_all(b"GET /events HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .expect("write request");
    let mut start = [0; 12];
    client.read_exact(&mut start).await.expect("read the status");
    assert_eq!(&start, b"HTTP/1.1 200");

    server.stop();

    // The stream ends by itself, and then the server ends.
    let mut received = String::new();
    timeout(WAIT_LIMIT, client.read_to_string(&mut received))
        .await
        .expect("the server closes the connection")
        .expect("read events");
    assert_eq!(data(&received).len(), 5, "{received}");
    assert!(received.ends_with("\r\n0\r\n\r\n"), "{received}");
    server.wait().await.expect("no connection was aborted");
    wait_for_disconnect(&disconnects).await;
}

#[tokio::test]
async fn test_event_ids_preserved_through_stream() {
    let router = router(listed(Listed::new(sequence(10))));

    let stream = read_all(connect(router, None).await).await;

    let expected: Vec<String> = (0..10).map(|index| format!("event-{index}")).collect();
    assert_eq!(field(&stream, "id"), expected);
}

#[tokio::test]
async fn test_multiple_concurrent_connections() {
    let router = router(listed(Listed::every(Duration::from_millis(5), sequence(5))));

    let first = connect(router.clone(), None).await;
    let second = connect(router, None).await;
    let (first, second) = tokio::join!(read_all(first), read_all(second));

    let expected: Vec<Value> = (0..5).map(|index| json!({"sequence": index})).collect();
    assert_eq!(data(&first), expected);
    assert_eq!(data(&second), expected);
}

#[tokio::test]
async fn test_event_type_preservation() {
    let router = router(listed(Listed::new(sequence(5))));

    let stream = read_all(connect(router, None).await).await;

    assert_eq!(field(&stream, "event"), ["data"; 5]);
}

#[tokio::test]
async fn test_empty_event_stream() {
    let producer = Listed::new(Vec::new());
    let disconnects = Arc::clone(&producer.disconnects);

    let stream = read_all(connect(router(listed(producer)), None).await).await;

    assert_eq!(stream, "");
    wait_for_disconnect(&disconnects).await;
}

#[tokio::test]
async fn test_event_data_integrity_through_stream() {
    let sent = [
        json!({
            "name": "Alice",
            "age": 30,
            "active": true,
            "tags": ["rust", "async"],
            "metadata": {"created": "2024-01-01", "updated": "2024-01-02"}
        }),
        json!({
            "name": "Bob",
            "age": 25,
            "active": false,
            "tags": ["python"],
            "metadata": {"created": "2024-01-03"}
        }),
    ];
    let router = router(listed(Listed::new(sent.iter().cloned().map(SseEvent::new).collect())));

    let stream = read_all(connect(router, None).await).await;

    assert_eq!(data(&stream), sent);
}
