//! The handlers of a generated Rust project have a value for each connection, with its request and its sender.

#[path = "support/quality.rs"]
mod quality;

use quality::QualityValidator;
use spikard_cli::codegen::{CodegenEngine, CodegenRequest, CodegenTargetKind, SchemaKind, TargetLanguage};
use tempfile::tempdir;

const SCHEMA: &str = r##"
asyncapi: 3.0.0
info:
  title: Rooms
  version: "1"
servers:
  events:
    host: example.com
    protocol: https
  sockets:
    host: example.com
    protocol: wss
channels:
  ticks:
    address: /rooms/{room}/ticks
    servers:
      - $ref: "#/servers/events"
    parameters:
      room: {}
    messages:
      tick:
        payload:
          type: object
          required: [text]
          properties:
            text:
              type: string
  chat:
    address: /rooms/{room}/chat
    servers:
      - $ref: "#/servers/sockets"
    parameters:
      room: {}
    messages:
      note:
        payload:
          type: object
          required: [text]
          properties:
            text:
              type: string
operations:
  sendTick:
    action: send
    channel:
      $ref: "#/channels/ticks"
"##;

const RUST: &str = r##"
pub mod api;

#[cfg(test)]
mod tests {
    use crate::api::build_app;
    use crate::api::routes::{ChatHandler, ChatMessage, Handlers, TicksHandler, TicksMessage};
    use serde_json::{Value, json};
    use spikard::testing::{TestServer, test_client_from_app};
    use spikard::{HandlerError, SseContext, TestClient, WebSocketContext, WebSocketSender};

    /// The events up to the third one that follow the last one that the client got.
    struct Ticks {
        room: String,
        sent: u32,
    }

    impl TicksHandler for Ticks {
        async fn next_event(&mut self) -> Option<TicksMessage> {
            if self.sent == 3 {
                return None;
            }
            self.sent += 1;
            serde_json::from_value(json!({ "text": format!("{}:{}", self.room, self.sent) })).ok()
        }

        fn event_id(&self) -> Option<String> {
            Some(self.sent.to_string())
        }
    }

    struct Chat {
        room: String,
    }

    impl ChatHandler for Chat {
        async fn on_open(&mut self, socket: &WebSocketSender) -> Result<(), HandlerError> {
            socket
                .send_json(&json!({ "text": format!("welcome to {}", self.room) }))
                .await
                .map_err(HandlerError::internal)
        }

        async fn on_message(&mut self, _socket: &WebSocketSender, _message: Value) -> Option<ChatMessage> {
            None
        }
    }

    struct Rooms;

    impl Handlers for Rooms {
        type TicksConnection = Ticks;
        type ChatConnection = Chat;

        async fn ticks(&self, context: SseContext) -> Result<Ticks, HandlerError> {
            let room = context.request().path_params().get("room").cloned().unwrap_or_default();
            let sent = context.last_event_id().and_then(|id| id.parse().ok()).unwrap_or(0);
            Ok(Ticks { room, sent })
        }

        async fn chat(&self, context: WebSocketContext) -> Result<Chat, HandlerError> {
            let room = context.request().path_params().get("room").cloned().unwrap_or_default();
            Ok(Chat { room })
        }
    }

    async fn texts(client: &TestClient, headers: Option<Vec<(String, String)>>) -> Vec<String> {
        let response = client.get("/rooms/blue/ticks", None, headers).await.expect("a response");
        assert_eq!(response.status, 200);
        response
            .text()
            .expect("text")
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(|data| {
                let event: Value = serde_json::from_str(data.trim()).expect("JSON");
                event["text"].as_str().expect("a text").to_owned()
            })
            .collect()
    }

    #[tokio::test]
    async fn every_client_gets_all_events_of_its_own_stream() {
        let client = test_client_from_app(build_app(Rooms).expect("the application")).expect("a client");
        let (first, second) = tokio::join!(texts(&client, None), texts(&client, None));
        for events in [first, second] {
            assert_eq!(events, ["blue:1", "blue:2", "blue:3"]);
        }
    }

    #[tokio::test]
    async fn a_handler_reads_the_last_event_id() {
        let client = test_client_from_app(build_app(Rooms).expect("the application")).expect("a client");
        let headers = vec![("Last-Event-ID".to_owned(), "2".to_owned())];
        assert_eq!(texts(&client, Some(headers)).await, ["blue:3"]);
    }

    #[tokio::test]
    async fn a_handler_sends_without_a_message_of_the_client() {
        let server = TestServer::from_app(build_app(Rooms).expect("the application")).expect("a test server");
        let mut connection = server.connect_websocket("/rooms/blue/chat").await;
        let greeting: Value = connection.receive_json().await;
        assert_eq!(greeting, json!({ "text": "welcome to blue" }));
        connection.close().await.expect("the connection closes");
    }
}
"##;

#[test]
fn a_rust_project_serves_each_connection_with_its_own_handler() {
    let dir = tempdir().expect("temp dir");
    let schema_path = dir.path().join("rooms.asyncapi.yaml");
    std::fs::write(&schema_path, SCHEMA).expect("write the schema");
    let output = dir.path().join("api");
    CodegenEngine::execute(CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncHandlers {
            language: TargetLanguage::Rust,
            output: output.clone(),
        },
        dto: None,
    })
    .expect("generation should succeed");
    QualityValidator::new(TargetLanguage::Rust)
        .run_rust_project_tests(&output, RUST)
        .unwrap_or_else(|error| panic!("{error}"));
}
