//! A sink that does not return never holds up a request, and the events that find no room are counted.
//!
//! The sink is the subscriber of the process, so this test has a binary of its own.

#[path = "common/problems.rs"]
mod problems;

use axum::http::StatusCode;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::telemetry::log_sink::{self, LogLevel, LogRecord, LogSinkConfig, LogSinkError};
use spikard_http::{Error, Handler, HandlerResult, Method, RequestData, Route, ServerConfig};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Duration;

const WAIT_LIMIT: Duration = Duration::from_secs(10);
const QUEUE_CAPACITY: usize = 4;
const REQUESTS: u64 = 32;

struct FailingHandler;

impl Handler for FailingHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Err(Error::internal("the handler broke")) })
    }
}

#[tokio::test]
async fn a_blocked_sink_does_not_block_requests_and_the_dropped_events_are_counted() {
    let (started, first_record) = channel();
    let (gate, closed_gate) = channel::<()>();
    let sink = log_sink::install(
        LogSinkConfig::default()
            .with_min_level(LogLevel::Error)
            .with_queue_capacity(QUEUE_CAPACITY),
        move |_record: LogRecord| {
            let _ = started.send(());
            // ~keep Blocks until the test drops the gate, and returns at once from then on.
            let _ = closed_gate.recv();
        },
    )
    .expect("no other subscriber is installed in this test binary");
    assert!(matches!(
        log_sink::install(LogSinkConfig::default(), |_record: LogRecord| {}),
        Err(LogSinkError::SubscriberAlreadySet)
    ));

    let route = Route {
        method: Method::Get,
        path: "/fail".to_string(),
        handler_name: "fail".to_string(),
        ..Route::default()
    };
    let handler: Arc<dyn Handler> = Arc::new(FailingHandler);
    let router = build_router_with_handlers_and_config(vec![(route, handler)], ServerConfig::default(), Vec::new())
        .expect("router");
    let server = problems::server(router);
    let request = async || {
        let response = tokio::time::timeout(WAIT_LIMIT, async { server.get("/fail").await })
            .await
            .expect("the request waited for the sink");
        assert_eq!(response.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
    };

    // The first event occupies the sink, so the queue is empty when the other requests start.
    request().await;
    first_record
        .recv_timeout(WAIT_LIMIT)
        .expect("the sink received the first event");
    for _ in 1..REQUESTS {
        request().await;
    }

    let queued = QUEUE_CAPACITY as u64;
    assert_eq!(sink.dropped_events(), REQUESTS - 1 - queued);

    drop(gate);
    for _ in 0..QUEUE_CAPACITY {
        first_record
            .recv_timeout(WAIT_LIMIT)
            .expect("the queued events reach the sink");
    }
}

#[test]
fn a_queue_without_room_is_refused() {
    let config = LogSinkConfig::default().with_queue_capacity(0);

    assert!(matches!(
        log_sink::install(config, |_record: LogRecord| {}),
        Err(LogSinkError::ZeroCapacity)
    ));
}
