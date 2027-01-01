//! The endpoint of a WebSocket route: the handshake and the tasks of a connection.

use super::config::Settings;
use super::context::WebSocketContext;
use super::message::{CloseFrame, CloseReason, MessageFormat, WebSocketPayload, WebSocketSendError};
use super::sender::{Outbound, WebSocketSender};
use super::{DynWebSocketFactory, DynWebSocketHandler};
use crate::asyncapi::ChannelSchemas;
use crate::connection::{Cancellation, ConnectionId, Handshake};
use crate::error::Error;
use crate::server::connection_limit::ConnectionPermit;
use crate::server::idle::{Activity, IdleLimit};
use crate::server::layers::shield::shield_task;
use crate::telemetry::metrics::{ActiveStream, StreamKind};
use crate::telemetry::names;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{self, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::extract::{FromRequestParts, Request};
use axum::http::request::Parts;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use axum::routing::{MethodRouter, get};
use bytes::Bytes;
use futures::future::{Fuse, FusedFuture};
use futures::stream::{SplitSink, SplitStream};
use futures::{FutureExt, SinkExt, StreamExt};
use serde_json::Value;
use spikard_core::{ConnectionClosed, TrySendError};
use std::collections::VecDeque;
use std::future::pending;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at, sleep, timeout};
use tokio_util::sync::{CancellationToken, DropGuard};
use tokio_util::task::AbortOnDropHandle;
use tracing::field::Empty;
use tracing::{Instrument, Span, debug, error, info_span, trace, warn};

/// How long a connection stays open after the server closed it.
///
/// The rest of the message may still be on its way. If the socket is closed before it is read, the operating
/// system resets the connection and the client can lose the close frame. ~keep
const CLOSE_LINGER: Duration = Duration::from_secs(1);

/// How long each call of `on_message` has to return once the client has left.
const DEPARTED_CLIENT_GRACE: Duration = Duration::from_secs(1);

/// How many messages, and how many bytes of them, are read while a call of `on_message` runs.
///
/// The server reads ahead to see that the client left. The reading stops at the first limit that is reached, so the
/// bytes can go over theirs by one message. ~keep
const READ_AHEAD_MESSAGES: usize = 64;
const READ_AHEAD_BYTES: usize = 256 * 1024;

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
    /// Counts the connection in the metrics until it is dropped
    active: ActiveStream,
    span: Span,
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

#[allow(
    clippy::significant_drop_tightening,
    reason = "the permit lives as long as its connection"
)]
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
    let span = connection_span(handshake.id);
    let active = ActiveStream::open(&parts.extensions, &endpoint.template, StreamKind::WebSocket);
    let connection = Connection {
        endpoint,
        handler,
        id: handshake.id,
        cancellation: handshake.cancellation,
        guard,
        abort: handshake.abort,
        idle: idle.clone(),
        permit,
        active,
        span: span.clone(),
    };
    let handlers = handshake.handlers;
    let mut response =
        upgrade.on_upgrade(move |socket| handlers.track_future(run(socket, connection).instrument(span)));
    response.extensions_mut().insert(idle);
    Ok(response)
}

fn connection_span(id: ConnectionId) -> Span {
    info_span!(
        names::WEBSOCKET_CONNECTION_SPAN.name,
        { names::CONNECTION_ID.name } = %id,
        { names::MESSAGES_RECEIVED.name } = Empty,
        { names::MESSAGES_SENT.name } = Empty,
        { names::WEBSOCKET_CLOSE_CODE.name } = Empty,
        { names::CONNECTION_END.name } = Empty,
    )
}

/// Record how a connection ended. The reason of a close frame can be text of the client, so only its code is recorded.
fn record_end(span: &Span, reason: &CloseReason, received: u64, sent: u64) {
    let end = match reason {
        CloseReason::Client(_) => "client",
        CloseReason::Server(_) => "server",
        CloseReason::Dropped => "dropped",
        CloseReason::IdleTimeout => "idle_timeout",
        CloseReason::LimitExceeded => "limit_exceeded",
        CloseReason::HandlerFailed => "handler_failed",
        CloseReason::Shutdown => "shutdown",
    };
    let code = match reason {
        CloseReason::Client(frame) => frame.as_ref().map(CloseFrame::code),
        CloseReason::Server(frame) => Some(frame.code()),
        other => close_of_the_server(other).map(|frame| frame.code()),
    };
    span.record(names::MESSAGES_RECEIVED.name, received);
    span.record(names::MESSAGES_SENT.name, sent);
    span.record(names::WEBSOCKET_CLOSE_CODE.name, code);
    span.record(names::CONNECTION_END.name, end);
}

