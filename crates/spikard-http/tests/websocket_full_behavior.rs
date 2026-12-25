//! Frames, pings and close codes, as the client and the handler see them.

#[path = "common/websocket.rs"]
mod websocket;

use axum_test::{TestWebSocket, WsMessage};
use bytes::Bytes;
use serde_json::{Value, json};
use spikard_http::{
    CloseFrame, CloseReason, Error, ServerConfig, WebSocketConfig, WebSocketHandler, WebSocketPayload, WebSocketRoute,
    WebSocketSendError, WebSocketSender,
};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, error::TryRecvError, unbounded_channel};
use tungstenite::protocol::frame::CloseFrame as ClientClose;
use websocket::{Echo, connect, receive_close, reported, server, within};

/// Sends each message back in reverse, so that an echo without the handler cannot pass.
struct Reverse;

impl WebSocketHandler for Reverse {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        let reversed = match message {
            WebSocketPayload::Text(text) => WebSocketPayload::Text(text.chars().rev().collect()),
            WebSocketPayload::Binary(bytes) => {
                WebSocketPayload::Binary(bytes.iter().rev().copied().collect::<Vec<u8>>().into())
            }
            other => return Err(Error::internal(format!("unknown message {other:?}"))),
        };
        socket.send(reversed).await.map_err(Error::internal)
    }
}

async fn reversing(config: WebSocketConfig) -> (axum_test::TestServer, TestWebSocket) {
    let (factory, _) = reported(|| Reverse);
    let server = server(
        ServerConfig::default(),
        WebSocketRoute::new("/ws", factory).config(config),
    );
    let socket = connect(&server, "/ws").await;
    (server, socket)
}

