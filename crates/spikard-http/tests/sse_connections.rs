//! What a producer and its client can rely on while a server-sent events connection is open, and when it ends.
//!
//! The cases with a `probe` in `fixtures/sse.json` run here. Those with a client that goes away use a real server and a
//! TCP connection, because a client in the same process can hide that the server does not notice it.

#[path = "common/raw_http.rs"]
#[allow(dead_code, reason = "these tests serve with `Server::start`")]
mod raw_http;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, Response, StatusCode};
use http_body_util::BodyExt;
use raw_http::Connection;
use serde::Deserialize;
use serde_json::json;
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    Cancellation, EventStream, Server, ServerConfig, ServerHandle, SseConfig, SseContext, SseEvent, SseEventProducer,
    SseProducerFactory, SseRoute, StreamError,
};
use std::collections::VecDeque;
use std::future::pending;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::Barrier;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{sleep, timeout};
use tower::ServiceExt;

const FIXTURES: &str = include_str!("../../../fixtures/sse.json");
const WAIT_LIMIT: Duration = Duration::from_secs(10);
const REQUEST: &str = "GET /events HTTP/1.1\r\nHost: localhost\r\n\r\n";
const LAST_CHUNK: &str = "\r\n0\r\n\r\n";

#[derive(Deserialize)]
struct Case {
    id: String,
    probe: Option<Probe>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Probe {
    TwoClients {
        events: Vec<u32>,
    },
    Resume {
        path: String,
        last_event_id: String,
        data: Vec<String>,
    },
    Disconnect {
        within_ms: u64,
    },
    KeepAlive {
        config: SseConfig,
        silence_ms: u64,
        body: String,
    },
}

/// The cases that no e2e suite runs.
fn probes() -> Vec<(String, Probe)> {
    let cases: Vec<Case> = serde_json::from_str(FIXTURES).expect("valid fixtures");
    cases
        .into_iter()
        .filter_map(|case| Some((case.id, case.probe?)))
        .collect()
}

/// What happened to a producer, in order.
#[derive(Debug, PartialEq, Eq)]
enum Report {
    /// `on_disconnect` was called
    Disconnected {
        cancelled: bool,
    },
    Dropped,
}

/// What a [`Script`] does after its last event.
#[derive(Clone, Copy, Debug)]
enum Then {
    End,
    EndAfter(Duration),
    Panic,
    Wait,
}

/// Sends a list of events and reports how it ends.
struct Script {
    events: VecDeque<SseEvent>,
    then: Then,
    cancellation: Cancellation,
    reports: UnboundedSender<Report>,
}

impl SseEventProducer for Script {
    async fn next_event(&mut self) -> Option<SseEvent> {
        if let Some(event) = self.events.pop_front() {
            return Some(event);
        }
        match self.then {
            Then::End => None,
            Then::EndAfter(silence) => {
                sleep(silence).await;
                None
            }
            Then::Panic => panic!("the producer fails"),
            Then::Wait => pending().await,
        }
    }

    async fn on_disconnect(&mut self) {
        let cancelled = self.cancellation.is_cancelled();
        let _ = self.reports.send(Report::Disconnected { cancelled });
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        let _ = self.reports.send(Report::Dropped);
    }
}

/// Always has another event, and counts them.
struct Flood {
    produced: Arc<AtomicUsize>,
    script: Script,
}

impl SseEventProducer for Flood {
    async fn next_event(&mut self) -> Option<SseEvent> {
        let index = self.produced.fetch_add(1, Ordering::SeqCst);
        Some(SseEvent::new(json!(index)))
    }

