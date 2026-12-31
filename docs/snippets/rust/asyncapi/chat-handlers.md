```rust
use serde_json::Value;
use spikard::{App, AppError, HandlerError, WebSocketContext, WebSocketSender};

use super::models::{ChatChatMessage, ChatChatMessageBroadcast};
use super::routes::{ChatHandler, ChatMessage, Handlers, build_app};

/// Implement the channels here.
pub struct ApiHandlers;

impl Handlers for ApiHandlers {
    type ChatConnection = ChatConnection;

    async fn chat(&self, context: WebSocketContext) -> Result<ChatConnection, HandlerError> {
        let room = context.request().path_params().get("roomId").cloned().unwrap_or_default();
        Ok(ChatConnection { room, received: 0 })
    }
}

/// The handler of one connection of `/chat/{roomId}`. Its fields are the state of the connection.
pub struct ChatConnection {
    room: String,
    received: u32,
}

impl ChatHandler for ChatConnection {
    async fn on_message(&mut self, _socket: &WebSocketSender, message: Value) -> Option<ChatMessage> {
        let message: ChatChatMessage = serde_json::from_value(message).ok()?;
        self.received += 1;
        Some(ChatMessage::ChatMessageBroadcast(ChatChatMessageBroadcast {
            message_id: None,
            user_id: None,
            text: Some(format!("{} #{}: {}", self.room, self.received, message.text)),
            timestamp: None,
        }))
    }
}

/// The application that these handlers serve.
///
/// # Errors
///
/// Fails when a route cannot be registered.
pub fn app() -> Result<App, AppError> {
    build_app(ApiHandlers)
}
```
