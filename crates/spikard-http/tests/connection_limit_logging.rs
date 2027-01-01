//! A connection over the maximum of a route is not logged as a failure of the server.

#[path = "common/log_capture.rs"]
mod log_capture;
#[path = "common/problems.rs"]
mod problems;
#[path = "common/raw_http.rs"]
#[allow(dead_code, reason = "no test here repeats a request")]
mod raw_http;

use log_capture::CapturedLogs;
use raw_http::{Connection, serve};
use spikard_http::__private::RouterBuilder;
use spikard_http::{ServerConfig, SseConfig, SseContext, SseEvent, SseEventProducer, SseRoute};
use tracing::Level;

const REQUEST: &str = "GET /events HTTP/1.1\r\nHost: localhost\r\n\r\n";

/// Stays open and sends nothing.
struct Silent;

impl SseEventProducer for Silent {
    async fn next_event(&mut self) -> Option<SseEvent> {
        std::future::pending().await
    }
}

#[tokio::test]
async fn a_connection_over_the_maximum_is_logged_as_a_warning() {
    let logs = CapturedLogs::install_globally();
    let mut builder = RouterBuilder::new(ServerConfig {
        sse: SseConfig {
            max_connections: Some(1),
            ..SseConfig::default()
        },
        ..ServerConfig::default()
    });
    builder.sse(SseRoute::new("/events", |_: SseContext| async { Ok(Silent) }));
    let router = builder.build().expect("a valid application").into_router();
    let address = serve(problems::checked(router)).await;
    let first = Connection::open(address, REQUEST).await;
    assert_eq!(first.status(), "200");

    let mut refused = Connection::open(address, REQUEST).await;

    assert_eq!(refused.status(), "503");
    refused.read_until("\"code\":\"too_many_connections\"").await;
    let event = logs
        .wait_for(|event| event.field("code") == Some("too_many_connections"))
        .await;
    assert_eq!(event.level, Level::WARN);
    let errors: Vec<_> = logs
        .events()
        .into_iter()
        .filter(|event| event.level == Level::ERROR)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    drop(first);
}