    async fn on_disconnect(&mut self) {
        self.script.on_disconnect().await;
    }
}

fn numbers(numbers: &[u32]) -> Vec<SseEvent> {
    numbers.iter().map(|number| SseEvent::new(json!(number))).collect()
}

/// A route whose connections all send `events`.
fn scripted(events: Vec<SseEvent>, then: Then, reports: UnboundedSender<Report>) -> SseRoute<impl SseProducerFactory> {
    SseRoute::new("/events", move |context: SseContext| {
        let producer = Script {
            events: events.clone().into(),
            then,
            cancellation: context.cancellation().clone(),
            reports: reports.clone(),
        };
        async move { Ok(producer) }
    })
}

fn router(route: SseRoute<impl SseProducerFactory>) -> Router {
    let mut builder = RouterBuilder::new(ServerConfig::default());
    builder.sse(route);
    builder.build().expect("a valid application").into_router()
}

async fn start(shutdown_timeout_ms: Option<u64>, route: SseRoute<impl SseProducerFactory>) -> ServerHandle {
    let mut builder = RouterBuilder::new(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        shutdown_timeout_ms,
        ..ServerConfig::default()
    });
    builder.sse(route);
    Server::start(builder.build().expect("a valid application"))
        .await
        .expect("a free port")
}

async fn get(router: Router, path: &str, last_event_id: Option<&str>) -> Response<Body> {
    let mut request = Request::get(path);
    if let Some(id) = last_event_id {
        request = request.header("last-event-id", id);
    }
    let request = request.body(Body::empty()).expect("a valid request");
    let response = router.oneshot(request).await.expect("the router is infallible");
    assert_eq!(response.status(), StatusCode::OK);
    response
}

async fn read_all(response: Response<Body>) -> String {
    let body = timeout(WAIT_LIMIT * 10, to_bytes(response.into_body(), usize::MAX))
        .await
        .expect("the stream ends in time")
        .expect("the stream ends without an error");
    String::from_utf8(body.to_vec()).expect("a text stream")
}

/// The data of each event, as it is on the wire.
fn data(stream: &str) -> Vec<&str> {
    stream.lines().filter_map(|line| line.strip_prefix("data: ")).collect()
}

async fn next<T: Send>(receiver: &mut UnboundedReceiver<T>, limit: Duration) -> T {
    timeout(limit, receiver.recv())
        .await
        .expect("a report in time")
        .expect("a report")
}

/// The producer was told once, after the cancellation of its connection, and then dropped.
async fn assert_told_once(reports: &mut UnboundedReceiver<Report>, limit: Duration, case: &str) {
    assert_eq!(
        next(reports, limit).await,
        Report::Disconnected { cancelled: true },
        "{case}"
    );
    assert_eq!(next(reports, limit).await, Report::Dropped, "{case}");
}

#[tokio::test]
async fn two_clients_each_receive_1_2_3() {
    let mut runs = 0;
    for (id, probe) in probes() {
        let Probe::TwoClients { events } = probe else {
            continue;
        };
        runs += 1;
        let (reports, _received) = unbounded_channel();
        let expected: Vec<String> = events.iter().map(ToString::to_string).collect();
        // Neither connection starts before the other one is there.
        let both_connected = Arc::new(Barrier::new(2));
        let route = SseRoute::new("/events", move |context: SseContext| {
            let both_connected = Arc::clone(&both_connected);
            let producer = Script {
                events: numbers(&events).into(),
                then: Then::End,
                cancellation: context.cancellation().clone(),
                reports: reports.clone(),
            };
            async move {
                both_connected.wait().await;
                Ok(producer)
            }
        });
        let server = start(None, route).await;

        let (mut first, mut second) = tokio::join!(
            Connection::open(server.local_addr(), REQUEST),
            Connection::open(server.local_addr(), REQUEST),
        );

        for client in [&mut first, &mut second] {
            assert_eq!(client.status(), "200", "{id}");
            client.read_until(LAST_CHUNK).await;
            assert_eq!(data(&client.received), expected, "{id}");
        }
    }
    assert_eq!(runs, 1);
}

