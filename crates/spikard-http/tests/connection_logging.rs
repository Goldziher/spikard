//! Opening and closing a streaming connection logs at `debug`, never at `info`.
//!
//! The two tests share one global subscriber. Neither kind of connection may log at `info`, so
//! the assertion holds however the tests interleave.

#[path = "common/log_capture.rs"]
mod log_capture;

use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use log_capture::{CapturedEvent, CapturedLogs};
use serde_json::json;
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    Error, ServerConfig, SseContext, SseEvent, SseEventProducer, SseRoute, WebSocketContext, WebSocketHandler,
    WebSocketPayload, WebSocketRoute, WebSocketSender,
};
use std::sync::LazyLock;
use tower::ServiceExt;
use tracing::Level;

static LOGS: LazyLock<CapturedLogs> = LazyLock::new(CapturedLogs::install_globally);

struct OneEventProducer {
    sent: bool,
}

impl SseEventProducer for OneEventProducer {
    async fn next_event(&mut self) -> Option<SseEvent> {
        let already_sent = std::mem::replace(&mut self.sent, true);
        (!already_sent).then(|| SseEvent::new(json!({ "count": 1 })))
    }
}

struct EchoHandler;

impl WebSocketHandler for EchoHandler {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        socket.send(message).await.map_err(Error::internal)
    }
}

fn assert_no_info_event(events: &[CapturedEvent]) {
    let info: Vec<&CapturedEvent> = events.iter().filter(|event| event.level == Level::INFO).collect();
    assert!(info.is_empty(), "connections logged at info: {info:?}");
}

#[tokio::test]
async fn sse_connection_logs_no_info_event() {
    let logs = &*LOGS;
    let mut builder = RouterBuilder::new(ServerConfig::default());
    builder.sse(SseRoute::new("/events", |_: SseContext| async {
        Ok(OneEventProducer { sent: false })
    }));
    let app = builder.build().expect("a valid application").into_router();

    let response = app
        .oneshot(Request::builder().uri("/events").body(Body::empty()).expect("request"))
        .await
        .expect("response");
    let body = response.into_body().collect().await.expect("body").to_bytes();
    assert_eq!(body.as_ref(), b"data: {\"count\":1}\n\n");

    let connected = logs.wait_for(|event| event.has_message("SSE client connected")).await;
    let ended = logs.wait_for(|event| event.has_message("SSE stream ended")).await;
    assert_eq!(connected.level, Level::DEBUG);
    assert_eq!(ended.level, Level::DEBUG);
    assert_no_info_event(&logs.events());
}

#[tokio::test]
async fn websocket_connection_logs_no_info_event() {
    let logs = &*LOGS;
    let mut builder = RouterBuilder::new(ServerConfig::default());
    builder.websocket(WebSocketRoute::new("/ws", |_: WebSocketContext| async {
        Ok(EchoHandler)
    }));
    let app = builder.build().expect("a valid application").into_router();
    let server = axum_test::TestServer::new_with_config(
        app,
        axum_test::TestServerConfig {
            transport: Some(axum_test::Transport::HttpRandomPort),
            ..axum_test::TestServerConfig::default()
        },
    );

    let socket = server.get_websocket("/ws").await.into_websocket().await;
    socket.close().await;

    let connected = logs
        .wait_for(|event| event.has_message("WebSocket client connected"))
        .await;
    let disconnected = logs
        .wait_for(|event| event.has_message("WebSocket client disconnected"))
        .await;
    assert_eq!(connected.level, Level::DEBUG);
    assert_eq!(disconnected.level, Level::DEBUG);
    assert_no_info_event(&logs.events());
}
