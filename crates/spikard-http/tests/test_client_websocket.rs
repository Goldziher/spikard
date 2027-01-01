#[path = "common/websocket.rs"]
mod websocket;

use axum::routing::get;
use spikard_http::testing::{TestClient, WebSocketMessage};
use spikard_http::{CloseFrame as ReceivedClose, CloseReason, ServerConfig, WebSocketRoute};
use tokio::sync::mpsc::UnboundedReceiver;
use websocket::{Echo, reported, router, within};

/// Build a test server with an echo WebSocket handler at "/ws" that reports how each connection ended.
fn echo_server() -> (TestClient, UnboundedReceiver<CloseReason>) {
    let (factory, reasons) = reported(|| Echo);
    let router = router(ServerConfig::default(), WebSocketRoute::new("/ws", factory));
    (TestClient::from_router(router).expect("client"), reasons)
}

/// Test: `close_with(1001, Some("going away"))` reaches `on_close` with its code and reason.
#[tokio::test]
async fn close_with_going_away_triggers_on_close() {
    let (client, mut reasons) = echo_server();

    let conn = client.connect_websocket("/ws").await.expect("connect");
    conn.close_with(1001, Some("going away".to_string()))
        .await
        .expect("close_with should not fail");

    let frame = ReceivedClose::new(1001, "going away").expect("a valid frame");
    assert_eq!(within(reasons.recv()).await, Some(CloseReason::Client(Some(frame))));
}

/// Test: default `close()` sends code 1000 (Normal Closure).
#[tokio::test]
async fn close_default_triggers_on_close() {
    let (client, mut reasons) = echo_server();

    let conn = client.connect_websocket("/ws").await.expect("connect");
    conn.close().await.expect("close should not fail");

    let frame = ReceivedClose::new(ReceivedClose::NORMAL, "").expect("a valid frame");
    assert_eq!(within(reasons.recv()).await, Some(CloseReason::Client(Some(frame))));
}

/// Test: a received close without a code is sent back without one, not with the reserved code 1005.
#[tokio::test]
async fn close_without_a_code_is_sent_without_one() {
    let (client, mut reasons) = echo_server();

    let mut conn = client.connect_websocket("/ws").await.expect("connect");
    conn.send_message(WebSocketMessage::Close {
        code: 1005,
        reason: None,
    })
    .await;

    assert_eq!(within(reasons.recv()).await, Some(CloseReason::Client(None)));
}

/// Test: the headers of `connect_websocket_with_headers` reach the handshake request.
#[tokio::test]
async fn handshake_headers_reach_the_server() {
    use axum::extract::ws::{Message, WebSocketUpgrade};
    use axum::http::{HeaderMap, HeaderValue, header};

    let app = axum::Router::new().route(
        "/ws",
        get(|headers: HeaderMap, ws: WebSocketUpgrade| async move {
            let authorization = headers
                .get(header::AUTHORIZATION)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            ws.protocols(["chat"]).on_upgrade(|mut socket| async move {
                let protocol = socket
                    .protocol()
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default()
                    .to_owned();
                let _ = socket.send(Message::Text(authorization.into())).await;
                let _ = socket.send(Message::Text(protocol.into())).await;
            })
        }),
    );
    let client = TestClient::from_router(app).expect("client");

    let mut headers = HeaderMap::new();
    headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer token"));
    headers.insert(header::SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static("chat"));
    let mut conn = client
        .connect_websocket_with_headers("/ws", &headers)
        .await
        .expect("connect");

    assert_eq!(conn.receive_text().await, "Bearer token");
    assert_eq!(conn.receive_text().await, "chat");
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

    let client = TestClient::from_router(app).expect("client");

    let mut conn = client.connect_websocket("/ws").await.expect("connect");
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

    let client = TestClient::from_router(app).expect("client");

    let mut conn = client.connect_websocket("/ws").await.expect("connect");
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

/// Test: an upgrade that the server refuses is an error of the connection, not a panic.
#[tokio::test]
async fn a_refused_upgrade_is_an_error() {
    let app = axum::Router::new().route("/private", get(|| async { axum::http::StatusCode::UNAUTHORIZED }));
    let client = TestClient::from_router(app).expect("client");

    let error = client.connect_websocket("/private").await.err().expect("a refusal");

    assert!(error.to_string().contains("401"), "{error}");
}