#[tokio::test]
async fn a_client_that_connects_again_gets_only_what_it_missed() {
    let mut runs = 0;
    for (id, probe) in probes() {
        let Probe::Resume {
            path,
            last_event_id,
            data: expected,
        } = probe
        else {
            continue;
        };
        runs += 1;
        let (reports, _received) = unbounded_channel();
        let route = SseRoute::new("/events", move |context: SseContext| {
            let seen: u32 = context.last_event_id().map_or(0, |id| id.parse().expect("a number"));
            let room = context.request().query()["room"].as_str().expect("a room").to_string();
            let events = (seen + 1..=3)
                .map(|number| {
                    SseEvent::new(json!(format!("{room} {number}")))
                        .with_id(number.to_string())
                        .expect("a valid ID")
                })
                .collect();
            let producer = Script {
                events,
                then: Then::End,
                cancellation: context.cancellation().clone(),
                reports: reports.clone(),
            };
            async move { Ok(producer) }
        });
        let router = router(route);

        let first = read_all(get(router.clone(), &path, None).await).await;
        let again = read_all(get(router, &path, Some(&last_event_id)).await).await;

        assert_eq!(data(&first), ["\"blue 1\"", "\"blue 2\"", "\"blue 3\""], "{id}");
        let expected: Vec<String> = expected.iter().map(|text| json!(text).to_string()).collect();
        assert_eq!(data(&again), expected, "{id}");
    }
    assert_eq!(runs, 1);
}

#[tokio::test]
async fn on_disconnect_fires_when_client_drops() {
    let mut runs = 0;
    for (id, probe) in probes() {
        let Probe::Disconnect { within_ms } = probe else {
            continue;
        };
        runs += 1;
        let (reports, mut received) = unbounded_channel();
        let server = start(None, scripted(numbers(&[1]), Then::Wait, reports)).await;
        let mut client = Connection::open(server.local_addr(), REQUEST).await;
        client.read_until("data: 1").await;
        assert!(received.try_recv().is_err(), "{id}: the client is still there");

        drop(client);

        assert_told_once(&mut received, Duration::from_millis(within_ms), &id).await;
    }
    assert_eq!(runs, 1);
}

#[tokio::test]
async fn a_task_that_waits_for_the_cancellation_ends_when_the_client_drops() {
    let (release_sender, mut releases) = unbounded_channel();
    let (reports, _received) = unbounded_channel();
    let route = SseRoute::new("/events", move |context: SseContext| {
        let cancelled = context.cancellation().cancelled();
        let release_sender = release_sender.clone();
        tokio::spawn(async move {
            cancelled.await;
            let _ = release_sender.send(());
        });
        let producer = Script {
            events: numbers(&[1]).into(),
            then: Then::Wait,
            cancellation: context.cancellation().clone(),
            reports: reports.clone(),
        };
        async move { Ok(producer) }
    });
    let server = start(None, route).await;
    let mut client = Connection::open(server.local_addr(), REQUEST).await;
    client.read_until("data: 1").await;
    assert!(releases.try_recv().is_err(), "the client is still there");

    drop(client);

    next(&mut releases, WAIT_LIMIT).await;
}

#[tokio::test]
async fn a_producer_learns_that_the_server_aborts_its_connections() {
    let (reports, mut received) = unbounded_channel();
    let server = start(Some(300), scripted(numbers(&[1]), Then::Wait, reports)).await;
    let mut client = Connection::open(server.local_addr(), REQUEST).await;
    client.read_until("data: 1").await;

    server.stop();

    assert_told_once(&mut received, WAIT_LIMIT, "abort").await;
}

#[tokio::test]
async fn a_producer_that_ends_or_panics_is_told_once() {
    for then in [Then::End, Then::Panic] {
        let (reports, mut received) = unbounded_channel();
        let response = get(router(scripted(numbers(&[1, 2]), then, reports)), "/events", None).await;

        let body = read_all(response).await;

        assert_eq!(body, "data: 1\n\ndata: 2\n\n", "{then:?}");
        assert_told_once(&mut received, WAIT_LIMIT, &format!("{then:?}")).await;
    }
}

