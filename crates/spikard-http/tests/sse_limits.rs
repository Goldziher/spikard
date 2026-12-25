//! An SSE route refuses a connection over its maximum.

#[path = "common/raw_http.rs"]
mod raw_http;

use axum::Router;
use axum::routing::get;
use raw_http::{Connection, open_until, serve};
use spikard_http::{SseConfig, SseEvent, SseEventProducer, SseState, sse_handler};
use std::time::Duration;

const REQUEST: &str = "GET /events HTTP/1.1\r\nHost: localhost\r\n\r\n";

/// Sends events without an end, or ends at once.
struct Ticker {
    endless: bool,
}

impl SseEventProducer for Ticker {
    async fn next_event(&self) -> Option<SseEvent> {
        tokio::time::sleep(Duration::from_millis(10)).await;
        self.endless.then(|| SseEvent::new(serde_json::json!({"tick": true})))
    }
}

fn router(endless: bool, max_connections: Option<u32>) -> Router {
    let state = SseState::new(Ticker { endless }).with_config(&SseConfig { max_connections });
    Router::new()
        .route("/events", get(sse_handler::<Ticker>))
        .with_state(state)
}

#[tokio::test]
async fn a_connection_over_the_maximum_gets_503() {
    let address = serve(router(true, Some(2))).await;
    let mut open = Vec::new();
    for _ in 0..2 {
        let mut connection = Connection::open(address, REQUEST).await;
        assert_eq!(connection.status(), "200");
        connection.read_until("data: {\"tick\":true}").await;
        open.push(connection);
    }

    let mut refused = Connection::open(address, REQUEST).await;

    assert_eq!(refused.status(), "503");
    refused.read_until("\"code\":\"too_many_connections\"").await;
    let received = refused.received.to_ascii_lowercase();
    assert!(received.contains("\r\nretry-after: 5\r\n"), "{received}");
    assert!(
        received.contains("content-type: application/problem+json"),
        "{received}"
    );
    drop(open);
}

#[tokio::test]
async fn a_client_that_disconnects_gives_its_place_back() {
    let address = serve(router(true, Some(1))).await;
    let first = Connection::open(address, REQUEST).await;
    assert_eq!(first.status(), "200");
    assert_eq!(Connection::open(address, REQUEST).await.status(), "503");

    drop(first);

    open_until(address, REQUEST, "200").await;
}

#[tokio::test]
async fn a_stream_that_ends_gives_its_place_back() {
    let address = serve(router(false, Some(1))).await;
    let mut first = Connection::open(address, REQUEST).await;
    assert_eq!(first.status(), "200");
    first.read_until("\r\n0\r\n\r\n").await;

    open_until(address, REQUEST, "200").await;
}

#[tokio::test]
async fn zero_turns_the_maximum_off() {
    let address = serve(router(true, Some(0))).await;
    let mut open = Vec::new();
    for _ in 0..3 {
        let connection = Connection::open(address, REQUEST).await;
        assert_eq!(connection.status(), "200");
        open.push(connection);
    }
    drop(open);
}
