//! A log sink receives the events of the server, down to its level.
//!
//! The sink is the subscriber of the process, so the tests share one and each finds its own events. The queue of a slow
//! sink is tested in `log_sink_slow.rs`, which needs a sink of its own.

#[path = "common/problems.rs"]
mod problems;

use axum::http::StatusCode;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::telemetry::log_sink::{self, LogLevel, LogRecord, LogSinkConfig};
use spikard_http::{Error, Handler, HandlerResult, Method, RequestData, Route, ServerConfig};
use std::future::Future;
use std::pin::Pin;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

const WAIT_LIMIT: Duration = Duration::from_secs(10);

/// Every record that the sink received so far, and the queue that they come from.
struct Sink {
    incoming: Receiver<LogRecord>,
    received: Vec<LogRecord>,
}

impl Sink {
    /// Wait until a record matches and return it. Records come in the order in which one thread emitted them.
    fn wait_for(&mut self, matches: impl Fn(&LogRecord) -> bool) -> LogRecord {
        loop {
            if let Some(record) = self.received.iter().find(|record| matches(record)) {
                return record.clone();
            }
            let record = self
                .incoming
                .recv_timeout(WAIT_LIMIT)
                .expect("the expected event did not reach the sink in time");
            self.received.push(record);
        }
    }
}

static SINK: LazyLock<Mutex<Sink>> = LazyLock::new(|| {
    let (sender, incoming) = channel();
    log_sink::install(
        LogSinkConfig::default().with_min_level(LogLevel::Warn),
        move |record: LogRecord| {
            // ~keep The receiver lives as long as the process.
            let _ = sender.send(record);
        },
    )
    .expect("no other subscriber is installed in this test binary");
    Mutex::new(Sink {
        incoming,
        received: Vec::new(),
    })
});

struct FailingHandler;

impl Handler for FailingHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Err(Error::internal("the handler broke")) })
    }
}

#[tokio::test]
async fn a_handler_failure_reaches_the_sink_with_the_problem_code_and_the_request_id() {
    LazyLock::force(&SINK);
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

    let response = server.get("/fail").await;

    assert_eq!(response.status_code(), StatusCode::INTERNAL_SERVER_ERROR);
    let record = SINK
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .wait_for(|record| record.message == "request failed");
    assert_eq!(record.level, LogLevel::Error);
    let request_id = response.header("x-request-id");
    assert_eq!(record.request_id.as_deref(), request_id.to_str().ok());
    assert_eq!(
        record.fields.get("code").map(String::as_str),
        Some("internal_server_error")
    );
    assert!(record.target.starts_with("spikard_http"), "{record:?}");
}

#[test]
fn events_below_the_level_never_reach_the_sink() {
    LazyLock::force(&SINK);

    assert!(!tracing::enabled!(target: "spikard::log_sink_test", tracing::Level::INFO));
    tracing::info!(target: "spikard::log_sink_test", "too quiet");
    tracing::debug!(target: "spikard::log_sink_test", "too quiet");
    tracing::error!(target: "another_crate", "not of Spikard");
    tracing::warn!(target: "spikard::log_sink_test", attempt = 2, "loud enough");

    let mut sink = SINK.lock().unwrap_or_else(PoisonError::into_inner);
    let record = sink.wait_for(|record| record.message == "loud enough");
    assert_eq!(record.level, LogLevel::Warn);
    assert_eq!(record.fields.get("attempt").map(String::as_str), Some("2"));
    assert_eq!(record.request_id, None);
    assert!(
        sink.received.iter().all(
            |record| matches!(record.level, LogLevel::Error | LogLevel::Warn) && record.message != "not of Spikard"
        ),
        "{:?}",
        sink.received
    );
    drop(sink);
}