/// Run a connection until it is over.
///
/// - One task writes: it empties the queue of `WebSocketSender::channel`, sends the pings of `Settings::ping_interval` and
///   sends the close frame. This one reads and owns the handler. The writer is aborted at the latest when this returns.
/// - The protocol implementation answers pings.
/// - While `on_message` runs, the reader reads ahead, up to [`READ_AHEAD_MESSAGES`] and [`READ_AHEAD_BYTES`], to see
///   that the client left. `Connection::cancellation` then fires, and each call for what the client had sent has
///   [`DEPARTED_CLIENT_GRACE`].
/// - `Connection::idle` limits the time without a text or a binary message in either direction. Pings, pongs and the close do
///   not count.
/// - `Connection::abort` drops a call of the handler that still runs. The connection stays open until then, because a
///   `stop()` alone does not end it.
/// - `on_close` runs once on every path, inside `shield_task`, after `Connection::cancellation` has fired. After an abort it
///   has [`CLOSE_LINGER`].
/// - The text of an error goes to the log and never to the client.
async fn run(socket: WebSocket, connection: Connection) {
    let Connection {
        endpoint,
        handler,
        id,
        cancellation,
        guard,
        abort,
        idle,
        permit: _permit,
        active: _active,
        span,
    } = connection;
    debug!(websocket.connection.id = %id, "WebSocket client connected");

    let activity = Arc::new(Activity::default());
    let sent = Arc::new(AtomicU64::new(0));
    let (sender, queue) = WebSocketSender::channel(id, endpoint.settings.send_buffer, endpoint.schemas.clone());
    let (sink, source) = socket.split();
    let (end, ended) = oneshot::channel();
    let writer = Writer {
        sink,
        queue,
        end: ended,
        activity: Arc::clone(&activity),
        sent: Arc::clone(&sent),
    };
    let mut writer = writer.spawn(endpoint.settings.ping_interval, cancellation.guard());
    let mut reader = Reader {
        inbound: Inbound::new(source),
        handler,
        sender,
        endpoint,
        cancellation,
        activity: Arc::clone(&activity),
        received: 0,
    };

    let exchange = shield_task(idle.watch(&activity, reader.exchange(&mut writer)));
    let reason = match abort.run_until_cancelled(exchange).await {
        Some(Some(Some(reason))) => reason,
        Some(Some(None)) => CloseReason::IdleTimeout,
        Some(None) => CloseReason::HandlerFailed,
        None => CloseReason::Shutdown,
    };

    let Reader {
        inbound: Inbound { mut source, .. },
        mut handler,
        sender,
        received,
        ..
    } = reader;
    let reason = if sender.shut() {
        if let Some(frame) = close_of_the_server(&reason) {
            // The writer may have ended in the meantime, and then nobody reads the frame. ~keep
            let _ = end.send(frame);
        }
        reason
    } else {
        // The application closed the connection, or the writer failed. The answer of the client to the close of the
        // application looks like a close of the client. ~keep
        closed_by_the_application(&mut writer)
            .await
            .map_or(reason, CloseReason::Server)
    };
    drop(guard);

    tokio::join!(
        finish_socket(&reason, &mut source, writer),
        tell_handler(handler.as_mut(), reason.clone(), &abort),
    );
    record_end(&span, &reason, received, sent.load(Ordering::Relaxed));
    debug!(websocket.connection.id = %id, "WebSocket client disconnected");
}

/// Call `on_close`, which has [`CLOSE_LINGER`] after an abort.
async fn tell_handler(handler: &mut dyn DynWebSocketHandler, reason: CloseReason, abort: &CancellationToken) {
    let too_late = async {
        abort.cancelled().await;
        sleep(CLOSE_LINGER).await;
    };
    tokio::select! {
        _ = shield_task(handler.dyn_close(reason)) => {}
        () = too_late => debug!("The WebSocket handler did not finish in time"),
    }
}

