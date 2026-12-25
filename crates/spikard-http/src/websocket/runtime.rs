//! The endpoint of a WebSocket route: the handshake and the tasks of a connection.

use super::config::Settings;
use super::context::WebSocketContext;
use super::message::MessageFormat;
use super::{DynWebSocketFactory, DynWebSocketHandler};
use crate::asyncapi::ChannelSchemas;
use crate::connection::{Cancellation, ConnectionId, Handshake};
use crate::error::Error;
use crate::server::connection_limit::ConnectionPermit;
use crate::server::idle::IdleLimit;
use axum::extract::ws::{WebSocket, WebSocketUpgrade, rejection::WebSocketUpgradeRejection};
use axum::extract::{FromRequestParts, Request};
use axum::http::request::Parts;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use axum::routing::{MethodRouter, get};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::{CancellationToken, DropGuard};
use tracing::trace;

/// How long a connection stays open after the server closed it.
///
/// The rest of the message may still be on its way. If the socket is closed before it is read, the operating
/// system resets the connection and the client can lose the close frame. ~keep
const CLOSE_LINGER: Duration = Duration::from_secs(1);

/// Everything that the connections of one route share.
pub(super) struct Endpoint {
    pub(super) template: Arc<str>,
    pub(super) factory: Arc<dyn DynWebSocketFactory>,
    pub(super) format: MessageFormat,
    pub(super) schemas: Option<ChannelSchemas>,
    pub(super) settings: Settings,
}

/// An accepted connection, before its first message.
struct Connection {
    endpoint: Arc<Endpoint>,
    handler: Box<dyn DynWebSocketHandler>,
    id: ConnectionId,
    /// What the application holds. It fires at the latest when `guard` is dropped.
    cancellation: Cancellation,
    guard: DropGuard,
    /// Fires when the server aborts its connections, but not when only this one ends
    abort: CancellationToken,
    idle: IdleLimit,
    /// Counts the connection until it is dropped
    permit: ConnectionPermit,
}

/// Build the service of a route.
pub(super) fn service(endpoint: Endpoint) -> MethodRouter {
    let endpoint = Arc::new(endpoint);
    get(move |request: Request| serve(Arc::clone(&endpoint), request))
}

/// Answer a handshake.
///
/// The client gets a problem document when the request is not a valid handshake, 403 if the `Origin` header is not
/// allowed, 503 if the route already has the maximum number of connections, and the error of the factory.
async fn serve(endpoint: Arc<Endpoint>, request: Request) -> Response {
    let (mut parts, _) = request.into_parts();
    let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        Ok(upgrade) => upgrade,
        Err(rejection) => return refuse_handshake(&rejection),
    };
    accept(endpoint, parts, upgrade).await.unwrap_or_else(Error::into_axum)
}

async fn accept(endpoint: Arc<Endpoint>, mut parts: Parts, upgrade: WebSocketUpgrade) -> Result<Response, Error> {
    let settings = &endpoint.settings;
    // A proxy in front of the server may end TLS, so the scheme that the client used is not known here. ~keep
    settings.origins.check(&parts.uri, &parts.headers, None)?;
    let permit = settings.connections.try_acquire()?;
    let upgrade = upgrade
        .protocols(settings.subprotocols.iter().cloned())
        .max_frame_size(settings.max_frame_size)
        .max_message_size(settings.max_message_size);
    let protocol = upgrade
        .selected_protocol()
        .and_then(|protocol| protocol.to_str().ok())
        .map(ToString::to_string);

    let handshake = Handshake::take(&mut parts.extensions, &endpoint.template)?;
    // The guard exists before the factory runs, so a client that goes away in the meantime ends what it started. ~keep
    let guard = handshake.cancellation.guard();
    let context = WebSocketContext::new(&handshake, protocol);
    let handler = endpoint.factory.dyn_connect(context).await?;

    let idle = IdleLimit::default();
    let connection = Connection {
        endpoint,
        handler,
        id: handshake.id,
        cancellation: handshake.cancellation,
        guard,
        abort: handshake.abort,
        idle: idle.clone(),
        permit,
    };
    let mut response = upgrade.on_upgrade(move |socket| run(socket, connection));
    response.extensions_mut().insert(idle);
    Ok(response)
}

/// Run a connection until it is over.
///
/// - One task writes: it empties the queue of `WebSocketSender::channel`, sends the pings of `Settings::ping_interval` and
///   sends the close frame. Another one reads and owns the handler. Both end before this returns.
/// - The protocol implementation answers pings.
/// - `Connection::idle` limits the time without a text or a binary message in either direction. Pings, pongs and the close do
///   not count.
/// - `Connection::abort` drops a call of the handler that still runs. The connection stays open until then, because a
///   `stop()` alone does not end it.
/// - `on_close` runs once on every path after `on_open` was called, inside `shield_task`, after `Connection::cancellation` has
///   fired. After an abort it has [`CLOSE_LINGER`].
/// - The text of an error goes to the log and never to the client.
async fn run(socket: WebSocket, connection: Connection) {
    let _ = (socket, connection);
    todo!("run the reader and the writer of the connection")
}

/// The response to a request that is not a valid handshake.
fn refuse_handshake(rejection: &WebSocketUpgradeRejection) -> Response {
    let error = match rejection {
        WebSocketUpgradeRejection::MethodNotGet(_) => Error::MethodNotAllowed {
            allow: vec![Method::GET],
        },
        WebSocketUpgradeRejection::MethodNotConnect(_) => Error::MethodNotAllowed {
            allow: vec![Method::CONNECT],
        },
        _ if rejection.status() == StatusCode::BAD_REQUEST => Error::BadRequest {
            detail: rejection.body_text(),
        },
        _ => Error::HandlerStatus(rejection.status()),
    };
    error.into_axum()
}

/// Record a frame read from the client: its kind and size, never its content.
fn trace_frame_received(kind: &'static str, size: usize) {
    trace!(
        websocket.frame.kind = kind,
        websocket.frame.size = size,
        "WebSocket frame received"
    );
}

/// Record a frame written to the client: its kind and size, never its content.
fn trace_frame_sent(kind: &'static str, size: usize) {
    trace!(
        websocket.frame.kind = kind,
        websocket.frame.size = size,
        "WebSocket frame sent"
    );
}

const UTF8_ERROR: &str = "UTF-8 encoding error";

/// Start of the text of the error for a frame or a message over its limit.
///
/// The text is compared because axum and this crate use different versions of `tungstenite`, so the error cannot be
/// downcast. ~keep
const SIZE_ERROR: &str = "Space limit exceeded";

/// The text of a socket error, without the detail of a UTF-8 error.
///
/// That detail can include a few bytes of the frame (a character cut off at the end of a
/// fragmented message), and frame content must not reach the logs. Other errors carry only
/// operating system errors, sizes and fixed protocol text. ~keep
fn loggable_socket_error(err: &axum::Error) -> String {
    let text = err.to_string();
    if text.starts_with(UTF8_ERROR) {
        UTF8_ERROR.to_string()
    } else {
        text
    }
}
