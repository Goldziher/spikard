//! A WebSocket route refuses foreign origins, too many connections, and frames and messages over their limits.

#[path = "common/raw_http.rs"]
mod raw_http;

use axum::Router;
use axum::routing::get;
use axum_test::{TestServer, TestServerConfig, TestWebSocket, Transport, WsMessage};
use raw_http::{Connection, open_until, serve};
use serde_json::Value;
use spikard_http::{ConfigError, CorsConfig, WebSocketConfig, WebSocketHandler, WebSocketState, websocket_handler};
use tungstenite::protocol::frame::{
    Frame,
    coding::{CloseCode, Data, OpCode},
};

const KIB: usize = 1024;
const FRAME_LIMIT: usize = 64 * KIB;
const MESSAGE_LIMIT: usize = 1024 * KIB;

struct EchoHandler;

impl WebSocketHandler for EchoHandler {
    async fn handle_message(&self, message: Value) -> Option<Value> {
        Some(message)
    }
}

fn router(state: WebSocketState<EchoHandler>) -> Router {
    Router::new()
        .route("/ws", get(websocket_handler::<EchoHandler>))
        .with_state(state)
}

fn configured(config: &WebSocketConfig, cors: Option<&CorsConfig>) -> Router {
    router(
        WebSocketState::new(EchoHandler)
            .with_config(config, cors)
            .expect("valid configuration"),
    )
}

fn default_router() -> Router {
    router(WebSocketState::new(EchoHandler))
}

async fn connect(router: Router) -> (TestServer, TestWebSocket) {
    let server = TestServer::new_with_config(
        router,
        TestServerConfig {
            transport: Some(Transport::HttpRandomPort),
            ..TestServerConfig::default()
        },
    );
    let socket = server.get_websocket("/ws").await.into_websocket().await;
    (server, socket)
}

/// Send one binary message of `size` bytes in frames of at most `FRAME_LIMIT` bytes.
async fn send_fragmented(socket: &mut TestWebSocket, size: usize) {
    let mut remaining = size;
    let mut kind = Data::Binary;
    while remaining > 0 {
        let length = remaining.min(FRAME_LIMIT);
        remaining -= length;
        let frame = Frame::message(vec![0; length], OpCode::Data(kind), remaining == 0);
        socket.send_message(WsMessage::Frame(frame)).await;
        kind = Data::Continue;
    }
}

async fn assert_closed_as_too_big(socket: &mut TestWebSocket) {
    match socket.receive_message().await {
        WsMessage::Close(Some(frame)) => assert_eq!(frame.code, CloseCode::Size),
        other => panic!("expected a close frame, got {} bytes", other.len()),
    }
}

fn handshake(origin: Option<&str>) -> String {
    let origin = origin.map_or_else(String::new, |origin| format!("Origin: {origin}\r\n"));
    format!(
        "GET /ws HTTP/1.1\r\nHost: api.example.com\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{origin}\r\n"
    )
}

#[tokio::test]
async fn default_limits_accept_a_full_frame_and_a_full_message() {
    let (_server, mut socket) = connect(default_router()).await;

    socket
        .send_message(WsMessage::Binary(vec![0; FRAME_LIMIT].into()))
        .await;
    assert_eq!(socket.receive_bytes().await.len(), FRAME_LIMIT);

    send_fragmented(&mut socket, MESSAGE_LIMIT).await;
    assert_eq!(socket.receive_bytes().await.len(), MESSAGE_LIMIT);
}

#[tokio::test]
async fn a_frame_over_64_kib_closes_with_1009() {
    let (_server, mut socket) = connect(default_router()).await;

    socket
        .send_message(WsMessage::Binary(vec![0; FRAME_LIMIT + 1].into()))
        .await;

    assert_closed_as_too_big(&mut socket).await;
}

#[tokio::test]
async fn a_fragmented_message_over_1_mib_closes_with_1009() {
    let (_server, mut socket) = connect(default_router()).await;

    send_fragmented(&mut socket, MESSAGE_LIMIT + 1).await;

    assert_closed_as_too_big(&mut socket).await;
}

