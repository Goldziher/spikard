//! Handlers for `testing_data/asyncapi_schemas/sse_events.yaml`: every channel repeats one event.

use serde_json::json;
use spikard::{App, AppError, HandlerError, SseContext};

use super::routes::{
    AnalyticsEventsHandler, AnalyticsEventsMessage, Handlers, OrderUpdatesHandler, OrderUpdatesMessage,
    StatusPageHandler, StatusPageMessage, SystemEventsHandler, SystemEventsMessage, UserNotificationsHandler,
    UserNotificationsMessage, build_app,
};

const ID: &str = "3fa85f64-5717-4562-b3fc-2c963f66afa6";
const TIME: &str = "2024-01-15T10:30:00Z";

pub struct ApiHandlers;

impl Handlers for ApiHandlers {
    type UserNotificationsConnection = UserNotificationsConnection;

    async fn user_notifications(&self, _context: SseContext) -> Result<UserNotificationsConnection, HandlerError> {
        Ok(UserNotificationsConnection)
    }

    type SystemEventsConnection = SystemEventsConnection;

    async fn system_events(&self, _context: SseContext) -> Result<SystemEventsConnection, HandlerError> {
        Ok(SystemEventsConnection)
    }

    type AnalyticsEventsConnection = AnalyticsEventsConnection;

    async fn analytics_events(&self, _context: SseContext) -> Result<AnalyticsEventsConnection, HandlerError> {
        Ok(AnalyticsEventsConnection)
    }

    type OrderUpdatesConnection = OrderUpdatesConnection;

    async fn order_updates(&self, _context: SseContext) -> Result<OrderUpdatesConnection, HandlerError> {
        Ok(OrderUpdatesConnection)
    }

    type StatusPageConnection = StatusPageConnection;

    async fn status_page(&self, _context: SseContext) -> Result<StatusPageConnection, HandlerError> {
        Ok(StatusPageConnection)
    }
}

pub struct UserNotificationsConnection;

impl UserNotificationsHandler for UserNotificationsConnection {
    async fn next_event(&mut self) -> Option<UserNotificationsMessage> {
        serde_json::from_value(json!({
            "type": "notification",
            "data": { "id": ID, "title": "Welcome", "type": "info", "timestamp": TIME }
        }))
        .ok()
    }
}

pub struct SystemEventsConnection;

impl SystemEventsHandler for SystemEventsConnection {
    async fn next_event(&mut self) -> Option<SystemEventsMessage> {
        serde_json::from_value(json!({
            "type": "system_event",
            "eventId": ID,
            "severity": "info",
            "status": { "status": "operational", "component": "api" },
            "timestamp": TIME
        }))
        .ok()
    }
}

pub struct AnalyticsEventsConnection;

impl AnalyticsEventsHandler for AnalyticsEventsConnection {
    async fn next_event(&mut self) -> Option<AnalyticsEventsMessage> {
        serde_json::from_value(json!({
            "type": "analytics_event",
            "data": { "userId": ID, "event": "login", "timestamp": TIME }
        }))
        .ok()
    }
}

pub struct OrderUpdatesConnection;

impl OrderUpdatesHandler for OrderUpdatesConnection {
    async fn next_event(&mut self) -> Option<OrderUpdatesMessage> {
        serde_json::from_value(json!({
            "type": "order_status",
            "order": { "id": ID, "status": "shipped", "timestamp": TIME },
            "previousStatus": "processing",
            "timestamp": TIME
        }))
        .ok()
    }
}

pub struct StatusPageConnection;

impl StatusPageHandler for StatusPageConnection {
    async fn next_event(&mut self) -> Option<StatusPageMessage> {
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
