//! Comprehensive integration tests for Server-Sent Events (SSE) functionality
//!
//! Each test sends requests to a route and reads the stream that a client gets:
//! - Event streaming with multiple events
//! - Event IDs and Last-Event-ID tracking
//! - Client reconnection with resume capability
//! - Event retry timeout handling
//! - Comment events and keep-alive
//! - Connection cleanup on disconnect
//! - Multi-line data field formatting
//! - Custom event types
//! - Large event payload handling
//! - Producer error handling

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use serde_json::{Value, json};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    EventStream, ServerConfig, SseConfig, SseContext, SseEvent, SseEventProducer, SseProducerFactory, SseRoute,
    StreamError,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::time::{sleep, timeout};
use tower::ServiceExt;

const WAIT_LIMIT: Duration = Duration::from_secs(100);

/// Sends the events of a list, each one after `delay`.
struct Listed {
    events: std::vec::IntoIter<SseEvent>,
    delay: Duration,
    disconnects: Arc<AtomicUsize>,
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

/// One event as a client reads it.
#[derive(Debug, Default)]
struct Received {
    event_type: Option<String>,
    id: Option<String>,
    retry: Option<u64>,
    data: Vec<String>,
}

impl Received {
    fn json(&self) -> Value {
        serde_json::from_str(&self.data.join("\n")).expect("JSON data")
    }
}

fn parse(stream: &str) -> Vec<Received> {
    stream.split_terminator("\n\n").map(parse_event).collect()
}

fn parse_event(block: &str) -> Received {
    let mut event = Received::default();
    for line in block.lines() {
        let (name, value) = line.split_once(": ").expect("a field");
        match name {
            "event" => event.event_type = Some(value.to_string()),
            "id" => event.id = Some(value.to_string()),
            "retry" => event.retry = Some(value.parse().expect("a number")),
            "data" => event.data.push(value.to_string()),
            _ => panic!("unknown field {name:?}"),
        }
    }
    event
}

fn with_id(id: &str, data: Value) -> SseEvent {
    SseEvent::new(data).with_id(id).expect("a valid ID")
}

fn router(route: SseRoute<impl SseProducerFactory>) -> Router {
    let mut builder = RouterBuilder::new(ServerConfig::default());
    builder.sse(route);
    builder.build().expect("a valid application").into_router()
}

async fn read(router: Router, last_event_id: Option<&str>) -> String {
    let mut request = Request::get("/events");
    if let Some(id) = last_event_id {
        request = request.header("last-event-id", id);
    }
    let request = request.body(Body::empty()).expect("a valid request");
    let response = router.oneshot(request).await.expect("the router is infallible");
    assert_eq!(response.status(), 200);
    let body = timeout(WAIT_LIMIT, to_bytes(response.into_body(), usize::MAX))
        .await
        .expect("the stream ends in time")
        .expect("the stream ends without an error");
    String::from_utf8(body.to_vec()).expect("a text stream")
}

/// A route whose connections all send `events`, each one after `delay`.
fn listed(events: Vec<SseEvent>, delay: Duration, disconnects: Arc<AtomicUsize>) -> SseRoute<impl SseProducerFactory> {
    SseRoute::new("/events", move |_: SseContext| {
        let producer = Listed {
            events: events.clone().into_iter(),
            delay,
            disconnects: Arc::clone(&disconnects),
        };
        async move { Ok(producer) }
    })
}

/// What a client gets from a route that sends `events`.
async fn stream(events: Vec<SseEvent>) -> Vec<Received> {
    let route = listed(events, Duration::ZERO, Arc::default());
    parse(&read(router(route), None).await)
}

#[tokio::test]
async fn test_sse_event_streaming_multiple_events() {
    let events = (0..5)
        .map(|index| with_id(&format!("event-{index}"), json!({"event_number": index})))
        .collect();

    let received = stream(events).await;

    assert_eq!(received.len(), 5);
    for (index, event) in received.iter().enumerate() {
        assert_eq!(event.json(), json!({"event_number": index}));
        assert_eq!(event.id, Some(format!("event-{index}")));
    }
}

#[tokio::test]
async fn test_sse_event_with_id() {
    let received = stream(vec![
        with_id("id-1", json!({"data": "event1"})),
        with_id("id-2", json!({"data": "event2"})),
        SseEvent::new(json!({"data": "event3"})),
    ])
    .await;

    let ids: Vec<Option<&str>> = received.iter().map(|event| event.id.as_deref()).collect();
    assert_eq!(ids, [Some("id-1"), Some("id-2"), None]);
}

#[tokio::test]
async fn test_sse_client_reconnection_with_last_event_id() {
    let router = router(SseRoute::new("/events", |context: SseContext| {
        let events: Vec<SseEvent> = ["id-1", "id-2", "id-3", "id-4"]
            .into_iter()
            .zip(1..)
            .filter(|(id, _)| context.last_event_id().is_none_or(|last| *id > last))
            .map(|(id, number)| with_id(id, json!({"seq": number})))
            .collect();
        let producer = Listed {
            events: events.into_iter(),
            delay: Duration::ZERO,
            disconnects: Arc::default(),
        };
        async move { Ok(producer) }
    }));

    let first = parse(&read(router.clone(), None).await);
    let again = parse(&read(router, Some("id-2")).await);

    let numbers =
        |events: &[Received]| -> Vec<Value> { events.iter().map(|event| event.json()["seq"].clone()).collect() };
    assert_eq!(numbers(&first), [json!(1), json!(2), json!(3), json!(4)]);
    assert_eq!(numbers(&again), [json!(3), json!(4)]);
}

#[tokio::test]
async fn test_sse_event_retry_timeout() {
    let received = stream(vec![
        SseEvent::new(json!(0)).with_retry(Duration::from_secs(3)),
        SseEvent::new(json!(1)),
        SseEvent::new(json!(2)).with_retry(Duration::from_millis(1_005)),
        SseEvent::new(json!(3)).with_retry(Duration::ZERO),
    ])
    .await;

    let retries: Vec<Option<u64>> = received.iter().map(|event| event.retry).collect();
    assert_eq!(retries, [Some(3_000), None, Some(1_005), Some(0)]);
}

#[tokio::test(start_paused = true)]
async fn test_sse_comment_events() {
    let events = vec![SseEvent::new(json!(1)), SseEvent::new(json!(2))];
    let route = listed(events, Duration::from_millis(2_500), Arc::default()).config(SseConfig {
        keep_alive_ms: Some(1_000),
        keep_alive_text: Some("ping".to_string()),
        ..SseConfig::default()
    });

    let stream = read(router(route), None).await;

    assert_eq!(stream, ": ping\n\n: ping\n\ndata: 1\n\n: ping\n\n: ping\n\ndata: 2\n\n");
}

#[tokio::test]
async fn test_sse_connection_cleanup() {
    let disconnects = Arc::new(AtomicUsize::new(0));
    let events = vec![SseEvent::new(json!(1)); 3];
    let router = router(listed(events, Duration::ZERO, Arc::clone(&disconnects)));

    for connection in 1..=3 {
        read(router.clone(), None).await;

        let told = async {
            while disconnects.load(Ordering::SeqCst) < connection {
                sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(WAIT_LIMIT, told).await.expect("the producer is told");
        assert_eq!(disconnects.load(Ordering::SeqCst), connection);
    }
}

#[tokio::test]
async fn test_sse_event_with_multiple_data_lines() {
    let data = json!({"line1": "data line 1", "multiline": "this spans\nmultiple\r\nlines"});

    let received = stream(vec![with_id("id-1", data.clone())]).await;

    // JSON escapes the line breaks, so the event has one line of data.
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].data.len(), 1);
    assert_eq!(received[0].json(), data);
    assert_eq!(received[0].id.as_deref(), Some("id-1"));
}

#[tokio::test]
async fn test_sse_event_custom_event_type() {
    let types = ["user_update", "status_change", "notification"];
    let events = types
        .iter()
        .cycle()
        .take(9)
        .map(|event_type| SseEvent::with_type(*event_type, json!({})).expect("a valid type"))
        .collect();

    let received = stream(events).await;

    assert_eq!(received.len(), 9);
    for (event, expected) in received.iter().zip(types.iter().cycle()) {
        assert_eq!(event.event_type.as_deref(), Some(*expected));
    }
}

#[tokio::test]
async fn test_sse_large_event_data() {
    let numbers: Vec<u32> = (0..25_000).collect();
    let data = json!({"large_array": numbers, "metadata": {"size": "large"}});
    assert!(data.to_string().len() > 100_000);

    let received = stream(vec![SseEvent::new(data.clone())]).await;

    assert_eq!(received.len(), 1);
    assert_eq!(received[0].json(), data);
}

#[tokio::test]
async fn test_sse_producer_error() {
    let route = SseRoute::new("/events", |_: SseContext| {
        let events = futures::stream::iter([
            Ok(SseEvent::new(json!(1))),
            Ok(SseEvent::new(json!(2))),
            Err(StreamError::new("the source is gone")),
            Ok(SseEvent::new(json!(3))),
        ]);
        async move { Ok(EventStream::from_boxed(Box::pin(events))) }
    });

    let stream = read(router(route), None).await;

    assert_eq!(stream, "data: 1\n\ndata: 2\n\n");
}

#[tokio::test]
async fn test_sse_rapid_event_generation() {
    let received = stream((0..1_000).map(|index| SseEvent::new(json!(index))).collect()).await;

    let expected: Vec<Value> = (0..1_000).map(|index| json!(index)).collect();
    assert_eq!(received.iter().map(Received::json).collect::<Vec<_>>(), expected);
}

#[tokio::test]
async fn test_sse_event_data_integrity() {
    let sent = [
        json!({"unicode": "\u{1f680}\u{1f4a1}\u{1f525}", "text": "hello"}),
        json!({"null_value": null, "empty": {}}),
        json!({"nested": {"deep": {"data": [1, 2, 3]}}}),
    ];

    let received = stream(sent.iter().cloned().map(SseEvent::new).collect()).await;

    assert_eq!(received.iter().map(Received::json).collect::<Vec<_>>(), sent);
}
