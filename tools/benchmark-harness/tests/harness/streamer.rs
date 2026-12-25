//! What an app must serve for the stream workloads, on the handlers of spikard-http.
//!
//! The tests run it in process, and `examples/stream_app.rs` as an app of its own.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{Request, Response, header};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use spikard_http::{
    Handler, HandlerResult, JsonRpcConfig, JsonRpcMethodInfo, Method, RequestData, Route, Server, ServerConfig,
    SseEvent, SseEventProducer, SseState, WebSocketHandler, WebSocketState, sse_handler, websocket_handler,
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
    next: AtomicU64,
    streams: Streams,
}

impl Tokens {
    fn new(plan: Plan, streams: Streams) -> Self {
        streams.open.fetch_add(1, Ordering::Relaxed);
        Self {
            text: "x".repeat(plan.bytes),
            plan,
            next: AtomicU64::new(0),
            streams,
        }
    }

    /// The sequence number to send as event number `index`.
    fn sequence(&self, index: u64) -> u64 {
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
    async fn next_event(&self) -> Option<SseEvent> {
        let index = self.next.fetch_add(1, Ordering::Relaxed);
        let sequence = self.sequence(index);
        if sequence >= self.plan.events {
            return None;
        }
        if index > 0 && self.plan.interval_ms > 0 {
            tokio::time::sleep(Duration::from_millis(self.plan.interval_ms)).await;
        }
        let data = json!({ "stream": self.plan.stream, "sequence": sequence, "text": self.text });
        Some(SseEvent::with_type("token", data).with_id(sequence.to_string()))
    }
}

/// A producer has no name for the connection it serves, so each stream gets its own.
async fn events(State(streams): State<Streams>, Query(plan): Query<Plan>) -> impl IntoResponse {
    sse_handler(State(SseState::new(Tokens::new(plan, streams)))).await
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
    async fn handle_message(&self, message: Value) -> Option<Value> {
        Some(self.answer(message))
    }
}

impl Handler for Echo {
    fn call(
        &self,
        _request: Request<Body>,
        data: RequestData,
    ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            Ok(Response::builder()
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(self.answer(data.body.as_ref().clone()).to_string()))
                .expect("a valid response"))
        })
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
    let handler: Arc<dyn Handler> = Arc::new(Echo(fault));
    let json_rpc = Server::with_handlers(config, vec![(echo, handler)]).expect("a valid route");

    let streams = Router::new()
        .route("/streams/sse", get(events))
        .route("/streams/sse/open", get(open_streams))
        .with_state(Streams {
            open: Arc::default(),
            fault,
        });
    let websocket = Router::new()
        .route("/streams/websocket", get(websocket_handler::<Echo>))
        .with_state(WebSocketState::new(Echo(fault)));
    json_rpc.merge(streams).merge(websocket)
}
