//! A WebSocket endpoint that answers JSON messages.

// region: app
use serde::Deserialize;
use serde_json::json;
use spikard::{App, HandlerError, ServerConfig, WebSocketContext, WebSocketHandler, WebSocketPayload, WebSocketSender};

#[derive(Deserialize)]
struct Guest {
    name: String,
}

struct Greeter {
    greeted: u32,
}

impl WebSocketHandler for Greeter {
    async fn on_open(&mut self, socket: &WebSocketSender) -> Result<(), HandlerError> {
        socket
            .send_json(&json!({ "question": "What is your name?" }))
            .await
            .map_err(HandlerError::internal)
    }

    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), HandlerError> {
        // An error of this method closes the connection, so a message without a name gets an answer instead.
        let reply = match message.json::<Guest>() {
            Ok(guest) => {
                self.greeted += 1;
                json!({ "greeting": format!("Hello, {}!", guest.name), "number": self.greeted })
            }
            Err(_) => json!({ "error": "Send an object with a name" }),
        };
        socket.send_json(&reply).await.map_err(HandlerError::internal)
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let mut app = App::new().config(ServerConfig::builder().port(port).build()?);
    // The factory runs for each connection, so every client has a count of its own.
    app.websocket("/greetings", |_: WebSocketContext| async { Ok(Greeter { greeted: 0 }) })?;
    app.run().await?;
    Ok(())
}
// endregion
