//! Runs the runtime cases of `fixtures/asyncapi.json`: routes that check their messages with the schemas of an
//! `AsyncAPI` channel.

#[path = "common/log_capture.rs"]
mod log_capture;

use axum_test::{TestServer, TestServerConfig, Transport};
use log_capture::CapturedLogs;
use serde_json::{Value, json};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    AsyncApiError, Error, ProblemDetails, ServerConfig, SseContext, SseEvent, SseEventProducer, SseRoute, TrySendError,
    WebSocketContext, WebSocketHandler, WebSocketHandlerFactory, WebSocketPayload, WebSocketRoute, WebSocketSendError,
    WebSocketSender,
};
use std::collections::VecDeque;
use std::sync::LazyLock;

/// What this binary logs. The two tests that read it look for different messages.
static LOGS: LazyLock<CapturedLogs> = LazyLock::new(CapturedLogs::install_globally);

const FIXTURES: &str = include_str!("../../../fixtures/asyncapi.json");

/// The `asyncapi` block of a fixture.
fn fixture(id: &str) -> Value {
    let fixtures: Vec<Value> = serde_json::from_str(FIXTURES).expect("the fixtures are JSON");
    let fixture = fixtures.into_iter().find(|fixture| fixture["id"] == id).expect(id);
    fixture["asyncapi"].clone()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().expect("a list")
}

fn channel(fixture: &Value) -> &str {
    fixture["runtime"]["channel"].as_str().expect("a channel")
}

/// Serve `factory` as the channel of a fixture.
fn serve_websocket(fixture: &Value, factory: impl WebSocketHandlerFactory) -> TestServer {
    let route = WebSocketRoute::new("/chat", factory)
        .from_asyncapi(&fixture["spec"], channel(fixture))
        .expect("the channel has schemas");
    let mut builder = RouterBuilder::new(ServerConfig::default());
    builder.websocket(route);
    TestServer::new_with_config(
        builder.build().expect("valid routes").into_router(),
        TestServerConfig {
            transport: Some(Transport::HttpRandomPort),
            ..TestServerConfig::default()
        },
    )
}

/// Answers each message with its text and the number of messages so far.
struct Echo {
    handled: u32,
}

impl WebSocketHandler for Echo {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        self.handled += 1;
        let message: Value = message.json()?;
        let reply = json!({"text": message["text"], "handled": self.handled});
        socket.send_json(&reply).await.map_err(Error::internal)
    }
}

#[tokio::test]
async fn invalid_inbound_message_is_rejected() {
    let fixture = fixture("asyncapi_runtime_ws_reject");
    let server = serve_websocket(&fixture, |_: WebSocketContext| async { Ok(Echo { handled: 0 }) });
    let mut client = server.get_websocket("/chat").await.into_websocket().await;
    let mut rejected = 0;

    for exchange in list(&fixture["runtime"]["exchanges"]) {
        client.send_json(&exchange["send"]).await;
        let answer: Value = client.receive_json().await;

        let Some(expected) = exchange.get("problem") else {
            assert_eq!(answer, exchange["reply"]);
            assert_eq!(answer["handled"], fixture["expected"]["handled"]);
            continue;
        };
        rejected += 1;
        let problem: ProblemDetails = serde_json::from_value(answer).expect("a problem document");
        assert_eq!(json!(problem.status), expected["status"]);
        assert_eq!(json!(problem.code), expected["code"]);
        let locations: Vec<_> = problem.errors.iter().map(|error| &error.loc).collect();
        assert_eq!(json!(locations), expected["locations"]);
        assert!(problem.errors.iter().all(|error| error.input.is_none()));
    }

    assert_eq!(rejected, 2);
}

/// Sends a reply without the field `handled` in two ways, and then says how often the sender refused it.
struct Careless;

impl WebSocketHandler for Careless {
    async fn on_message(&mut self, socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        let incomplete = json!({"text": "incomplete"});
        let mut refused = 0;
        if matches!(socket.send_json(&incomplete).await, Err(WebSocketSendError::Schema(_))) {
            refused += 1;
        }
        let incomplete = WebSocketPayload::Text(incomplete.to_string());
        if matches!(socket.try_send(incomplete), Err(TrySendError::Rejected(_))) {
            refused += 1;
        }
        let reply = json!({"text": "complete", "handled": refused});
        socket.send_json(&reply).await.map_err(Error::internal)
    }
}

