#![allow(clippy::pedantic, clippy::nursery, clippy::all)]
//! SSE Notifications Server Example
//!
//! Demonstrates Server-Sent Events support in Spikard matching the AsyncAPI notifications specification.

use chrono::Utc;
use serde::Serialize;
use serde_json::json;
use spikard_http::__private::RouterBuilder;
use spikard_http::{Server, ServerConfig, SseContext, SseEvent, SseEventProducer, SseRoute};
use tokio::time::{Duration, sleep};
use tracing::info;

/// Notification event types matching AsyncAPI specification
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
#[allow(clippy::enum_variant_names)]
enum Notification {
    #[serde(rename = "system_alert")]
    SystemAlert {
        level: String,
        message: String,
        source: String,
        timestamp: String,
    },
    #[serde(rename = "user_notification")]
    UserNotification {
        #[serde(rename = "userId")]
        user_id: String,
        title: String,
        body: String,
        priority: String,
        timestamp: String,
    },
    #[serde(rename = "status_update")]
    StatusUpdate {
        service: String,
        status: String,
        message: Option<String>,
        metadata: serde_json::Value,
        timestamp: String,
    },
}

/// Events that one connection gets
const EVENTS_PER_CONNECTION: usize = 10;

/// The producer of one connection. The factory creates it, so every client gets its own sequence.
struct NotificationProducer {
    next: usize,
    end: usize,
}

impl NotificationProducer {
    /// Start after the last event that the client got, if it connects again.
    fn resume(last_event_id: Option<&str>) -> Self {
        let next = last_event_id
            .and_then(|id| id.strip_prefix("event_"))
            .and_then(|number| number.parse::<usize>().ok())
            .map_or(0, |last| last.saturating_add(1));
        Self {
            next,
            end: next.saturating_add(EVENTS_PER_CONNECTION),
        }
    }

    fn create_notification(&self, index: usize) -> Notification {
        let timestamp = Utc::now().to_rfc3339();

        match index % 3 {
            0 => Notification::SystemAlert {
                level: "info".to_string(),
                message: format!("System checkpoint {} reached", index),
                source: "monitoring-system".to_string(),
                timestamp,
            },
            1 => Notification::UserNotification {
                user_id: format!("user_{}", index),
                title: "New Update Available".to_string(),
                body: format!("Version 1.{} is now available for download", index),
                priority: "normal".to_string(),
                timestamp,
            },
            _ => Notification::StatusUpdate {
                service: "api-gateway".to_string(),
                status: "operational".to_string(),
                message: Some(format!("Health check {} passed", index)),
                metadata: json!({
                    "response_time_ms": 50 + (index % 100),
                    "active_connections": 100 + (index % 50)
                }),
                timestamp,
            },
        }
    }
}

impl SseEventProducer for NotificationProducer {
    async fn next_event(&mut self) -> Option<SseEvent> {
        sleep(Duration::from_secs(2)).await;

        let count = self.next;
        if count >= self.end {
            info!("Completed sending {} notifications", EVENTS_PER_CONNECTION);
            return None;
        }
        self.next += 1;

        let notification = self.create_notification(count);
        let event_type = match &notification {
            Notification::SystemAlert { .. } => "system_alert",
            Notification::UserNotification { .. } => "user_notification",
            Notification::StatusUpdate { .. } => "status_update",
        };

        info!("Sending notification #{}: {}", count + 1, event_type);

        let data = serde_json::to_value(notification).unwrap();

        Some(
            SseEvent::with_type(event_type, data)
                .expect("the names have no line break")
                .with_id(format!("event_{}", count))
                .expect("the names have no line break")
                .with_retry(Duration::from_millis(3000)),
        )
    }

    async fn on_disconnect(&mut self) {
        info!("Client disconnected from notifications stream");
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter("info,sse_notifications=debug")
        .init();

    let notifications = |context: SseContext| async move {
        info!("Client {} connected to notifications stream", context.connection_id());
        Ok(NotificationProducer::resume(context.last_event_id()))
    };

    let config = ServerConfig::builder().host("127.0.0.1").port(8000).build()?;
    let mut router = RouterBuilder::new(config);
    router.sse(SseRoute::new("/notifications", notifications));

    info!("Try: curl -N http://127.0.0.1:8000/notifications");
    Server::run(router.build()?).await?;
    Ok(())
}
