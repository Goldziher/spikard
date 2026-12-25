//! A stream of server-sent events.

// region: app
use serde_json::json;
use spikard::{App, SseEvent, SseEventProducer};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const INTERVAL: Duration = Duration::from_millis(200);

#[derive(Default)]
struct Ticker {
    count: AtomicU64,
}

impl SseEventProducer for Ticker {
    async fn next_event(&self) -> Option<SseEvent> {
        tokio::time::sleep(INTERVAL).await;
        let count = self.count.fetch_add(1, Ordering::Relaxed) + 1;
        // An event type or an ID with a line break is an error.
        SseEvent::with_type("tick", json!({ "count": count }))
            .and_then(|event| event.with_id(count.to_string()))
            .ok()
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();
    app.sse("/ticks", Ticker::default());
    app.run().await?;
    Ok(())
}
// endregion
