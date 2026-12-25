use axum::body::Body;
use axum::http::Request;
use axum::routing::get;
use serde_json::{Value, json};
use spikard::testing::{SseStream, TestServer, WebSocketMessage};
use spikard::{
    App, ChannelSchemas, HandlerError, HttpResponse, SseConfig, SseContext, SseEvent, SseEventProducer, SseRoute,
    WebSocketConfig, WebSocketContext, WebSocketHandler, WebSocketPayload, WebSocketRoute, WebSocketSender,
    get as spikard_get,
};

struct EchoWs;

impl WebSocketHandler for EchoWs {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), HandlerError> {
        socket.send(message).await.map_err(HandlerError::internal)
    }
}

/// Greets with the path parameter, then answers each message with its number on this connection.
struct RoomCounter {
    room: String,
    received: u32,
}

impl WebSocketHandler for RoomCounter {
    async fn on_open(&mut self, socket: &WebSocketSender) -> Result<(), HandlerError> {
        socket
            .send_json(&json!({"room": self.room}))
            .await
            .map_err(HandlerError::internal)
    }

    async fn on_message(&mut self, socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), HandlerError> {
        self.received += 1;
        socket.send_json(&self.received).await.map_err(HandlerError::internal)
    }
}

/// Counts from `next` up to `end`, which it leaves out.
struct CounterSse {
    next: u32,
    end: u32,
}

impl SseEventProducer for CounterSse {
    async fn next_event(&mut self) -> Option<SseEvent> {
        if self.next >= self.end {
            return None;
        }
        let event = SseEvent::new(json!({"count": self.next}));
        self.next += 1;
        Some(event)
    }
}

/// Sends the prepared values, then ends.
struct Prepared(std::vec::IntoIter<Value>);

impl SseEventProducer for Prepared {
    async fn next_event(&mut self) -> Option<SseEvent> {
        self.0.next().map(SseEvent::new)
    }
}

fn request(path: &str) -> Request<Body> {
    Request::builder().uri(path).body(Body::empty()).expect("request")
}

async fn events(server: &TestServer, request: Request<Body>) -> Vec<Value> {
    let snapshot = server.call(request).await.expect("snapshot");
    assert_eq!(snapshot.status, 200);
    SseStream::from_response(&snapshot)
        .expect("event stream")
        .events_as_json()
        .expect("JSON events")
}

#[tokio::test]
async fn app_testing_server_supports_http_sse_and_websocket_helpers() {
    let mut app = App::new();

    app.route(spikard_get("hello"), |_ctx| async move { Ok(HttpResponse::text("ok")) })
        .expect("route");

    app.sse("events", |_: SseContext| async { Ok(CounterSse { next: 0, end: 2 }) })
        .expect("SSE route");
    app.websocket("ws", |_: WebSocketContext| async { Ok(EchoWs) })
        .expect("WebSocket route");

    let router = app
        .merge_axum_router(axum::Router::new().route("/extra", get(|| async { "extra" })))
        .into_router()
        .expect("router");

    let server = TestServer::from_router(router).expect("server");

    let snapshot = server.call(request("/hello")).await.expect("snapshot");
    assert_eq!(snapshot.status, 200);
    assert_eq!(snapshot.text().expect("text"), "ok");

    assert_eq!(
        events(&server, request("/events")).await,
        [json!({"count": 0}), json!({"count": 1})]
    );

    let extra = server.call(request("/extra")).await.expect("snapshot");
    assert_eq!(extra.text().expect("text"), "extra");

    let mut ws = server.connect_websocket("/ws").await;
    ws.send_json(&json!({"hello": "ws"})).await;
    let msg = ws.receive_message().await;
    assert_eq!(msg.as_json().expect("json")["hello"], "ws");
    assert!(!msg.is_close());
    assert!(matches!(msg, WebSocketMessage::Text(_)));
    let _ = ws.close().await;
}

#[tokio::test]
async fn each_websocket_connection_has_its_own_handler_and_context() {
    let mut app = App::new();
    app.websocket("/rooms/{room}", |context: WebSocketContext| async move {
        let room = context.request().path_params().get("room").cloned().unwrap_or_default();
        Ok(RoomCounter { room, received: 0 })
    })
    .expect("WebSocket route");
    let server = TestServer::from_app(app).expect("server");

    let mut first = server.connect_websocket("/rooms/one").await;
    let mut second = server.connect_websocket("/rooms/two").await;
    assert_eq!(first.receive_json::<Value>().await, json!({"room": "one"}));
    assert_eq!(second.receive_json::<Value>().await, json!({"room": "two"}));

    for expected in [1, 2] {
        first.send_text("next").await;
        assert_eq!(first.receive_json::<u32>().await, expected);
    }
    second.send_text("next").await;
    assert_eq!(second.receive_json::<u32>().await, 1);
}

