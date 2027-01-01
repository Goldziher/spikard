#![allow(clippy::pedantic, clippy::nursery, clippy::all)]
//! WebSocket Chat Server Example
//!
//! Demonstrates WebSocket support in Spikard matching the AsyncAPI chat specification.
//! Every client of this server gets the messages of all clients. There are three message types:
//! - message: User sends a chat message
//! - userJoined: User joins the chat
//! - userLeft: User leaves the chat

use serde::{Deserialize, Serialize};
use serde_json::json;
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    CloseReason, Error, Server, ServerConfig, WebSocketContext, WebSocketHandler, WebSocketPayload, WebSocketRoute,
    WebSocketSender,
};
use tokio::sync::broadcast;
use tracing::{info, warn};

/// Messages that wait for a slow client. The client misses the oldest ones after that.
const ROOM_BUFFER: usize = 64;

/// Chat message types matching AsyncAPI specification
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
#[allow(clippy::enum_variant_names)]
enum ChatMessage {
    #[serde(rename = "message")]
    ChatMessage {
        user: String,
        text: String,
        timestamp: String,
    },
    #[serde(rename = "userJoined")]
    UserJoined { user: String, timestamp: String },
    #[serde(rename = "userLeft")]
    UserLeft { user: String, timestamp: String },
}

/// The handler of one connection. The factory creates it, so its state belongs to one client.
struct ChatHandler {
    room: broadcast::Sender<ChatMessage>,
    context: WebSocketContext,
}

impl WebSocketHandler for ChatHandler {
    async fn on_open(&mut self, socket: &WebSocketSender) -> Result<(), Error> {
        info!("Client {} connected to chat", self.context.connection_id());

        // The sender can be cloned, so a task can push messages that the client did not ask for.
        let socket = socket.clone();
        let mut messages = self.room.subscribe();
        let cancellation = self.context.cancellation().clone();
        tokio::spawn(async move {
            loop {
                let message = tokio::select! {
                    () = cancellation.cancelled() => return,
                    message = messages.recv() => message,
                };
                match message {
                    Ok(message) => {
                        if socket.send_json(&message).await.is_err() {
                            return;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(missed)) => warn!("The client missed {} messages", missed),
                    Err(broadcast::error::RecvError::Closed) => return,
                }
            }
        });
        Ok(())
    }

    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        match message.json::<ChatMessage>() {
            Ok(message) => {
                match &message {
                    ChatMessage::ChatMessage { user, .. } => info!("Chat message from {}", user),
                    ChatMessage::UserJoined { user, .. } => info!("User joined: {}", user),
                    ChatMessage::UserLeft { user, .. } => info!("User left: {}", user),
                }
                // This client subscribed to the room too, unless its own task has ended.
                let _ = self.room.send(message);
                Ok(())
            }
            Err(error) => {
                warn!("Failed to parse chat message: {}", error);
                socket
                    .send_json(&json!({
                        "type": "error",
                        "message": format!("Invalid message format: {}", error)
                    }))
                    .await
                    .map_err(Error::internal)
            }
        }
    }

    async fn on_close(&mut self, reason: CloseReason) {
        info!(
            "Client {} disconnected from chat: {:?}",
            self.context.connection_id(),
            reason
        );
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter("info,websocket_chat=debug")
        .init();

    let (room, _) = broadcast::channel(ROOM_BUFFER);
    let chat = move |context: WebSocketContext| {
        let room = room.clone();
        async move { Ok(ChatHandler { room, context }) }
    };

    let config = ServerConfig::builder().host("127.0.0.1").port(8000).build()?;
    let mut router = RouterBuilder::new(config);
    router.websocket(WebSocketRoute::new("/chat", chat));

    info!("Connect at: ws://127.0.0.1:8000/chat");
    Server::run(router.build()?).await?;
    Ok(())
}