/// The frame that tells the client why the server ends the connection. `None` when the server does not.
fn close_of_the_server(reason: &CloseReason) -> Option<CloseFrame> {
    let (code, text) = match reason {
        CloseReason::Client(_) | CloseReason::Server(_) | CloseReason::Dropped => return None,
        CloseReason::IdleTimeout => (close_code::AWAY, "idle timeout"),
        CloseReason::Shutdown => (close_code::AWAY, "server shutdown"),
        CloseReason::LimitExceeded => (close_code::SIZE, "message too big"),
        CloseReason::HandlerFailed => (close_code::ERROR, ""),
    };
    Some(CloseFrame::unchecked(code, text.to_string()))
}

/// The close frame of the application, if the writer sends or has sent it within [`CLOSE_LINGER`].
async fn closed_by_the_application(writer: &mut WriterTask) -> Option<CloseFrame> {
    if writer.is_terminated() {
        return None;
    }
    timeout(CLOSE_LINGER, writer).await.ok()?.ok().flatten()
}

/// Let the writer send its last frame and the client answer it, for at most [`CLOSE_LINGER`]. Then drop the writer, so
/// that a task that waits for room in the queue goes on.
async fn finish_socket(reason: &CloseReason, source: &mut SplitStream<WebSocket>, mut writer: WriterTask) {
    let finish = async {
        match reason {
            CloseReason::Dropped => return,
            CloseReason::Client(_) | CloseReason::Server(_) => {}
            CloseReason::LimitExceeded => {
                // The stream yields nothing more after its error, so the end of the message cannot be seen. ~keep
                let _ = (&mut writer).await;
                pending::<()>().await;
            }
            CloseReason::IdleTimeout | CloseReason::Shutdown | CloseReason::HandlerFailed => {
                let _ = (&mut writer).await;
            }
        }
        // This also sends the answer to a close of the client. ~keep
        while source.next().await.is_some() {}
    };
    if timeout(CLOSE_LINGER, finish).await.is_err() {
        debug!("The WebSocket did not close in time");
    }
}

/// Reads from the client and calls the handler.
struct Reader {
    inbound: Inbound,
    handler: Box<dyn DynWebSocketHandler>,
    sender: WebSocketSender,
    endpoint: Arc<Endpoint>,
    cancellation: Cancellation,
    activity: Arc<Activity>,
    /// The messages of the client that were handled, without pings, pongs and the close
    received: u64,
}

impl Reader {
    /// Open the connection and pass the messages of the client to the handler until one side ends the connection.
    async fn exchange(&mut self, writer: &mut WriterTask) -> CloseReason {
        if let Err(error) = self.handler.dyn_open(&self.sender).await {
            return handler_failed(&error, &self.sender);
        }
        loop {
            let payload = if let Some(payload) = self.inbound.pop() {
                payload
            } else {
                if let Some(reason) = self.inbound.end.take() {
                    return reason;
                }
                let frame = tokio::select! {
                    closed = &mut *writer => {
                        return closed.ok().flatten().map_or(CloseReason::Dropped, CloseReason::Server);
                    }
                    frame = self.inbound.source.next() => frame,
                };
                match read_frame(frame) {
                    Some(Ok(payload)) => payload,
                    Some(Err(reason)) => return reason,
                    None => continue,
                }
            };
            self.activity.record();
            self.received += 1;
            if let Some(reason) = self.receive(payload).await {
                return reason;
            }
        }
    }

