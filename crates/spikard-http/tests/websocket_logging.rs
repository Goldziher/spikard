//! WebSocket logs describe frames by kind and size and never carry their content.
//!
//! This binary installs one global subscriber, so it holds a single test.

#[path = "common/log_capture.rs"]
mod log_capture;
#[path = "common/websocket.rs"]
mod websocket;

use axum_test::{TestWebSocket, WsMessage};
use log_capture::{CapturedEvent, CapturedLogs};
use serde_json::{Value, json};
use spikard_http::__private::RouterBuilder;
use spikard_http::{MessageFormat, ServerConfig, WebSocketContext, WebSocketRoute};
use tracing::Level;
use tungstenite::protocol::frame::{
    CloseFrame, Frame,
    coding::{CloseCode, Data, OpCode},
};
use websocket::Echo;

const SENTINEL: &str = "SENTINEL-7f3a9c";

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

/// Send a fragmented text message that ends inside a character.
///
/// The server's WebSocket library quotes the bytes of the cut-off character in its error.
async fn send_text_cut_inside_a_character(socket: &mut TestWebSocket) {
    let mut start = SENTINEL.as_bytes().to_vec();
    start.extend_from_slice(&"\u{20ac}".as_bytes()[..2]);
    for frame in [
        Frame::message(start, OpCode::Data(Data::Text), false),
        Frame::message(Vec::new(), OpCode::Data(Data::Continue), true),
    ] {
        socket.send_message(WsMessage::Frame(frame)).await;
    }
}

#[tokio::test]
async fn frame_event_has_size_and_no_payload() {
    let logs = CapturedLogs::install_globally();
    let mut builder = RouterBuilder::new(ServerConfig::default());
    builder
        .websocket(WebSocketRoute::new("/ws", |_: WebSocketContext| async { Ok(Echo) }))
        .websocket(WebSocketRoute::new("/json", |_: WebSocketContext| async { Ok(Echo) }).format(MessageFormat::Json));
    let app = builder.build().expect("valid routes").into_router();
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
    let mut json_socket = server.get_websocket("/json").await.into_websocket().await;
    json_socket.send_text(&invalid_json).await;
    let reply: Value = json_socket.receive_json().await;
    assert_eq!(reply["code"], "bad_request");
    assert!(!reply.to_string().contains(SENTINEL), "{reply}");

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

    let mut invalid_utf8_socket = server.get_websocket("/ws").await.into_websocket().await;
    send_text_cut_inside_a_character(&mut invalid_utf8_socket).await;
    let failed = logs.wait_for(|event| event.has_message("WebSocket error")).await;

    assert_eq!(failed.level, Level::ERROR);
    assert_eq!(failed.field("error"), Some("UTF-8 encoding error"));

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
