//! A route for JSON answers a message that it refuses with a problem document, and goes on.

#[path = "common/websocket.rs"]
mod websocket;

use axum_test::{TestWebSocket, WsMessage};
use bytes::Bytes;
use serde_json::{Value, json};
use spikard_http::{
    ChannelSchemas, CloseReason, Error, MessageFormat, ServerConfig, WebSocketContext, WebSocketHandler,
    WebSocketPayload, WebSocketRoute, WebSocketSendError, WebSocketSender,
};
use websocket::{Echo, connect, receive_close, reported, server, within};

fn requires_ok() -> ChannelSchemas {
    let schema = json!({
        "type": "object",
        "properties": { "ok": { "type": "boolean" } },
        "required": ["ok"]
    });
    ChannelSchemas::new(Some(&schema), None).expect("a valid schema")
}

/// Send a message that the route refuses, and return the problem document.
async fn refused(socket: &mut TestWebSocket, message: WsMessage) -> Value {
    socket.send_message(message).await;
    within(socket.receive_json()).await
}

async fn assert_echoes(socket: &mut TestWebSocket, message: &Value) {
    socket.send_json(message).await;
    assert_eq!(&within(socket.receive_json::<Value>()).await, message);
}

#[tokio::test]
async fn a_route_for_json_refuses_other_messages_and_stays_open() {
    let (factory, mut reasons) = reported(|| Echo);
    let route = WebSocketRoute::new("/ws", factory).format(MessageFormat::Json);
    let server = server(ServerConfig::default(), route);
    let mut socket = connect(&server, "/ws").await;
    assert_echoes(&mut socket, &json!([1, "two"])).await;

    for (message, detail) in [
        (WsMessage::Text("{".into()), "Invalid JSON in WebSocket message"),
        (
            WsMessage::Binary(Bytes::from_static(b"{}")),
            "The WebSocket accepts JSON text messages only",
        ),
    ] {
        let problem = refused(&mut socket, message).await;
        assert_eq!(
            problem,
            json!({
                "type": "https://goldziher.github.io/spikard/errors/bad-request",
                "title": "Bad Request",
                "status": 400,
                "detail": detail,
                "code": "bad_request"
            })
        );
        assert_echoes(&mut socket, &json!({"still": "open"})).await;
    }

    socket.close().await;
    assert_eq!(within(reasons.recv()).await, Some(CloseReason::Client(None)));
}

#[tokio::test]
async fn a_message_that_does_not_match_the_schema_does_not_reach_the_handler() {
    let route = WebSocketRoute::new("/ws", |_: WebSocketContext| async { Ok(Echo) }).schemas(requires_ok());
    let server = server(ServerConfig::default(), route);
    let mut socket = connect(&server, "/ws").await;

    let problem = refused(&mut socket, WsMessage::Text(r#"{"nope":true}"#.into())).await;

    assert_eq!(problem["code"], "validation_error");
    assert_eq!(problem["status"], 422);
    assert_eq!(
        problem["errors"],
        json!([{ "type": "missing", "loc": ["body", "ok"], "msg": "Field required" }])
    );
    // Schemas make the route one for JSON.
    let problem = refused(&mut socket, WsMessage::Text("{".into())).await;
    assert_eq!(problem["code"], "bad_request");
    assert_echoes(&mut socket, &json!({"ok": true})).await;
}

/// Sends an object where the channel has strings, and then the kind of the error.
struct WrongAnswer;

impl WebSocketHandler for WrongAnswer {
    async fn on_message(&mut self, socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        let outcome = match socket.send_json(&json!({"response": "object"})).await {
            Err(WebSocketSendError::Schema(failures)) => format!("{} failure", failures.len()),
            other => format!("{other:?}"),
        };
        socket.send_json(&outcome).await.map_err(Error::internal)
    }
}

#[tokio::test]
async fn a_message_of_the_handler_that_does_not_match_the_schema_is_not_sent() {
    let schemas = ChannelSchemas::new(None, Some(&json!({ "type": "string" }))).expect("a valid schema");
    let route = WebSocketRoute::new("/ws", |_: WebSocketContext| async { Ok(WrongAnswer) }).schemas(schemas);
    let server = server(ServerConfig::default(), route);
    let mut socket = connect(&server, "/ws").await;

    socket.send_json(&json!({"any": "thing"})).await;

    assert_eq!(within(socket.receive_json::<Value>()).await, json!("1 failure"));
}

/// Reads JSON on its own, on a route that delivers every message.
struct ReadsJson;

impl WebSocketHandler for ReadsJson {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        let value: Value = message.json()?;
        socket.send_json(&value).await.map_err(Error::internal)
    }
}

#[tokio::test]
async fn a_handler_that_passes_on_a_json_error_ends_the_connection() {
    let (factory, mut reasons) = reported(|| ReadsJson);
    let server = server(ServerConfig::default(), WebSocketRoute::new("/ws", factory));
    let mut socket = connect(&server, "/ws").await;
    assert_echoes(&mut socket, &json!({"ok": true})).await;

    socket.send_text("{ SENTINEL").await;

    assert_eq!(receive_close(&mut socket).await, (1011, String::new()));
    assert_eq!(within(reasons.recv()).await, Some(CloseReason::HandlerFailed));
}