    /// Pass a message to the handler and read ahead while it runs. Returns a reason to end the connection.
    ///
    /// A handler that does not return must not hide that the client left: once it has, the call has
    /// [`DEPARTED_CLIENT_GRACE`], and is then dropped with the messages that still wait.
    async fn receive(&mut self, payload: WebSocketPayload) -> Option<CloseReason> {
        // The client did not see the close of the application yet. A client that left takes no answer, but the handler
        // still gets what it sent. ~keep
        if self.sender.closed_on_purpose() || (self.sender.is_closed() && !self.inbound.client_left()) {
            return None;
        }
        let Self {
            inbound,
            handler,
            sender,
            endpoint,
            cancellation,
            ..
        } = self;
        let mut call = pin!(handle_message(handler.as_mut(), sender, endpoint, payload));
        let outcome = tokio::select! {
            biased;
            outcome = &mut call => outcome,
            () = inbound.read_ahead_until_the_client_leaves() => {
                // Read before the cancellation fires: the handler may close the connection in answer to it. ~keep
                let closed_by_the_handler = sender.closed_on_purpose();
                drop(cancellation.guard());
                let reason = inbound.end.clone();
                // Reading on sends the answer to a close of the client. ~keep
                let answer = async {
                    let _ = inbound.source.next().await;
                    pending().await
                };
                let in_time = tokio::select! {
                    in_time = timeout(DEPARTED_CLIENT_GRACE, &mut call) => in_time,
                    never = answer => never,
                };
                match in_time {
                    Ok(outcome) => outcome,
                    // The handler closed the connection itself, so what looks like a client that left is its
                    // answer. ~keep
                    Err(_) if closed_by_the_handler => call.await,
                    Err(_) => {
                        debug!("The client left and the WebSocket handler did not finish in time");
                        return reason;
                    }
                }
            }
        };
        // An answer to a client that left fails. The messages that it sent before are still handled. ~keep
        outcome.filter(|reason| !(inbound.client_left() && *reason == CloseReason::Dropped))
    }
}

/// Pass a message to the handler, or answer it with a problem document. Returns a reason to end the connection.
async fn handle_message(
    handler: &mut dyn DynWebSocketHandler,
    sender: &WebSocketSender,
    endpoint: &Endpoint,
    payload: WebSocketPayload,
) -> Option<CloseReason> {
    if endpoint.format == MessageFormat::Json
        && let Err(refused) = check_message(endpoint.schemas.as_ref(), &payload)
    {
        send_problem(sender, &refused).await;
        return None;
    }
    let result = handler.dyn_message(sender, payload).await;
    result.err().map(|error| handler_failed(&error, sender))
}

/// What the client sends: the socket, and what was read from it before the handler was ready.
struct Inbound {
    source: SplitStream<WebSocket>,
    waiting: VecDeque<WebSocketPayload>,
    waiting_bytes: usize,
    /// How the connection ends, once the last waiting message is handled
    end: Option<CloseReason>,
}

impl Inbound {
    const fn new(source: SplitStream<WebSocket>) -> Self {
        Self {
            source,
            waiting: VecDeque::new(),
            waiting_bytes: 0,
            end: None,
        }
    }

    fn pop(&mut self) -> Option<WebSocketPayload> {
        let payload = self.waiting.pop_front()?;
        self.waiting_bytes -= payload.as_bytes().len();
        Some(payload)
    }

    /// Whether the client closed the connection or is gone
    const fn client_left(&self) -> bool {
        matches!(self.end, Some(CloseReason::Client(_) | CloseReason::Dropped))
    }

    /// Read until the client leaves. This waits for ever when a limit of the read-ahead is reached first, and when the
    /// connection ends for another reason, for example a message over its limit: the client is still there then.
    ///
    /// Cancel safe.
    async fn read_ahead_until_the_client_leaves(&mut self) {
        while self.end.is_none() && self.waiting.len() < READ_AHEAD_MESSAGES && self.waiting_bytes < READ_AHEAD_BYTES {
            match read_frame(self.source.next().await) {
                Some(Ok(payload)) => {
                    self.waiting_bytes += payload.as_bytes().len();
                    self.waiting.push_back(payload);
                }
                Some(Err(reason)) => self.end = Some(reason),
                None => {}
            }
        }
        if !self.client_left() {
            pending::<()>().await;
        }
    }
}

