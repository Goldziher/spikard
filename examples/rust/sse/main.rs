//! A stream of server-sent events.

// region: app
use serde_json::json;
use spikard::{App, ServerConfig, SseContext, SseEvent, SseEventProducer};
use std::time::Duration;

const INTERVAL: Duration = Duration::from_millis(200);

struct Ticker {
    count: u64,
}

impl SseEventProducer for Ticker {
    async fn next_event(&mut self) -> Option<SseEvent> {
        tokio::time::sleep(INTERVAL).await;
        self.count += 1;
        // An event type or an ID with a line break is an error.
        SseEvent::with_type("tick", json!({ "count": self.count }))
            .and_then(|event| event.with_id(self.count.to_string()))
            .ok()
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let mut app = App::new().config(ServerConfig::builder().port(port).build()?);
    // The factory runs for each connection. A client that connects again continues after its last event.
    app.sse("/ticks", |context: SseContext| async move {
        let count = context.last_event_id().and_then(|id| id.parse().ok()).unwrap_or(0);
        Ok(Ticker { count })
    })?;
    app.run().await?;
    Ok(())
}
// endregion