#[tokio::test]
async fn each_sse_connection_gets_every_event() {
    let mut app = App::new();
    app.sse("/count", |_: SseContext| async { Ok(CounterSse { next: 1, end: 4 }) })
        .expect("SSE route");
    let server = TestServer::from_app(app).expect("server");

    for _ in 0..2 {
        assert_eq!(
            events(&server, request("/count")).await,
            [json!({"count": 1}), json!({"count": 2}), json!({"count": 3})]
        );
    }
}

/// A factory that continues after the last event of the client.
async fn resume_count(context: SseContext) -> Result<CounterSse, HandlerError> {
    let last = match context.last_event_id() {
        Some(id) => id.parse::<u32>().map_err(|_| HandlerError::BadRequest {
            detail: "Last-Event-ID is not a number".to_string(),
        })?,
        None => 0,
    };
    Ok(CounterSse { next: last + 1, end: 4 })
}

#[tokio::test]
async fn an_sse_client_resumes_after_its_last_event() {
    let mut app = App::new();
    app.sse("/count", resume_count).expect("SSE route");
    let server = TestServer::from_app(app).expect("server");
    let resume = |id: &str| {
        Request::builder()
            .uri("/count")
            .header("last-event-id", id)
            .body(Body::empty())
            .expect("request")
    };

    assert_eq!(events(&server, resume("2")).await, [json!({"count": 3})]);

    let refused = server.call(resume("two")).await.expect("snapshot");
    assert_eq!(refused.status, 400);
    assert_eq!(
        refused.json().expect("problem")["detail"],
        "Last-Event-ID is not a number"
    );
}

#[tokio::test]
async fn a_websocket_route_checks_messages_with_its_schemas() {
    let schema = json!({"type": "object", "required": ["text"], "properties": {"text": {"type": "string"}}});
    let schemas = ChannelSchemas::new(Some(&schema), None).expect("valid schema");
    let mut app = App::new();
    app.websocket_route(WebSocketRoute::new("/chat", |_: WebSocketContext| async { Ok(EchoWs) }).schemas(schemas))
        .expect("WebSocket route");
    let server = TestServer::from_app(app).expect("server");

    let mut socket = server.connect_websocket("/chat").await;
    socket.send_json(&json!({"text": 7})).await;
    let problem = socket.receive_json::<Value>().await;
    assert_eq!(problem["status"], 422);
    assert_eq!(problem["code"], "validation_error");

    socket.send_json(&json!({"text": "hello"})).await;
    assert_eq!(socket.receive_json::<Value>().await, json!({"text": "hello"}));
}

#[tokio::test]
async fn an_sse_route_drops_an_event_that_does_not_match_its_schema() {
    let schemas = ChannelSchemas::new(None, Some(&json!({"type": "integer"}))).expect("valid schema");
    let mut app = App::new();
    app.sse_route(
        SseRoute::new("/numbers", |_: SseContext| async {
            Ok(Prepared(vec![json!(1), json!("two"), json!(3)].into_iter()))
        })
        .schemas(schemas),
    )
    .expect("SSE route");
    let server = TestServer::from_app(app).expect("server");

    assert_eq!(events(&server, request("/numbers")).await, [json!(1), json!(3)]);
}

#[test]
fn an_invalid_setting_of_a_connection_route_fails_the_build() {
    let mut websocket = App::new();
    websocket
        .websocket_route(
            WebSocketRoute::new("/chat", |_: WebSocketContext| async { Ok(EchoWs) }).config(WebSocketConfig {
                send_buffer: Some(0),
                ..WebSocketConfig::default()
            }),
        )
        .expect("the settings are checked later");
    let mut sse = App::new();
    sse.sse_route(
        SseRoute::new("/count", |_: SseContext| async { Ok(CounterSse { next: 0, end: 1 }) }).config(SseConfig {
            buffer: Some(0),
            ..SseConfig::default()
        }),
    )
    .expect("the settings are checked later");

    for (app, field) in [
        (websocket, "routes[/chat].websocket.send_buffer"),
        (sse, "routes[/count].sse.buffer"),
    ] {
        let error = app.into_router().expect_err(field).to_string();
        assert!(error.contains(field), "{error}");
    }
}