#[tokio::test(start_paused = true)]
async fn keep_alive_comments_follow_the_configuration() {
    let mut runs = 0;
    for (id, probe) in probes() {
        let Probe::KeepAlive {
            config,
            silence_ms,
            body: expected,
        } = probe
        else {
            continue;
        };
        runs += 1;
        let (reports, _received) = unbounded_channel();
        let silence = Then::EndAfter(Duration::from_millis(silence_ms));
        let route = scripted(Vec::new(), silence, reports).config(config);

        let body = read_all(get(router(route), "/events", None).await).await;

        assert_eq!(body, expected, "{id}");
    }
    assert_eq!(runs, 2);
}

#[tokio::test]
async fn an_event_with_all_fields_has_this_wire_format() {
    let (reports, _received) = unbounded_channel();
    let event = SseEvent::with_type("update", json!({"text": "a\nb"}))
        .expect("a valid type")
        .with_id("7")
        .expect("a valid ID")
        .with_retry(Duration::from_secs(3));

    let response = get(router(scripted(vec![event], Then::End, reports)), "/events", None).await;

    let header = |headers: &HeaderMap, name: &str| headers.get(name).map(|value| value.as_bytes().to_vec());
    assert_eq!(
        header(response.headers(), "content-type"),
        Some(b"text/event-stream".to_vec())
    );
    assert_eq!(header(response.headers(), "cache-control"), Some(b"no-cache".to_vec()));
    assert_eq!(
        read_all(response).await,
        "data: {\"text\":\"a\\nb\"}\nevent: update\nid: 7\nretry: 3000\n\n"
    );
}

/// The clock is paused, so a sleep ends only when no task can go on.
#[tokio::test(start_paused = true)]
async fn a_client_that_does_not_read_holds_its_producer_back() {
    const SETTLE: Duration = Duration::from_millis(10);
    let (reports, mut received) = unbounded_channel();
    let produced = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&produced);
    let route = SseRoute::new("/events", move |context: SseContext| {
        let flood = Flood {
            produced: Arc::clone(&count),
            script: Script {
                events: VecDeque::new(),
                then: Then::End,
                cancellation: context.cancellation().clone(),
                reports: reports.clone(),
            },
        };
        async move { Ok(flood) }
    })
    .config(SseConfig {
        buffer: Some(4),
        ..SseConfig::default()
    });

    let mut response = get(router(route), "/events", None).await;
    sleep(SETTLE).await;
    // Four events are in the buffer, and the producer waits with the fifth.
    assert_eq!(produced.load(Ordering::SeqCst), 5);

    let frame = response.body_mut().frame().await.expect("a frame").expect("no error");
    assert_eq!(frame.into_data().expect("data").as_ref(), b"data: 0\n\n");
    sleep(SETTLE).await;
    assert_eq!(produced.load(Ordering::SeqCst), 6);

    // A producer that waits for room is told too.
    drop(response);
    assert_told_once(&mut received, WAIT_LIMIT, "full buffer").await;
    assert_eq!(produced.load(Ordering::SeqCst), 6);
}

#[tokio::test]
async fn an_event_stream_is_a_producer_and_keeps_its_error_from_the_client() {
    let route = SseRoute::new("/events", |_: SseContext| {
        let (sender, stream) = EventStream::channel(NonZeroUsize::MIN);
        tokio::spawn(async move {
            for event in numbers(&[1, 2, 3]) {
                sender.send(event).await.expect("the client is there");
            }
            sender.fail(StreamError::new("internal detail"));
        });
        async move { Ok(stream) }
    });

    let body = read_all(get(router(route), "/events", None).await).await;

    assert_eq!(body, "data: 1\n\ndata: 2\n\ndata: 3\n\n");
}
