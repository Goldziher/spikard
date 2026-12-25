//! Handlers for `testing_data/asyncapi_schemas/websocket_chat.json`: every channel sends back what a client sends.

use serde_json::Value;
use spikard::{App, AppError};

use super::routes::{ChatMessage, Handlers, NotificationsMessage, PresenceMessage, build_app};

pub struct ApiHandlers;

impl Handlers for ApiHandlers {
    async fn chat(&self, message: Value) -> Option<ChatMessage> {
        serde_json::from_value(message).ok()
    }

    async fn notifications(&self, message: Value) -> Option<NotificationsMessage> {
        serde_json::from_value(message).ok()
    }

    async fn presence(&self, message: Value) -> Option<PresenceMessage> {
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
