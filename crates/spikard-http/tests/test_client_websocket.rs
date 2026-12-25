#[path = "common/websocket.rs"]
mod websocket;

use axum::routing::get;
use axum_test::TestServer;
use spikard_http::testing::{WebSocketMessage, connect_websocket};
use spikard_http::{CloseFrame as ReceivedClose, CloseReason, ServerConfig, WebSocketRoute};
use tokio::sync::mpsc::UnboundedReceiver;
use websocket::{Echo, reported, server, within};

/// Build a test server with an echo WebSocket handler at "/ws" that reports how each connection ended.
fn echo_server() -> (TestServer, UnboundedReceiver<CloseReason>) {
    let (factory, reasons) = reported(|| Echo);
    (
        server(ServerConfig::default(), WebSocketRoute::new("/ws", factory)),
        reasons,
    )
}

/// Test: `close_with(1001, Some("going away"))` reaches `on_close` with its code and reason.
#[tokio::test]
async fn close_with_going_away_triggers_on_close() {
    let (server, mut reasons) = echo_server();

    let conn = connect_websocket(&server, "/ws").await;
    conn.close_with(1001, Some("going away".to_string()))
        .await
        .expect("close_with should not fail");

    let frame = ReceivedClose::new(1001, "going away").expect("a valid frame");
    assert_eq!(within(reasons.recv()).await, Some(CloseReason::Client(Some(frame))));
}

/// Test: default `close()` sends code 1000 (Normal Closure).
#[tokio::test]
async fn close_default_triggers_on_close() {
    let (server, mut reasons) = echo_server();

    let conn = connect_websocket(&server, "/ws").await;
    conn.close().await.expect("close should not fail");

    let frame = ReceivedClose::new(ReceivedClose::NORMAL, "").expect("a valid frame");
    assert_eq!(within(reasons.recv()).await, Some(CloseReason::Client(Some(frame))));
}

/// Test: `Message::Close(None)` from server maps to client-side `Close { code: 1005, reason: None }`.
#[tokio::test]
async fn server_close_without_frame_maps_to_code_1005() {
    let app = axum::Router::new().route(
        "/ws",
        get(|ws: axum::extract::ws::WebSocketUpgrade| async move {
            ws.on_upgrade(|mut socket| async move {
                let _ = socket.send(axum::extract::ws::Message::Close(None)).await;
            })
        }),
    );

    let server = axum_test::TestServer::new_with_config(
        app,
        axum_test::TestServerConfig {
            transport: Some(axum_test::Transport::HttpRandomPort),
            ..axum_test::TestServerConfig::default()
        },
    );

    let mut conn = connect_websocket(&server, "/ws").await;
    let msg = conn.receive_message().await;

    assert!(msg.is_close(), "expected close message");
    assert_eq!(msg.close_code(), Some(1005), "Close(None) should map to code 1005");
    assert_eq!(msg.close_reason(), None, "Close(None) should have no reason");
}

/// Test: server close with code 1000 and reason arrives correctly.
#[tokio::test]
async fn server_close_with_code_1000_round_trips() {
    use axum::extract::ws::{CloseFrame, Utf8Bytes};

    let app = axum::Router::new().route(
        "/ws",
        get(|ws: axum::extract::ws::WebSocketUpgrade| async move {
            ws.on_upgrade(|mut socket| async move {
                let _ = socket
                    .send(axum::extract::ws::Message::Close(Some(CloseFrame {
                        code: 1000,
                        reason: Utf8Bytes::from("bye"),
                    })))
                    .await;
            })
        }),
    );

    let server = axum_test::TestServer::new_with_config(
        app,
        axum_test::TestServerConfig {
            transport: Some(axum_test::Transport::HttpRandomPort),
            ..axum_test::TestServerConfig::default()
        },
    );

    let mut conn = connect_websocket(&server, "/ws").await;
    let msg = conn.receive_message().await;

    assert!(msg.is_close(), "expected close message");
    assert_eq!(msg.close_code(), Some(1000));
    assert_eq!(msg.close_reason(), Some("bye"));
}

/// Test: `WebSocketMessage` helpers work correctly.
#[test]
fn websocket_message_close_code_and_reason_helpers() {
    let close_with_reason = WebSocketMessage::Close {
        code: 1001,
        reason: Some("going away".to_string()),
    };
    assert!(close_with_reason.is_close());
    assert_eq!(close_with_reason.close_code(), Some(1001));
    assert_eq!(close_with_reason.close_reason(), Some("going away"));
    assert!(close_with_reason.as_text().is_none());

    let close_no_reason = WebSocketMessage::Close {
        code: 1005,
        reason: None,
    };
    assert!(close_no_reason.is_close());
    assert_eq!(close_no_reason.close_code(), Some(1005));
    assert_eq!(close_no_reason.close_reason(), None);

    let text_msg = WebSocketMessage::Text("hello".to_string());
    assert!(!text_msg.is_close());
    assert_eq!(text_msg.close_code(), None);
    assert_eq!(text_msg.close_reason(), None);
}