#[tokio::test]
async fn configured_sizes_replace_the_defaults() {
    let config = WebSocketConfig {
        max_frame_size: Some(16),
        ..WebSocketConfig::default()
    };
    let (_server, mut socket) = connect(configured(&config, None)).await;
    socket.send_message(WsMessage::Binary(vec![0; 17].into())).await;
    assert_closed_as_too_big(&mut socket).await;

    let config = WebSocketConfig {
        max_frame_size: Some(0),
        ..WebSocketConfig::default()
    };
    let (_server, mut socket) = connect(configured(&config, None)).await;
    socket
        .send_message(WsMessage::Binary(vec![0; FRAME_LIMIT + 1].into()))
        .await;
    assert_eq!(socket.receive_bytes().await.len(), FRAME_LIMIT + 1);
}

#[tokio::test]
async fn a_handshake_is_refused_for_a_foreign_origin_only() {
    let address = serve(default_router()).await;

    for origin in [None, Some("https://api.example.com"), Some("http://api.example.com")] {
        let connection = Connection::open(address, &handshake(origin)).await;
        assert_eq!(connection.status(), "101", "{origin:?}: {}", connection.received);
    }

    for origin in ["https://evil.example", "https://api.example.com:8443", "null"] {
        let mut connection = Connection::open(address, &handshake(Some(origin))).await;
        assert_eq!(connection.status(), "403", "{origin}: {}", connection.received);
        connection.read_until("\"code\":\"origin_not_allowed\"").await;
        assert!(
            connection
                .received
                .to_ascii_lowercase()
                .contains("content-type: application/problem+json"),
            "{}",
            connection.received
        );
    }
}

#[tokio::test]
async fn a_handshake_follows_the_configured_origins_and_the_cors_policy() {
    let own = WebSocketConfig {
        allowed_origins: Some(vec!["https://app.example.com".to_string()]),
        ..WebSocketConfig::default()
    };
    let cors = CorsConfig {
        allowed_origins: vec!["https://cors.example.com".to_string()],
        ..CorsConfig::default()
    };

    for (config, cors, accepted, refused) in [
        (&own, Some(&cors), "https://app.example.com", "https://cors.example.com"),
        (
            &WebSocketConfig::default(),
            Some(&cors),
            "https://cors.example.com",
            "https://app.example.com",
        ),
    ] {
        let address = serve(configured(config, cors)).await;
        let connection = Connection::open(address, &handshake(Some(accepted))).await;
        assert_eq!(connection.status(), "101", "{accepted}");
        let connection = Connection::open(address, &handshake(Some(refused))).await;
        assert_eq!(connection.status(), "403", "{refused}");
    }
}

#[test]
fn an_invalid_origin_is_a_configuration_error() {
    let config = WebSocketConfig {
        allowed_origins: Some(vec!["app.example.com".to_string()]),
        ..WebSocketConfig::default()
    };

    let error = WebSocketState::new(EchoHandler)
        .with_config(&config, None)
        .expect_err("an origin needs a scheme");

    assert!(
        matches!(&error, ConfigError::InvalidValue { field, .. } if field == "websocket.allowed_origins[0]"),
        "{error}"
    );
}

#[tokio::test]
async fn a_connection_over_the_maximum_gets_503_until_one_ends() {
    let config = WebSocketConfig {
        max_connections: Some(1),
        ..WebSocketConfig::default()
    };
    let address = serve(configured(&config, None)).await;
    let request = handshake(None);
    let first = Connection::open(address, &request).await;
    assert_eq!(first.status(), "101");

    let mut second = Connection::open(address, &request).await;
    assert_eq!(second.status(), "503");
    second.read_until("\"code\":\"too_many_connections\"").await;
    assert!(second.received.to_ascii_lowercase().contains("\r\nretry-after: 5\r\n"));

    drop(first);

    open_until(address, &request, "101").await;
}
