//! An SSE route refuses a connection over its maximum.

#[path = "common/problems.rs"]
mod problems;

#[path = "common/raw_http.rs"]
mod raw_http;

use axum::Router;
use raw_http::{Connection, open_until, serve};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    Error, ServerConfig, SseConfig, SseContext, SseEvent, SseEventProducer, SseProducerFactory, SseRoute,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const REQUEST: &str = "GET /events HTTP/1.1\r\nHost: localhost\r\n\r\n";

/// Sends events without an end, or ends at once.
struct Ticker {
    endless: bool,
}

impl SseEventProducer for Ticker {
    async fn next_event(&mut self) -> Option<SseEvent> {
        tokio::time::sleep(Duration::from_millis(10)).await;
        self.endless.then(|| SseEvent::new(serde_json::json!({"tick": true})))
    }
}

fn ticker(path: &'static str, endless: bool) -> SseRoute<impl SseProducerFactory> {
    SseRoute::new(path, move |_: SseContext| async move { Ok(Ticker { endless }) })
}

fn at_most(max_connections: u32) -> SseConfig {
    SseConfig {
        max_connections: Some(max_connections),
        ..SseConfig::default()
    }
}

fn server_with(sse: SseConfig) -> ServerConfig {
    ServerConfig {
        sse,
        ..ServerConfig::default()
    }
}

fn build<F: SseProducerFactory>(config: ServerConfig, route: SseRoute<F>) -> Router {
    let mut builder = RouterBuilder::new(config);
    builder.sse(route);
    builder.build().expect("a valid application").into_router()
}

/// An application whose server settings hold the maximum.
fn router(endless: bool, max_connections: u32) -> Router {
    build(server_with(at_most(max_connections)), ticker("/events", endless))
}

#[tokio::test]
async fn a_connection_over_the_maximum_gets_503() {
    let address = serve(problems::checked(router(true, 2))).await;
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
    let address = serve(problems::checked(router(true, 1))).await;
    let first = Connection::open(address, REQUEST).await;
    assert_eq!(first.status(), "200");
    assert_eq!(Connection::open(address, REQUEST).await.status(), "503");

    drop(first);

    open_until(address, REQUEST, "200").await;
}

#[tokio::test]
async fn a_stream_that_ends_gives_its_place_back() {
    let address = serve(problems::checked(router(false, 1))).await;
    let mut first = Connection::open(address, REQUEST).await;
    assert_eq!(first.status(), "200");
    first.read_until("\r\n0\r\n\r\n").await;

    open_until(address, REQUEST, "200").await;
}

#[tokio::test]
async fn zero_turns_the_maximum_off() {
    let address = serve(problems::checked(router(true, 0))).await;
    let mut open = Vec::new();
    for _ in 0..3 {
        let connection = Connection::open(address, REQUEST).await;
        assert_eq!(connection.status(), "200");
        open.push(connection);
    }
    drop(open);
}

#[tokio::test]
async fn the_maximum_of_a_route_replaces_the_one_of_the_server() {
    let route = ticker("/events", true).config(at_most(2));
    let address = serve(problems::checked(build(server_with(at_most(1)), route))).await;

    let first = Connection::open(address, REQUEST).await;
    let second = Connection::open(address, REQUEST).await;
    let refused = Connection::open(address, REQUEST).await;

    assert_eq!(
        [first.status(), second.status(), refused.status()],
        ["200", "200", "503"]
    );
}

#[tokio::test]
async fn each_route_counts_its_own_connections() {
    let mut builder = RouterBuilder::new(server_with(at_most(1)));
    builder.sse(ticker("/events", true)).sse(ticker("/others", true));
    let address = serve(problems::checked(
        builder.build().expect("a valid application").into_router(),
    ))
    .await;

    let first = Connection::open(address, REQUEST).await;
    let refused = Connection::open(address, REQUEST).await;
    let other = Connection::open(address, &REQUEST.replace("/events", "/others")).await;

    assert_eq!(
        [first.status(), refused.status(), other.status()],
        ["200", "503", "200"]
    );
}

#[tokio::test]
async fn a_connection_over_the_maximum_does_not_reach_the_factory() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let route = SseRoute::new("/events", move |_: SseContext| {
        counter.fetch_add(1, Ordering::SeqCst);
        async { Ok(Ticker { endless: true }) }
    });
    let address = serve(problems::checked(build(server_with(at_most(1)), route))).await;

    let accepted = Connection::open(address, REQUEST).await;
    let refused = Connection::open(address, REQUEST).await;

    assert_eq!([accepted.status(), refused.status()], ["200", "503"]);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_connection_that_the_factory_refuses_gives_its_place_back() {
    let route = SseRoute::new("/events", |_: SseContext| async {
        Err::<Ticker, _>(Error::BadRequest {
            detail: "no such feed".to_string(),
        })
    });
    let address = serve(problems::checked(build(server_with(at_most(1)), route))).await;

    for _ in 0..3 {
        let refused = Connection::open(address, REQUEST).await;
        assert_eq!(refused.status(), "400", "{}", refused.received);
    }
}
