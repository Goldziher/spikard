//! The endpoint of a server-sent events route: the request and the task that produces the events.

use super::config::Settings;
use super::context::SseContext;
use super::{DynSseFactory, DynSseProducer, SseEvent};
use crate::asyncapi::ChannelSchemas;
use crate::connection::{Cancellation, ConnectionId, Handshake};
use crate::error::Error;
use crate::response::sse_event_into_axum;
use crate::server::connection_limit::ConnectionPermit;
use crate::server::idle::{IdleLimit, end_when_silent};
use crate::server::layers::shield::shield_task;
use axum::extract::Request;
use axum::response::sse::{KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get};
use futures_util::{Stream, StreamExt};
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::sync::mpsc;
use tokio_util::sync::DropGuard;
use tokio_util::task::TaskTracker;
use tracing::{debug, error};

/// Most failures of one event that a log entry lists.
const MAX_LOGGED_FAILURES: usize = 20;

/// Everything that the connections of one route share.
pub(super) struct Endpoint {
    pub(super) template: Arc<str>,
    pub(super) factory: Arc<dyn DynSseFactory>,
    pub(super) schemas: Option<ChannelSchemas>,
    pub(super) settings: Settings,
}

/// An accepted connection, before its first event.
struct Connection {
    endpoint: Arc<Endpoint>,
    producer: Box<dyn DynSseProducer>,
    id: ConnectionId,
    /// What the application holds. It fires at the latest when `guard` is dropped.
    cancellation: Cancellation,
    guard: DropGuard,
    /// Counts the connection until it is dropped
    permit: ConnectionPermit,
    /// The server waits for the producers in it
    handlers: TaskTracker,
}

/// Build the service of a route.
pub(super) fn service(endpoint: Endpoint) -> MethodRouter {
    let endpoint = Arc::new(endpoint);
    get(move |request: Request| serve(Arc::clone(&endpoint), request))
}

/// Answer a request with a stream, with 503 if the route already has the maximum number of connections, or with the error
/// of the factory.
async fn serve(endpoint: Arc<Endpoint>, request: Request) -> Response {
    accept(endpoint, request).await.map_or_else(Error::into_axum, stream)
}

async fn accept(endpoint: Arc<Endpoint>, mut request: Request) -> Result<Connection, Error> {
    let permit = endpoint.settings.connections.try_acquire()?;
    let handshake = Handshake::take(request.extensions_mut(), &endpoint.template)?;
    // The guard exists before the factory runs, so a client that goes away in the meantime ends what it started. ~keep
    let guard = handshake.cancellation.guard();
    let producer = endpoint.factory.dyn_connect(SseContext::new(&handshake)).await?;
    Ok(Connection {
        endpoint,
        producer,
        id: handshake.id,
        cancellation: handshake.cancellation,
        guard,
        permit,
        handlers: handshake.handlers,
    })
}

/// Start the producer and stream its events.
///
/// The task of [`run_producer`] owns the producer, and the body owns the other end of the queue. The producer is not
/// polled by the body, because a body that is dropped cannot run `on_disconnect`.
fn stream(connection: Connection) -> Response {
    let Connection {
        endpoint,
        producer,
        id,
        cancellation,
        guard,
        permit,
        handlers,
    } = connection;
    debug!(connection_id = %id, "SSE client connected");

    let (events, queue) = mpsc::channel(endpoint.settings.buffer);
    let idle = IdleLimit::default();
    let queue = EventQueue {
        events: queue,
        _guard: guard,
    };
    let body =
        Sse::new(end_when_silent(queue, idle.clone()).map(|event| Ok::<_, Infallible>(sse_event_into_axum(&event))));
    // The comments are added after the limit of the silence, so they do not count as events. ~keep
    let mut response = match &endpoint.settings.keep_alive {
        Some((interval, text)) => body
            .keep_alive(KeepAlive::new().interval(*interval).text(text))
            .into_response(),
        None => body.into_response(),
    };
    response.extensions_mut().insert(idle);

    let producing = run_producer(endpoint, producer, id, events, cancellation, permit);
    handlers.spawn(producing);
    response
}

/// The events that wait for the client.
///
/// It is dropped with the body, and also when the stream ends. Both cancel the connection.
struct EventQueue {
    events: mpsc::Receiver<SseEvent>,
    _guard: DropGuard,
}

impl Stream for EventQueue {
    type Item = SseEvent;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<SseEvent>> {
        self.events.poll_recv(context)
    }
}

/// Queue the events of a producer until its connection is over, and tell the producer.
///
/// `permit` counts the connection until the producer is gone.
async fn run_producer(
    endpoint: Arc<Endpoint>,
    mut producer: Box<dyn DynSseProducer>,
    id: ConnectionId,
    events: mpsc::Sender<SseEvent>,
    cancellation: Cancellation,
    permit: ConnectionPermit,
) {
    let _permit = permit;
    let queueing = queue_events(producer.as_mut(), endpoint.schemas.as_ref(), id, events);
    // The cancellation also ends a call of the producer that still waits, and a wait for room in the queue. ~keep
    shield_task(async {
        tokio::select! {
            biased;
            () = cancellation.cancelled() => {}
            () = queueing => {}
        }
    })
    .await;

    // The client still gets the events in the queue. The connection is over when the body has sent them. ~keep
    cancellation.cancelled().await;
    debug!(connection_id = %id, "SSE stream ended");
    shield_task(producer.dyn_disconnect()).await;
}

/// Move events to the queue, and wait while it is full. Returns after the last event, or when the queue is gone.
///
/// An event that does not match the schemas is logged without its data and not sent.
async fn queue_events(
    producer: &mut dyn DynSseProducer,
    schemas: Option<&ChannelSchemas>,
    id: ConnectionId,
    events: mpsc::Sender<SseEvent>,
) {
    while let Some(event) = producer.dyn_next_event().await {
        let checked = schemas.map_or(Ok(()), |schemas| {
            schemas.check_outbound(event.event_type(), event.data())
        });
        if let Err(failures) = checked {
            // The other parts of a failure can hold data of the event. ~keep
            let logged: Vec<String> = failures
                .iter()
                .take(MAX_LOGGED_FAILURES)
                .map(|failure| format!("{}: {}", failure.loc.join("."), failure.error_type))
                .collect();
            error!(
                connection_id = %id,
                event_type = event.event_type(),
                count = failures.len(),
                failures = ?logged,
                "an event does not match the schemas of its channel and was not sent"
            );
            // A producer that is always ready would otherwise keep the thread. ~keep
            tokio::task::yield_now().await;
            continue;
        }
        if events.send(event).await.is_err() {
            return;
        }
    }
}
