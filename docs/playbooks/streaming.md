# Streaming & Real-Time

The Rust crate registers Server-Sent Events (SSE) and WebSocket handlers on `App`. The Python, TypeScript,
Ruby and PHP `App` classes have no method for either.

## WebSocket handler (Rust)

```rust
use serde_json::Value;
use spikard::{App, WebSocketHandler};

struct Echo;

impl WebSocketHandler for Echo {
    async fn handle_message(&self, message: Value) -> Option<Value> {
        Some(message)
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();
    app.websocket("/ws", Echo);
    app.run().await?;
    Ok(())
}
```

## Server-Sent Events handler (Rust)

`next_event` runs once per event. Return `None` to end the stream.

```rust
use serde_json::json;
use spikard::{App, SseEvent, SseEventProducer};
use std::time::Duration;

struct Clock;

impl SseEventProducer for Clock {
    async fn next_event(&self) -> Option<SseEvent> {
        tokio::time::sleep(Duration::from_secs(1)).await;
        Some(SseEvent::new(json!({ "tick": true })))
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();
    app.sse("/events", Clock);
    app.run().await?;
    Ok(())
}
```

## Test a streaming handler

Example pending: Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Best practices

- Set appropriate content types (`application/x-ndjson`, `text/event-stream`)
- Handle client disconnects gracefully; stop producing when the connection closes
- Implement keepalive for long-lived connections to prevent proxy timeouts
- Use exponential backoff for retry logic
- Track active connections and clean up resources in finally blocks
- Add authentication middleware before handler execution
- Test disconnect scenarios and ensure proper cleanup
- Monitor memory usage with slow consumers and implement backpressure
