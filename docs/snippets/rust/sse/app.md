```rust
use serde_json::json;
use spikard::{App, SseContext, SseEvent, SseEventProducer};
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
    let mut app = App::new();
    // The factory runs for each connection. A client that connects again continues after its last event.
    app.sse("/ticks", |context: SseContext| async move {
        let count = context.last_event_id().and_then(|id| id.parse().ok()).unwrap_or(0);
        Ok(Ticker { count })
    })?;
    app.run().await?;
    Ok(())
}
```
