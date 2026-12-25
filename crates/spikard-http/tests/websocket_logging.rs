//! WebSocket logs describe frames by kind and size and never carry their content.
//!
//! This binary installs one global subscriber, so it holds a single test.

#[path = "common/log_capture.rs"]
mod log_capture;

use axum::routing::get;
use axum_test::WsMessage;
use log_capture::{CapturedEvent, CapturedLogs};
use serde_json::{Value, json};
use spikard_http::{WebSocketHandler, WebSocketState, websocket_handler};
use tracing::Level;
use tungstenite::protocol::frame::{CloseFrame, coding::CloseCode};

const SENTINEL: &str = "SENTINEL-7f3a9c";

struct EchoHandler;

impl WebSocketHandler for EchoHandler {
    async fn handle_message(&self, message: Value) -> Option<Value> {
        Some(message)
    }
}

fn count_frames(events: &[CapturedEvent], message: &str, kind: &str, size: usize) -> usize {
    let size = size.to_string();
    events
        .iter()
        .filter(|event| {
            event.level == Level::TRACE
                && event.has_message(message)
                && event.field("websocket.frame.kind") == Some(kind)
                && event.field("websocket.frame.size") == Some(size.as_str())
        })
        .count()
}

#[tokio::test]
async fn frame_event_has_size_and_no_payload() {
    let logs = CapturedLogs::install_globally();
    let app = axum::Router::new()
        .route("/ws", get(websocket_handler::<EchoHandler>))
        .with_state(WebSocketState::new(EchoHandler));
    let server = axum_test::TestServer::new_with_config(
        app,
        axum_test::TestServerConfig {
            transport: Some(axum_test::Transport::HttpRandomPort),
            ..axum_test::TestServerConfig::default()
        },
    );
    let mut socket = server.get_websocket("/ws").await.into_websocket().await;

    let text = json!({ "secret": SENTINEL }).to_string();
    socket.send_text(&text).await;
    assert_eq!(socket.receive_text().await, text);

    let binary = format!("binary {SENTINEL}").into_bytes();
    socket.send_message(WsMessage::Binary(binary.clone().into())).await;
    assert_eq!(socket.receive_bytes().await.as_ref(), binary.as_slice());

    let invalid_json = format!("{{ not json {SENTINEL}");
    socket.send_text(&invalid_json).await;
    let reply: Value = socket.receive_json().await;
    assert_eq!(reply, json!({ "type": "error", "message": "Invalid JSON" }));

    socket
        .send_message(WsMessage::Close(Some(CloseFrame {
            code: CloseCode::Normal,
            reason: SENTINEL.into(),
        })))
        .await;
    let closed = logs
        .wait_for(|event| event.has_message("WebSocket client closed the connection"))
        .await;

    assert_eq!(closed.field("websocket.close.code"), Some("1000"));
    assert_eq!(
        closed.field("websocket.close.reason_size"),
        Some(SENTINEL.len().to_string().as_str())
    );

    let events = logs.events();
    assert_eq!(count_frames(&events, "WebSocket frame received", "text", text.len()), 1);
    assert_eq!(count_frames(&events, "WebSocket frame sent", "text", text.len()), 1);
    assert_eq!(
        count_frames(&events, "WebSocket frame received", "binary", binary.len()),
        1
    );
    assert_eq!(count_frames(&events, "WebSocket frame sent", "binary", binary.len()), 1);
    assert_eq!(
        count_frames(&events, "WebSocket frame received", "text", invalid_json.len()),
        1
    );

    let leaking: Vec<&CapturedEvent> = events
        .iter()
        .filter(|event| event.fields.values().any(|value| value.contains(SENTINEL)))
        .collect();
    assert!(leaking.is_empty(), "events carry frame content: {leaking:?}");
}
