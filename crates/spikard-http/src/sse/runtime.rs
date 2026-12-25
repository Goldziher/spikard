//! The endpoint of a server-sent events route: the request and the task that produces the events.

use super::config::Settings;
use super::context::SseContext;
use super::{DynSseFactory, DynSseProducer};
use crate::asyncapi::ChannelSchemas;
use crate::connection::{Cancellation, ConnectionId, Handshake};
use crate::error::Error;
use crate::server::connection_limit::ConnectionPermit;
use axum::extract::Request;
use axum::response::Response;
use axum::routing::{MethodRouter, get};
use std::sync::Arc;
use tokio_util::sync::DropGuard;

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
    })
}

/// Start the producer and stream its events.
///
/// - A task owns the producer. It waits for `Connection::cancellation` first and for the next event second, and does the
///   same when the channel of `Settings::buffer` events is full.
/// - The body owns the receiver and `Connection::guard`, so a client that goes away cancels the connection.
/// - The task calls `on_disconnect` once on every path, inside `shield_task`, after `Connection::cancellation` has fired.
/// - An event that `ChannelSchemas::check_outbound` refuses is dropped and logged without its data. The stream goes on.
/// - The extensions of the response hold an `IdleLimit`. It limits the time without an event; the comments of
///   `Settings::keep_alive` do not count.
/// - The connection holds its permit until the producer is gone.
fn stream(connection: Connection) -> Response {
    let _ = connection;
    todo!("start the producer and stream its events")
}
