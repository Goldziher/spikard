//! Handlers for `testing_data/asyncapi_schemas/websocket_chat.json`: every channel sends back what a client sends.

use serde_json::Value;
use spikard::{App, AppError, HandlerError, WebSocketContext, WebSocketSender};

use super::routes::{
    ChatHandler, ChatMessage, Handlers, NotificationsHandler, NotificationsMessage, PresenceHandler, PresenceMessage,
    build_app,
};

pub struct ApiHandlers;

impl Handlers for ApiHandlers {
    type ChatConnection = ChatConnection;

    async fn chat(&self, _context: WebSocketContext) -> Result<ChatConnection, HandlerError> {
        Ok(ChatConnection)
    }

    type NotificationsConnection = NotificationsConnection;

    async fn notifications(&self, _context: WebSocketContext) -> Result<NotificationsConnection, HandlerError> {
        Ok(NotificationsConnection)
    }

    type PresenceConnection = PresenceConnection;

    async fn presence(&self, _context: WebSocketContext) -> Result<PresenceConnection, HandlerError> {
        Ok(PresenceConnection)
    }
}

pub struct ChatConnection;

impl ChatHandler for ChatConnection {
    async fn on_message(&mut self, _socket: &WebSocketSender, message: Value) -> Option<ChatMessage> {
        serde_json::from_value(message).ok()
    }
}

pub struct NotificationsConnection;

impl NotificationsHandler for NotificationsConnection {
    async fn on_message(&mut self, _socket: &WebSocketSender, message: Value) -> Option<NotificationsMessage> {
        serde_json::from_value(message).ok()
    }
}

pub struct PresenceConnection;

impl PresenceHandler for PresenceConnection {
    async fn on_message(&mut self, _socket: &WebSocketSender, message: Value) -> Option<PresenceMessage> {
        serde_json::from_value(message).ok()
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