#[tokio::test]
async fn binary_frame_reaches_handler_unchanged() {
    let (_server, mut socket) = reversing(WebSocketConfig::default()).await;

    for sent in [vec![0, 255, 128, 64], (0..=255).collect::<Vec<u8>>(), Vec::new()] {
        socket.send_message(WsMessage::Binary(sent.clone().into())).await;

        match within(socket.receive_message()).await {
            WsMessage::Binary(received) => assert!(received.iter().eq(sent.iter().rev())),
            other => panic!("expected a binary message, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn text_that_is_not_json_reaches_the_handler_of_a_raw_route() {
    let (_server, mut socket) = reversing(WebSocketConfig::default()).await;

    for (sent, expected) in [
        ("{ not json", "nosj ton {"),
        ("", ""),
        ("a\u{20ac}\u{1f680}", "\u{1f680}\u{20ac}a"),
    ] {
        socket.send_text(sent).await;

        match within(socket.receive_message()).await {
            WsMessage::Text(received) => assert_eq!(received.as_str(), expected),
            other => panic!("expected a text message, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn one_pong_per_client_ping() {
    let (_server, mut socket) = reversing(WebSocketConfig::default()).await;

    for data in ["first", "second"] {
        socket.send_message(WsMessage::Ping(data.into())).await;
        assert_eq!(within(socket.receive_message()).await, WsMessage::Pong(data.into()));
    }
    // A second pong would arrive before the answer to this message.
    socket.send_text("ab").await;
    assert_eq!(within(socket.receive_message()).await, WsMessage::Text("ba".into()));
}

#[tokio::test]
async fn ping_interval_sends_pings() {
    let (_server, mut socket) = reversing(WebSocketConfig {
        ping_interval_ms: Some(50),
        ..WebSocketConfig::default()
    })
    .await;

    for _ in 0..3 {
        assert_eq!(within(socket.receive_message()).await, WsMessage::Ping(Bytes::new()));
    }
}

#[tokio::test]
async fn a_ping_interval_of_zero_sends_none() {
    let (_server, mut socket) = reversing(WebSocketConfig {
        ping_interval_ms: Some(0),
        ..WebSocketConfig::default()
    })
    .await;

    tokio::time::timeout(Duration::from_millis(300), socket.receive_message())
        .await
        .expect_err("nothing to receive");
}

/// Answers a message, closes the connection with 4001, and reports what a later send returns.
struct Closing(UnboundedSender<Result<(), WebSocketSendError>>);

impl WebSocketHandler for Closing {
    async fn on_message(&mut self, socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        socket.send_json("last").await.map_err(Error::internal)?;
        let frame = CloseFrame::new(4001, "not subscribed").map_err(Error::internal)?;
        socket.close(frame).await.map_err(Error::internal)?;

        self.0.send(socket.send_json("late").await).map_err(Error::internal)
    }
}

#[tokio::test]
async fn handler_close_code_is_observed_by_client() {
    let (results, mut later_sends) = unbounded_channel();
    let (factory, mut reasons) = reported(move || Closing(results.clone()));
    let server = server(ServerConfig::default(), WebSocketRoute::new("/ws", factory));
    let mut socket = connect(&server, "/ws").await;

    socket.send_text("go").await;
    // The handler does not get this one, because the connection is closed by then.
    socket.send_text("ignored").await;

    assert_eq!(within(socket.receive_json::<Value>()).await, json!("last"));
    assert_eq!(receive_close(&mut socket).await, (4001, "not subscribed".to_string()));
    assert!(matches!(
        within(later_sends.recv()).await,
        Some(Err(WebSocketSendError::Closed(_)))
    ));
    let expected = CloseFrame::new(4001, "not subscribed").expect("a valid frame");
    assert_closed_once(&mut reasons, CloseReason::Server(expected)).await;
    assert!(
        later_sends.try_recv().is_err(),
        "the second message reached the handler"
    );
}

/// Closes the connection, and reports a failure all the same.
struct ClosingAndFailing;

impl WebSocketHandler for ClosingAndFailing {
    async fn on_open(&mut self, socket: &WebSocketSender) -> Result<(), Error> {
        let frame = CloseFrame::new(CloseFrame::NORMAL, "").map_err(Error::internal)?;
        socket.close(frame).await.map_err(Error::internal)?;
        socket.send_json("late").await.map_err(Error::internal)
    }

    async fn on_message(&mut self, _socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        Ok(())
    }
}

#[tokio::test]
async fn a_send_after_the_own_close_does_not_change_the_code() {
    let (factory, mut reasons) = reported(|| ClosingAndFailing);
    let server = server(ServerConfig::default(), WebSocketRoute::new("/ws", factory));
    let mut socket = connect(&server, "/ws").await;

    assert_eq!(receive_close(&mut socket).await, (1000, String::new()));
    let expected = CloseFrame::new(CloseFrame::NORMAL, "").expect("a valid frame");
    assert_closed_once(&mut reasons, CloseReason::Server(expected)).await;
}

async fn assert_closed_once(reasons: &mut UnboundedReceiver<CloseReason>, expected: CloseReason) {
    assert_eq!(within(reasons.recv()).await, Some(expected));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(reasons.try_recv(), Err(TryRecvError::Empty));
}

#[tokio::test]
async fn on_close_receives_client_code_once() {
    let (factory, mut reasons) = reported(|| Echo);
    let server = server(ServerConfig::default(), WebSocketRoute::new("/ws", factory));

    let mut socket = connect(&server, "/ws").await;
    let frame = ClientClose {
        code: 4002.into(),
        reason: "done".into(),
    };
    socket.send_message(WsMessage::Close(Some(frame))).await;
    // The server answers with the same code.
    assert_eq!(receive_close(&mut socket).await, (4002, "done".to_string()));
    let expected = CloseFrame::new(4002, "done").expect("a valid frame");
    assert_closed_once(&mut reasons, CloseReason::Client(Some(expected))).await;

    let mut socket = connect(&server, "/ws").await;
    socket.send_message(WsMessage::Close(None)).await;
    assert_closed_once(&mut reasons, CloseReason::Client(None)).await;

    drop(connect(&server, "/ws").await);
    assert_closed_once(&mut reasons, CloseReason::Dropped).await;
}

#[tokio::test]
async fn on_close_learns_that_the_server_ended_the_connection() {
    let (factory, mut reasons) = reported(|| Echo);
    let config = ServerConfig {
        stream_idle_timeout_ms: Some(500),
        ..ServerConfig::default()
    };
    let route = WebSocketRoute::new("/ws", factory).config(WebSocketConfig {
        max_message_size: Some(8),
        ..WebSocketConfig::default()
    });
    let server = server(config, route);

    let mut socket = connect(&server, "/ws").await;
    assert_eq!(receive_close(&mut socket).await, (1001, "idle timeout".to_string()));
    assert_closed_once(&mut reasons, CloseReason::IdleTimeout).await;

    let mut socket = connect(&server, "/ws").await;
    socket.send_text("12345678").await;
    assert_eq!(within(socket.receive_text()).await, "12345678");
    socket.send_text("123456789").await;
    assert_eq!(receive_close(&mut socket).await, (1009, "message too big".to_string()));
    assert_closed_once(&mut reasons, CloseReason::LimitExceeded).await;
}
