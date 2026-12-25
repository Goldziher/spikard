//! A WebSocket endpoint that answers JSON messages.

// region: app
use serde_json::{Value, json};
use spikard::{App, WebSocketHandler};

struct Greeter;

impl WebSocketHandler for Greeter {
    async fn handle_message(&self, message: Value) -> Option<Value> {
        let name = message.get("name").and_then(Value::as_str)?;
        Some(json!({ "greeting": format!("Hello, {name}!") }))
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();
    app.websocket("/greetings", Greeter);
    app.run().await?;
    Ok(())
}
// endregion
