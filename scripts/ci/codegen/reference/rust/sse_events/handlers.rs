//! Handlers for `testing_data/asyncapi_schemas/sse_events.yaml`: every channel repeats one event.

use serde_json::json;
use spikard::{App, AppError};

use super::routes::{
    AnalyticsEventsMessage, Handlers, OrderUpdatesMessage, StatusPageMessage, SystemEventsMessage,
    UserNotificationsMessage, build_app,
};

const ID: &str = "3fa85f64-5717-4562-b3fc-2c963f66afa6";
const TIME: &str = "2024-01-15T10:30:00Z";

pub struct ApiHandlers;

impl Handlers for ApiHandlers {
    async fn user_notifications(&self) -> Option<UserNotificationsMessage> {
        serde_json::from_value(json!({
            "type": "notification",
            "data": { "id": ID, "title": "Welcome", "type": "info", "timestamp": TIME }
        }))
        .ok()
    }

    async fn system_events(&self) -> Option<SystemEventsMessage> {
        serde_json::from_value(json!({
            "type": "system_event",
            "eventId": ID,
            "severity": "info",
            "status": { "status": "operational", "component": "api" },
            "timestamp": TIME
        }))
        .ok()
    }

    async fn analytics_events(&self) -> Option<AnalyticsEventsMessage> {
        serde_json::from_value(json!({
            "type": "analytics_event",
            "data": { "userId": ID, "event": "login", "timestamp": TIME }
        }))
        .ok()
    }

    async fn order_updates(&self) -> Option<OrderUpdatesMessage> {
        serde_json::from_value(json!({
            "type": "order_status",
            "order": { "id": ID, "status": "shipped", "timestamp": TIME },
            "previousStatus": "processing",
            "timestamp": TIME
        }))
        .ok()
    }

    async fn status_page(&self) -> Option<StatusPageMessage> {
        serde_json::from_value(json!({
            "type": "status_update",
            "updates": [{ "status": "operational", "component": "api" }],
            "timestamp": TIME
        }))
        .ok()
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
