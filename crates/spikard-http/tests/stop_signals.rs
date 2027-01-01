//! `Server::run` stops on the first signal and aborts the open connections on the second one.
//!
//! A signal reaches the whole process, so this binary holds a single test. Windows has no such signals.
#![cfg(unix)]

#[path = "common/log_capture.rs"]
mod log_capture;
#[path = "common/raw_http.rs"]
#[allow(dead_code, reason = "this test serves with `Server::run`")]
mod raw_http;

use log_capture::CapturedLogs;
use raw_http::Connection;
use spikard_http::__private::RouterBuilder;
use spikard_http::{Server, ServerConfig, ServerError, SseContext, SseEvent, SseEventProducer, SseRoute};
use std::net::SocketAddr;
use std::process::Command;
use std::time::Duration;

const WAIT_LIMIT: Duration = Duration::from_secs(10);

struct Ticker;

impl SseEventProducer for Ticker {
    async fn next_event(&mut self) -> Option<SseEvent> {
        tokio::time::sleep(Duration::from_millis(10)).await;
        Some(SseEvent::new(serde_json::json!({"tick": true})))
    }
}

fn send_to_this_process(signal: &str) {
    let command = format!("kill -s {signal} {}", std::process::id());
    let status = Command::new("sh").args(["-c", &command]).status().expect("a shell");
    assert!(status.success(), "{command}");
}

#[tokio::test]
async fn the_first_signal_stops_the_server_and_the_second_aborts_it() {
    let logs = CapturedLogs::install_globally();
    let mut builder = RouterBuilder::new(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        // Only a signal can end the stream.
        shutdown_timeout_ms: Some(0),
        ..ServerConfig::default()
    });
    builder.sse(SseRoute::new("/events", |_: SseContext| async { Ok(Ticker) }));
    let server = tokio::spawn(Server::run(builder.build().expect("a valid application")));
    let started = logs.wait_for(|event| event.has_message("server started")).await;
    let port: u16 = started
        .field("server.port")
        .and_then(|port| port.parse().ok())
        .expect("server.port is a port number");
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let request = "GET /events HTTP/1.1\r\nHost: localhost\r\n\r\n";
    let mut events = Connection::open(address, request).await;
    assert_eq!(events.status(), "200");

    send_to_this_process("INT");
    let stopping = logs.wait_for(|event| event.has_message("stopping the server")).await;
    assert_eq!(stopping.field("signal"), Some("SIGINT"));
    events.received.clear();
    events.read_until("data: {\"tick\":true}").await;
    assert!(!server.is_finished());

    send_to_this_process("TERM");
    let error = tokio::time::timeout(WAIT_LIMIT, server)
        .await
        .expect("the second signal ends the server")
        .expect("the server does not panic")
        .expect_err("a connection was open");

    assert!(
        matches!(error, ServerError::DrainTimeout { aborted_connections: 1 }),
        "{error:?}"
    );
}
