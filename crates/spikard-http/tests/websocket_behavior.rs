//! What a connection guarantees to its handler: one value for each connection, and its calls in order.

#[path = "common/websocket.rs"]
mod websocket;

use serde_json::{Value, json};
use spikard_http::{
    CloseReason, Error, ServerConfig, WebSocketConfig, WebSocketContext, WebSocketHandler, WebSocketPayload,
    WebSocketRoute, WebSocketSender,
};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use websocket::{Echo, connect, reported, server, within};

/// The calls of the handlers, in the order in which they began and ended.
#[derive(Clone, Default)]
struct Calls(Arc<Mutex<Vec<String>>>);

impl Calls {
    fn add(&self, call: impl Into<String>) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(call.into());
    }

    fn all(&self) -> Vec<String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Records its calls. A message takes a moment, so calls that overlap would show.
struct Recorder(Calls);

impl WebSocketHandler for Recorder {
    async fn on_open(&mut self, _socket: &WebSocketSender) -> Result<(), Error> {
        self.0.add("open");
        tokio::time::sleep(Duration::from_millis(20)).await;
        self.0.add("opened");
        Ok(())
    }

    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        let number: u32 = message.json()?;
        self.0.add(format!("begin {number}"));
        tokio::time::sleep(Duration::from_millis(5)).await;
        self.0.add(format!("end {number}"));
        socket.send(message).await.map_err(Error::internal)
    }

    async fn on_close(&mut self, _reason: CloseReason) {
        self.0.add("close");
    }
}

#[tokio::test]
async fn the_calls_of_a_connection_follow_one_another() {
    let calls = Calls::default();
    let recorded = calls.clone();
    let (factory, mut reasons) = reported(move || Recorder(recorded.clone()));
    let server = server(ServerConfig::default(), WebSocketRoute::new("/ws", factory));
    let mut socket = connect(&server, "/ws").await;

    for number in 0..10 {
        socket.send_json(&number).await;
    }
    for number in 0..10 {
        assert_eq!(within(socket.receive_json::<u32>()).await, number);
    }
    socket.close().await;
    within(reasons.recv()).await.expect("the connection ends");

    let mut expected = vec!["open".to_string(), "opened".to_string()];
    for number in 0..10 {
        expected.extend([format!("begin {number}"), format!("end {number}")]);
    }
    expected.push("close".to_string());
    assert_eq!(calls.all(), expected);
}

#[tokio::test]
async fn a_burst_that_is_longer_than_the_buffer_is_answered_in_order() {
    let route = WebSocketRoute::new("/ws", |_: WebSocketContext| async { Ok(Echo) }).config(WebSocketConfig {
        send_buffer: Some(1),
        ..WebSocketConfig::default()
    });
    let server = server(ServerConfig::default(), route);
    let mut socket = connect(&server, "/ws").await;

    for sequence in 0..100 {
        socket.send_json(&json!({"sequence": sequence})).await;
    }

    for sequence in 0..100 {
        assert_eq!(
            within(socket.receive_json::<Value>()).await,
            json!({"sequence": sequence})
        );
    }
}

/// Keeps the messages of its connection, and answers with all of them.
#[derive(Default)]
struct History(Vec<Value>);

impl WebSocketHandler for History {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        self.0.push(message.json()?);
        socket.send_json(&self.0).await.map_err(Error::internal)
    }
}

#[tokio::test]
async fn connections_that_run_at_the_same_time_do_not_share_their_messages() {
    let server = server(
        ServerConfig::default(),
        WebSocketRoute::new("/ws", |_: WebSocketContext| async { Ok(History::default()) }),
    );
    let mut sockets = Vec::new();
    for _ in 0..5 {
        sockets.push(connect(&server, "/ws").await);
    }

    for message in 0..3 {
        for (client, socket) in sockets.iter_mut().enumerate() {
            socket.send_json(&json!({"client": client, "message": message})).await;
        }
    }

    for (client, socket) in sockets.iter_mut().enumerate() {
        for last in 0..3 {
            let expected: Vec<Value> = (0..=last)
                .map(|message| json!({"client": client, "message": message}))
                .collect();
            assert_eq!(within(socket.receive_json::<Vec<Value>>()).await, expected);
        }
    }
}

/// Answers only a message that asks for it.
struct Selective;

impl WebSocketHandler for Selective {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        let message: Value = message.json()?;
        if message["respond"] == true {
            socket.send_json(&message["id"]).await.map_err(Error::internal)?;
        }
        Ok(())
    }
}

#[tokio::test]
async fn a_message_without_an_answer_does_not_hold_up_the_next_one() {
    let server = server(
        ServerConfig::default(),
        WebSocketRoute::new("/ws", |_: WebSocketContext| async { Ok(Selective) }),
    );
    let mut socket = connect(&server, "/ws").await;

    for message in [
        json!({"id": 1, "respond": false}),
        json!({"id": 2}),
        json!({"id": 3, "respond": true}),
    ] {
        socket.send_json(&message).await;
    }

    assert_eq!(within(socket.receive_json::<u32>()).await, 3);
}

#[tokio::test]
async fn a_message_reaches_the_handler_and_the_client_as_it_was_sent() {
    let server = server(
        ServerConfig::default(),
        WebSocketRoute::new("/ws", |_: WebSocketContext| async { Ok(Echo) }),
    );
    let mut socket = connect(&server, "/ws").await;
    let mut nested = json!({"value": "deep"});
    for _ in 0..50 {
        nested = json!({"level": nested});
    }

    for message in [
        json!({"null": null, "array": [], "object": {}, "string": ""}),
        json!({"mixed": [1, "two", 3.5, true, null, {"key": "value"}, []]}),
        json!({"emoji": "\u{1f680}", "chinese": "\u{4f60}\u{597d}", "special": "!@#$%^&*()", "lines": "1\n2\n3"}),
        json!({"numbers": (0..2_500).collect::<Vec<u32>>()}),
        nested,
    ] {
        let text = message.to_string();
        socket.send_text(&text).await;
        assert_eq!(within(socket.receive_text()).await, text);
    }
}
