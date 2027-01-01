//! What an app must serve for the stream workloads, on the handlers of spikard-http.
//!
//! The tests run it in process, and `examples/stream_app.rs` as an app of its own.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    Error, Handler, HandlerResult, HttpResponse, JsonRpcConfig, JsonRpcMethodInfo, Method, RequestData, Route,
    RouteMetadata, ServerConfig, SseContext, SseEvent, SseEventProducer, SseRoute, WebSocketContext, WebSocketHandler,
    WebSocketPayload, WebSocketRoute, WebSocketSender,
};

/// The event of a stream that is left out or misplaced. The check before the load does not read that far.
const FAULTY_EVENT: u64 = 5;

/// What the app does wrong, to show that the driver notices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "the example uses only some of the faults")]
pub enum Fault {
    None,
    /// Every stream lacks one event.
    DropEvent,
    /// Two events of every stream change places.
    SwapEvents,
    /// Streams are counted as open for ever.
    LeakStreams,
    /// The answer to a WebSocket message or a JSON-RPC call is another one.
    WrongEcho,
}

/// The query of an event stream.
#[derive(Debug, Clone, Deserialize)]
struct Plan {
    stream: u32,
    events: u64,
    interval_ms: u64,
    bytes: usize,
}

#[derive(Clone)]
struct Streams {
    open: Arc<AtomicU64>,
    fault: Fault,
}

/// The events of one stream. The server drops it with the stream.
struct Tokens {
    plan: Plan,
    text: String,
    next: u64,
    streams: Streams,
}

impl Tokens {
    fn new(plan: Plan, streams: Streams) -> Self {
        streams.open.fetch_add(1, Ordering::Relaxed);
        Self {
            text: "x".repeat(plan.bytes),
            plan,
            next: 0,
            streams,
        }
    }

    /// The sequence number to send as event number `index`.
    const fn sequence(&self, index: u64) -> u64 {
        match self.streams.fault {
            Fault::DropEvent if index >= FAULTY_EVENT => index + 1,
            Fault::SwapEvents if index == FAULTY_EVENT => index + 1,
            Fault::SwapEvents if index == FAULTY_EVENT + 1 => index - 1,
            _ => index,
        }
    }
}

impl Drop for Tokens {
    fn drop(&mut self) {
        if self.streams.fault != Fault::LeakStreams {
            self.streams.open.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

impl SseEventProducer for Tokens {
    async fn next_event(&mut self) -> Option<SseEvent> {
        let index = self.next;
        self.next += 1;
        let sequence = self.sequence(index);
        if sequence >= self.plan.events {
            return None;
        }
        if index > 0 && self.plan.interval_ms > 0 {
            tokio::time::sleep(Duration::from_millis(self.plan.interval_ms)).await;
        }
        let data = json!({ "stream": self.plan.stream, "sequence": sequence, "text": self.text });
        let event = SseEvent::with_type("token", data).and_then(|event| event.with_id(sequence.to_string()));
        Some(event.expect("neither the type nor the id has a line break"))
    }
}

fn plan(request: &RequestData) -> Result<Plan, Error> {
    serde_json::from_value(request.query().clone()).map_err(|error| Error::BadRequest {
        detail: error.to_string(),
    })
}

async fn open_streams(State(streams): State<Streams>) -> Json<u64> {
    Json(streams.open.load(Ordering::Relaxed))
}

struct Echo(Fault);

impl Echo {
    fn answer(&self, mut message: Value) -> Value {
        if self.0 == Fault::WrongEcho {
            message["number"] = json!(u64::MAX);
        }
        message
    }
}

impl WebSocketHandler for Echo {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        let answer = self.answer(message.json()?);
        socket.send_json(&answer).await.map_err(Error::internal)
    }
}

impl Handler for Echo {
    fn call(&self, data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(HttpResponse::json(self.answer(data.json()?.clone()))) })
    }
}

/// The endpoints of the stream workloads.
pub fn router(fault: Fault) -> Router {
    let echo = Route {
        method: Method::Post,
        path: "/echo".to_string(),
        handler_name: "echo".to_string(),
        jsonrpc_method: Some(JsonRpcMethodInfo {
            method_name: "echo".to_string(),
            description: None,
            params_schema: None,
            result_schema: None,
            deprecated: false,
            tags: Vec::new(),
        }),
        ..Route::default()
    };
    let config = ServerConfig {
        jsonrpc: Some(JsonRpcConfig::default()),
        ..ServerConfig::default()
    };
    // Only the API documents read it, and the app serves none.
    let metadata = RouteMetadata::default();
    let streams = Streams {
        open: Arc::default(),
        fault,
    };
    let open = Router::new()
        .route("/streams/sse/open", get(open_streams))
        .with_state(streams.clone());
    let events = move |context: SseContext| {
        let streams = streams.clone();
        async move { Ok(Tokens::new(plan(context.request())?, streams)) }
    };

    let mut builder = RouterBuilder::new(config);
    builder
        .route(echo, metadata, Arc::new(Echo(fault)))
        .expect("a valid route")
        .sse(SseRoute::new("/streams/sse", events))
        .websocket(WebSocketRoute::new(
            "/streams/websocket",
            move |_: WebSocketContext| async move { Ok(Echo(fault)) },
        ))
        .attach(open);
    builder.build().expect("valid routes").into_router()
}