/// The message of a frame, or why the connection ends. `None` for a ping and a pong.
fn read_frame(frame: Option<Result<Message, axum::Error>>) -> Option<Result<WebSocketPayload, CloseReason>> {
    Some(match frame {
        Some(Ok(Message::Text(text))) => {
            trace_frame_received("text", text.len());
            Ok(WebSocketPayload::Text(text.as_str().to_string()))
        }
        Some(Ok(Message::Binary(bytes))) => {
            trace_frame_received("binary", bytes.len());
            Ok(WebSocketPayload::Binary(bytes))
        }
        Some(Ok(Message::Ping(data))) => {
            trace_frame_received("ping", data.len());
            return None;
        }
        Some(Ok(Message::Pong(data))) => {
            trace_frame_received("pong", data.len());
            return None;
        }
        Some(Ok(Message::Close(frame))) => Err(closed_by_the_client(frame)),
        Some(Err(error)) => Err(socket_failed(&error)),
        None => Err(CloseReason::Dropped),
    })
}

/// Queue the problem document of `error` as a text message.
async fn send_problem(sender: &WebSocketSender, error: &Error) {
    match error.to_problem().to_json() {
        Ok(text) => {
            if sender.queue_message(WebSocketPayload::Text(text)).await.is_err() {
                debug!("The connection closed before a problem document was sent");
            }
        }
        Err(error) => error!(%error, "Failed to serialize a problem document"),
    }
}

/// Check a message for a route with [`MessageFormat::Json`].
///
/// The failures read like those of a request body, but without the rejected values: the client already has them.
pub(super) fn check_message(schemas: Option<&ChannelSchemas>, payload: &WebSocketPayload) -> Result<(), Error> {
    let WebSocketPayload::Text(text) = payload else {
        warn!("Refused a binary WebSocket message on a route for JSON");
        return Err(Error::BadRequest {
            detail: "The WebSocket accepts JSON text messages only".to_string(),
        });
    };
    let message: Value = serde_json::from_str(text).map_err(|error| {
        warn!(
            json.error.line = error.line(),
            json.error.column = error.column(),
            "Failed to parse JSON message"
        );
        Error::MalformedBody {
            detail: "Invalid JSON in WebSocket message".to_string(),
        }
    })?;
    let Some(schemas) = schemas else {
        return Ok(());
    };
    schemas.check_inbound(&message).map_err(|errors| {
        warn!(failures = errors.len(), "Message validation failed");
        Error::Validation { errors }
    })
}

/// The reason after an error of the handler, which this logs.
///
/// A handler that passes on the error of its own sender did not fail: its connection is over.
pub(super) fn handler_failed(error: &Error, sender: &WebSocketSender) -> CloseReason {
    if sender.is_closed() && is_closed_connection(error) {
        debug!("The connection closed while the WebSocket handler was sending");
        return CloseReason::Dropped;
    }
    if error.status().is_server_error() {
        error.log_failure();
    } else {
        warn!(%error, "The WebSocket handler failed");
    }
    CloseReason::HandlerFailed
}

fn is_closed_connection(error: &Error) -> bool {
    let mut cause = std::error::Error::source(error);
    while let Some(error) = cause {
        if error.is::<ConnectionClosed>()
            || matches!(error.downcast_ref(), Some(WebSocketSendError::Closed(_)))
            || matches!(error.downcast_ref(), Some(TrySendError::<WebSocketPayload>::Closed(_)))
        {
            return true;
        }
        cause = error.source();
    }
    false
}

fn closed_by_the_client(frame: Option<ws::CloseFrame>) -> CloseReason {
    // The reason is text chosen by the peer, so only its length is recorded. ~keep
    debug!(
        websocket.close.code = frame.as_ref().map_or(close_code::STATUS, |frame| frame.code),
        websocket.close.reason_size = frame.as_ref().map_or(0, |frame| frame.reason.len()),
        "WebSocket client closed the connection"
    );
    CloseReason::Client(frame.map(|frame| CloseFrame::unchecked(frame.code, frame.reason.as_str().to_string())))
}

fn socket_failed(error: &axum::Error) -> CloseReason {
    let error = loggable_socket_error(error);
    if error.starts_with(SIZE_ERROR) {
        warn!(error, "WebSocket message over the size limit");
        CloseReason::LimitExceeded
    } else {
        error!(error, "WebSocket error");
        CloseReason::Dropped
    }
}