#[tokio::test]
async fn invalid_outbound_websocket_message_is_refused() {
    let logs = &*LOGS;
    let fixture = fixture("asyncapi_runtime_ws_reject");
    let server = serve_websocket(&fixture, |_: WebSocketContext| async { Ok(Careless) });
    let mut client = server.get_websocket("/chat").await.into_websocket().await;

    client
        .send_json(&json!({"text": "hello", "author": {"name": "Ada"}}))
        .await;

    // The first message on the wire is the last one of the handler. ~keep
    let answer: Value = client.receive_json().await;
    assert_eq!(answer, json!({"text": "complete", "handled": 2}));
    let refused: Vec<_> = logs
        .events()
        .into_iter()
        .filter(|event| event.has_message("a message does not match the schemas of its channel and was not sent"))
        .collect();
    assert_eq!(refused.len(), 2, "{refused:?}");
    for event in &refused {
        assert!(event.field("websocket.connection.id").is_some(), "{event:?}");
        assert_eq!(event.field("count"), Some("1"));
        assert_eq!(event.field("failures"), Some(r#"["body.handled: missing"]"#));
    }
    // The text of a refused message. ~keep
    assert!(!format!("{refused:?}").contains("incomplete"), "{refused:?}");
}

struct Script(VecDeque<SseEvent>);

impl SseEventProducer for Script {
    async fn next_event(&mut self) -> Option<SseEvent> {
        self.0.pop_front()
    }
}

fn script(events: &Value) -> Script {
    let events = list(events)
        .iter()
        .map(|event| {
            let name = event["event"].as_str().expect("an event name");
            SseEvent::with_type(name, event["data"].clone()).expect("a valid name")
        })
        .collect();
    Script(events)
}

/// The events of a stream in the form that the fixtures use.
fn read_events(stream: &str) -> Vec<Value> {
    stream
        .split("\n\n")
        .filter(|event| !event.is_empty())
        .map(|event| {
            let field = |name: &str| {
                let line = event.lines().find_map(|line| line.strip_prefix(name));
                line.unwrap_or_else(|| panic!("no {name} in {event:?}")).trim()
            };
            let data: Value = serde_json::from_str(field("data:")).expect("JSON data");
            json!({"event": field("event:"), "data": data})
        })
        .collect()
}

#[tokio::test]
async fn invalid_outbound_sse_event_is_dropped() {
    let logs = &*LOGS;
    let fixture = fixture("asyncapi_runtime_sse_drop");
    let events = fixture["runtime"]["events"].clone();
    let route = SseRoute::new("/orders", move |_: SseContext| {
        let script = script(&events);
        async move { Ok(script) }
    })
    .from_asyncapi(&fixture["spec"], channel(&fixture))
    .expect("the channel has schemas");
    let mut builder = RouterBuilder::new(ServerConfig::default());
    builder.sse(route);
    let server = TestServer::new(builder.build().expect("valid routes").into_router());

    let stream = server.get("/orders").await.text();

    assert_eq!(json!(read_events(&stream)), fixture["expected"]["delivered"]);
    assert!(!stream.contains("validation_error"), "{stream}");
    let dropped: Vec<_> = logs
        .events()
        .into_iter()
        .filter(|event| {
            event
                .field("message")
                .is_some_and(|message| message.contains("event does not match the schema"))
        })
        .collect();
    assert_eq!(dropped.len(), 2, "{dropped:?}");
    // The data of a dropped event. ~keep
    assert!(!format!("{dropped:?}").contains("four"), "{dropped:?}");
}

#[test]
fn a_route_from_an_unknown_channel_is_refused() {
    let fixture = fixture("asyncapi_runtime_ws_reject");

    let route = WebSocketRoute::new("/chat", |_: WebSocketContext| async { Ok(Careless) });
    let error = route
        .from_asyncapi(&fixture["spec"], "chat/lobby")
        .expect_err("no such channel");

    assert!(
        matches!(&error, AsyncApiError::UnknownChannel(name) if name == "chat/lobby"),
        "{error}"
    );
}

#[test]
fn an_event_stream_from_a_channel_that_only_receives_is_refused() {
    let mut fixture = fixture("asyncapi_runtime_ws_reject");
    fixture["spec"]["operations"]
        .as_object_mut()
        .expect("operations")
        .remove("sendEcho")
        .expect("the operation that sends");

    let route = SseRoute::new("/chat", |_: SseContext| async { Ok(script(&json!([]))) });
    let error = route
        .from_asyncapi(&fixture["spec"], channel(&fixture))
        .expect_err("nothing to check the events with");

    assert!(
        matches!(&error, AsyncApiError::NoOutboundMessages(name) if name == "chat/room"),
        "{error}"
    );
}
