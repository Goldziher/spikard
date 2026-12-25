//! The endpoint of a server-sent events route: the request and the task that produces the events.

use super::config::Settings;
use super::context::SseContext;
use super::{DynSseFactory, DynSseProducer, SseEvent};
use crate::asyncapi::ChannelSchemas;
use crate::connection::{Cancellation, ConnectionId, Handshake};
use crate::error::{Error, loggable_failures};
use crate::response::sse_event_into_axum;
use crate::server::connection_limit::ConnectionPermit;
use crate::server::idle::{IdleLimit, end_when_silent};
use crate::server::layers::shield::shield_task;
use crate::server::pipeline::{EventsEnd, sse_connection_span};
use crate::telemetry::metrics::{ActiveStream, StreamKind};
use axum::extract::Request;
use axum::response::sse::{KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get};
use futures_util::{Stream, StreamExt};
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use tokio::sync::mpsc;
use tokio_util::sync::{CancellationToken, DropGuard};
use tokio_util::task::TaskTracker;
use tracing::{Instrument, Span, debug, error};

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
    /// Fires when the server aborts its connections, but not when only this one ends
    abort: CancellationToken,
    /// Counts the connection until it is dropped
    permit: ConnectionPermit,
    /// Counts the connection in the metrics until it is dropped
    active: ActiveStream,
    span: Span,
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
    let active = ActiveStream::open(request.extensions(), &endpoint.template, StreamKind::Sse);
    Ok(Connection {
        endpoint,
        producer,
        id: handshake.id,
        cancellation: handshake.cancellation,
        guard,
        abort: handshake.abort,
        permit,
        active,
        span: sse_connection_span(handshake.id),
        handlers: handshake.handlers,
    })
}

/// Start the producer and stream its events.
///
/// The task of [`Producing`] owns the producer, and the body owns the other end of the queue. The producer is not
/// polled by the body, because a body that is dropped cannot run `on_disconnect`.
fn stream(connection: Connection) -> Response {
    let Connection {
        endpoint,
        producer,
        id,
        cancellation,
        guard,
        abort,
        permit,
        active,
        span,
        handlers,
    } = connection;
    span.in_scope(|| debug!(connection_id = %id, "SSE client connected"));

    let (events, queue) = mpsc::channel(endpoint.settings.buffer);
    let idle = IdleLimit::default();
    let queue = EventQueue {
        events: queue,
        _guard: guard,
    };
    let sent = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&sent);
    let body = Sse::new(end_when_silent(queue, idle.clone()).map(move |event| {
        counter.fetch_add(1, Ordering::Relaxed);
        Ok::<_, Infallible>(sse_event_into_axum(&event))
    }));
    // The comments are added after the limit of the silence, so they do not count as events. ~keep
    let mut response = match &endpoint.settings.keep_alive {
        Some((interval, text)) => body
            .keep_alive(KeepAlive::new().interval(*interval).text(text))
            .into_response(),
        None => body.into_response(),
    };
    response.extensions_mut().insert(idle);

    let producing = Producing {
        endpoint,
        producer,
        id,
        cancellation,
        abort,
        sent,
        span: span.clone(),
        _permit: permit,
        _active: active,
    };
    handlers.spawn(producing.run(events).instrument(span));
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

/// The task of a connection.
struct Producing {
    endpoint: Arc<Endpoint>,
    producer: Box<dyn DynSseProducer>,
    id: ConnectionId,
    cancellation: Cancellation,
    abort: CancellationToken,
    /// The events that the body took from the queue
    sent: Arc<AtomicU64>,
    span: Span,
    /// Both count the connection until the producer is gone
    _permit: ConnectionPermit,
    _active: ActiveStream,
}

impl Producing {
    /// Queue the events of the producer until its connection is over, and tell the producer.
    async fn run(mut self, events: mpsc::Sender<SseEvent>) {
        let queueing = queue_events(self.producer.as_mut(), self.endpoint.schemas.as_ref(), self.id, events);
        let cancelled = self.cancellation.cancelled();
        // The cancellation also ends a call of the producer that still waits, and a wait for room in the queue. ~keep
        let end = shield_task(async {
            tokio::select! {
                biased;
                () = cancelled => EventsEnd::Dropped,
                end = queueing => end,
            }
        })
        .await
        .unwrap_or(EventsEnd::HandlerFailed);

        // The client still gets the events in the queue. The connection is over when the body has sent them. ~keep
        self.cancellation.cancelled().await;
        let end = if end == EventsEnd::Dropped && self.abort.is_cancelled() {
            EventsEnd::Shutdown
        } else {
            end
        };
        end.record(&self.span, self.sent.load(Ordering::Relaxed));
        debug!(connection_id = %self.id, "SSE stream ended");
        shield_task(self.producer.dyn_disconnect()).await;
    }
}

/// Move events to the queue, and wait while it is full. Returns after the last event, or when the queue is gone.
///
/// An event that does not match the schemas is logged without its data and not sent.
async fn queue_events(
    producer: &mut dyn DynSseProducer,
    schemas: Option<&ChannelSchemas>,
    id: ConnectionId,
    events: mpsc::Sender<SseEvent>,
) -> EventsEnd {
    while let Some(event) = producer.dyn_next_event().await {
        let checked = schemas.map_or(Ok(()), |schemas| {
            schemas.check_outbound(event.event_type(), event.data())
        });
        if let Err(failures) = checked {
            error!(
                connection_id = %id,
                event_type = event.event_type(),
                count = failures.len(),
                failures = ?loggable_failures(&failures),
                "an event does not match the schemas of its channel and was not sent"
            );
            // A producer that is always ready would otherwise keep the thread. ~keep
            tokio::task::yield_now().await;
            continue;
        }
        if events.send(event).await.is_err() {
            return EventsEnd::Dropped;
        }
    }
    EventsEnd::Completed
}