/// Writes to the client.
struct Writer {
    sink: SplitSink<WebSocket, Message>,
    queue: mpsc::Receiver<Outbound>,
    /// Gets the close frame of the server when the connection has to end
    end: oneshot::Receiver<CloseFrame>,
    activity: Arc<Activity>,
    /// The messages that were sent, without pings and the close
    sent: Arc<AtomicU64>,
}

/// The task of a [`Writer`]. Its result is the close frame of the application, if it sent one.
type WriterTask = Fuse<AbortOnDropHandle<Option<CloseFrame>>>;

impl Writer {
    /// Write in a task of its own, so that a handler that computes for long does not hold back the messages of others.
    /// `on_end` fires when nothing more can be sent, also while the handler runs.
    fn spawn(self, ping_interval: Option<Duration>, on_end: DropGuard) -> WriterTask {
        let write = async move {
            let _on_end = on_end;
            self.run(ping_interval).await.unwrap_or_else(|error| {
                debug!(
                    error = loggable_socket_error(&error),
                    "Failed to write to the WebSocket"
                );
                None
            })
        };
        AbortOnDropHandle::new(tokio::spawn(write.in_current_span())).fuse()
    }

    async fn run(mut self, ping_interval: Option<Duration>) -> Result<Option<CloseFrame>, axum::Error> {
        let mut pings = ping_interval.and_then(ping_timer);
        loop {
            tokio::select! {
                frame = &mut self.end => {
                    return match frame {
                        Ok(frame) => self.finish(frame).await,
                        Err(_) => Ok(None),
                    };
                }
                Some(item) = self.queue.recv() => {
                    if let Some(frame) = self.write(item).await? {
                        return Ok(Some(frame));
                    }
                }
                () = next_ping(&mut pings) => {
                    self.sink.send(Message::Ping(Bytes::new())).await?;
                    trace_frame_sent("ping", 0);
                }
            }
        }
    }

    /// Send what is queued and then `frame`. A close of the application that is in the queue takes its place.
    async fn finish(&mut self, frame: CloseFrame) -> Result<Option<CloseFrame>, axum::Error> {
        self.queue.close();
        while let Some(item) = self.queue.recv().await {
            if let Some(frame) = self.write(item).await? {
                return Ok(Some(frame));
            }
        }
        self.send_close(&frame).await?;
        Ok(None)
    }

    /// Send one item. Returns the frame when it is a close.
    async fn write(&mut self, item: Outbound) -> Result<Option<CloseFrame>, axum::Error> {
        let (kind, size, message) = match item {
            Outbound::Message(WebSocketPayload::Text(text)) => ("text", text.len(), Message::Text(text.into())),
            Outbound::Message(WebSocketPayload::Binary(bytes)) => ("binary", bytes.len(), Message::Binary(bytes)),
            Outbound::Close(frame) => {
                self.send_close(&frame).await?;
                return Ok(Some(frame));
            }
        };
        self.sink.send(message).await?;
        self.activity.record();
        self.sent.fetch_add(1, Ordering::Relaxed);
        trace_frame_sent(kind, size);
        Ok(None)
    }

    async fn send_close(&mut self, frame: &CloseFrame) -> Result<(), axum::Error> {
        let close = ws::CloseFrame {
            code: frame.code(),
            reason: frame.reason().into(),
        };
        self.sink.send(Message::Close(Some(close))).await
    }
}

/// A timer whose first tick is one `period` from now. `None` when that is after the last instant of the clock.
fn ping_timer(period: Duration) -> Option<Interval> {
    let mut timer = interval_at(Instant::now().checked_add(period)?, period);
    timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
    Some(timer)
}

/// Wait for the next ping, or for ever without a timer.
async fn next_ping(timer: &mut Option<Interval>) {
    match timer {
        Some(timer) => {
            timer.tick().await;
        }
        None => pending().await,
    }
}

/// The response to a request that is not a valid handshake.
pub(super) fn refuse_handshake(rejection: &WebSocketUpgradeRejection) -> Response {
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
pub(super) fn loggable_socket_error(err: &axum::Error) -> String {
    let text = err.to_string();
    if text.starts_with(UTF8_ERROR) {
        UTF8_ERROR.to_string()
    } else {
        text
    }
}
