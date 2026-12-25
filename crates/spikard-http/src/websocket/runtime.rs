//! WebSocket support for Spikard
//!
//! Provides WebSocket connection handling with message validation and routing.

use crate::error::{ConfigError, Error};
use crate::server::connection_limit::{ConnectionLimit, ConnectionPermit};
use crate::server::idle::{Activity, IdleLimit};
use crate::server::layers::shield::shield_task;
use crate::server::origin::OriginPolicy;
use crate::server::shutdown::ServerAbort;
use axum::{
    extract::{
        State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code, rejection::WebSocketUpgradeRejection},
    },
    http::{Extensions, HeaderMap, Method, StatusCode, Uri},
    response::Response,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spikard_core::{CorsConfig, SchemaValidator};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, trace, warn};

/// WebSocket message handler trait
///
/// Implement this trait to create custom WebSocket message handlers for your application.
/// The handler processes JSON messages received from WebSocket clients and can optionally
/// send responses back.
///
/// # Implementing the Trait
///
/// You must implement the `handle_message` method. The `on_connect` and `on_disconnect`
/// methods are optional and provide lifecycle hooks.
///
/// # Example
///
/// ```ignore
/// use spikard_http::websocket::WebSocketHandler;
/// use serde_json::{json, Value};
///
/// struct EchoHandler;
///
/// #[async_trait]
/// impl WebSocketHandler for EchoHandler {
///     async fn handle_message(&self, message: Value) -> Option<Value> {
///         // Echo the message back to the client
///         Some(message)
///     }
///
///     async fn on_connect(&self) {
///         tracing::debug!("client connected");
///     }
///
///     async fn on_disconnect(&self) {
///         tracing::debug!("client disconnected");
///     }
/// }
/// ```
pub trait WebSocketHandler: Send + Sync {
    /// Handle incoming WebSocket message
    ///
    /// Called whenever a text message is received from a WebSocket client.
    /// Messages are automatically parsed as JSON.
    ///
    /// # Arguments
    /// * `message` - JSON value received from the client
    ///
    /// # Returns
    /// * `Some(value)` - JSON value to send back to the client
    /// * `None` - No response to send
    fn handle_message(&self, message: Value) -> impl std::future::Future<Output = Option<Value>> + Send;

    /// Called when a client connects to the WebSocket
    ///
    /// Optional lifecycle hook invoked when a new WebSocket connection is established.
    /// Default implementation does nothing.
    fn on_connect(&self) -> impl std::future::Future<Output = ()> + Send {
        async {}
    }

    /// Called when a client disconnects from the WebSocket
    ///
    /// Optional lifecycle hook invoked when a WebSocket connection is closed
    /// (either by the client or due to an error). Default implementation does nothing.
    ///
    /// When the server aborts its connections at the end of a shutdown, this has one second.
    fn on_disconnect(&self) -> impl std::future::Future<Output = ()> + Send {
        async {}
    }
}

const DEFAULT_MAX_FRAME_SIZE: u32 = 64 * 1024;
const DEFAULT_MAX_MESSAGE_SIZE: u32 = 1024 * 1024;

/// How long a connection stays open after the server closed it.
///
/// The rest of the message may still be on its way. If the socket is closed before it is read, the operating
/// system resets the connection and the client can lose the close frame. ~keep
const CLOSE_LINGER: Duration = Duration::from_secs(1);

/// Limits of a WebSocket route.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[cfg_attr(alef, alef(skip))]
pub struct WebSocketConfig {
    /// Largest frame from a client in bytes; a larger one closes the connection with code 1009. `None` is 64 KiB,
    /// `Some(0)` is no limit.
    pub max_frame_size: Option<u32>,
    /// Largest message from a client in bytes; a larger one closes the connection with code 1009. `None` is 1 MiB,
    /// `Some(0)` is no limit.
    pub max_message_size: Option<u32>,
    /// Most connections that are open at the same time; one more gets 503. `None` is 10,000, `Some(0)` is no limit.
    pub max_connections: Option<u32>,
    /// Origins of the pages that may connect, for example `https://app.example.com`; `*` accepts every page. Any
    /// other page gets 403. `None` is the CORS policy, or the same origin if there is none. A client that sends no
    /// `Origin` header, which is any client but a browser, is always accepted.
    pub allowed_origins: Option<Vec<String>>,
}

/// What a handshake and the messages of a connection have to meet.
#[derive(Debug)]
struct Admission {
    origins: OriginPolicy,
    connections: ConnectionLimit,
    max_frame_size: usize,
    max_message_size: usize,
}

impl Admission {
    fn new(config: &WebSocketConfig, origins: OriginPolicy) -> Self {
        Self {
            origins,
            connections: ConnectionLimit::new(config.max_connections),
            max_frame_size: size_limit(config.max_frame_size, DEFAULT_MAX_FRAME_SIZE),
            max_message_size: size_limit(config.max_message_size, DEFAULT_MAX_MESSAGE_SIZE),
        }
    }
}

impl Default for Admission {
    fn default() -> Self {
        Self::new(&WebSocketConfig::default(), OriginPolicy::SameOrigin)
    }
}

fn size_limit(configured: Option<u32>, default: u32) -> usize {
    match configured.unwrap_or(default) {
        0 => usize::MAX,
        limit => usize::try_from(limit).unwrap_or(usize::MAX),
    }
}

/// WebSocket state shared across connections
///
/// Contains the message handler and optional JSON schemas for validating
/// incoming and outgoing messages. This state is shared among all connections
/// to the same WebSocket endpoint.
pub struct WebSocketState<H: WebSocketHandler> {
    /// The message handler implementation
    handler: Arc<H>,
    /// Factory for producing per-connection handlers
    handler_factory: Arc<dyn Fn() -> Result<Arc<H>, String> + Send + Sync>,
    /// Optional JSON Schema for validating incoming messages
    message_schema: Option<Arc<SchemaValidator>>,
    /// Optional JSON Schema for validating outgoing responses
    response_schema: Option<Arc<SchemaValidator>>,
    /// The limits and the open connections
    admission: Arc<Admission>,
}

impl<H: WebSocketHandler> std::fmt::Debug for WebSocketState<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebSocketState")
            .field("message_schema", &self.message_schema.is_some())
            .field("response_schema", &self.response_schema.is_some())
            .finish()
    }
}

impl<H: WebSocketHandler> Clone for WebSocketState<H> {
    fn clone(&self) -> Self {
        Self {
            handler: Arc::clone(&self.handler),
            handler_factory: Arc::clone(&self.handler_factory),
            message_schema: self.message_schema.clone(),
            response_schema: self.response_schema.clone(),
            admission: Arc::clone(&self.admission),
        }
    }
}

impl<H: WebSocketHandler + 'static> WebSocketState<H> {
    /// Create new WebSocket state with a handler
    ///
    /// Creates a new state without message or response validation schemas.
    /// Messages and responses are not validated.
    ///
    /// # Arguments
    /// * `handler` - The message handler implementation
    ///
    /// # Example
    ///
    /// ```ignore
    /// let state = WebSocketState::new(MyHandler);
    /// ```
    pub fn new(handler: H) -> Self {
        let handler = Arc::new(handler);
        Self {
            handler_factory: Arc::new({
                let handler = Arc::clone(&handler);
                move || Ok(Arc::clone(&handler))
            }),
            handler,
            message_schema: None,
            response_schema: None,
            admission: Arc::default(),
        }
    }

    /// Create new WebSocket state with a handler and optional validation schemas
    ///
    /// Creates a new state with optional JSON schemas for validating incoming messages
    /// and outgoing responses. If a schema is provided and validation fails, the message
    /// or response is rejected.
    ///
    /// # Arguments
    /// * `handler` - The message handler implementation
    /// * `message_schema` - Optional JSON schema for validating client messages
    /// * `response_schema` - Optional JSON schema for validating handler responses
    ///
    /// # Returns
    /// * `Ok(state)` - Successfully created state
    /// * `Err(msg)` - Invalid schema provided
    ///
    /// # Example
    ///
    /// ```ignore
    /// use serde_json::json;
    ///
    /// let message_schema = json!({
    ///     "type": "object",
    ///     "properties": {
    ///         "type": {"type": "string"},
    ///         "data": {"type": "string"}
    ///     }
    /// });
    ///
    /// let state = WebSocketState::with_schemas(
    ///     MyHandler,
    ///     Some(message_schema),
    ///     None,
    /// )?;
    /// ```
    pub fn with_schemas(
        handler: H,
        message_schema: Option<serde_json::Value>,
        response_schema: Option<serde_json::Value>,
    ) -> Result<Self, String> {
        let message_validator = if let Some(schema) = message_schema {
            Some(Arc::new(
                SchemaValidator::new(schema).map_err(|e| format!("Invalid message schema: {}", e))?,
            ))
        } else {
            None
        };

        let response_validator = if let Some(schema) = response_schema {
            Some(Arc::new(
                SchemaValidator::new(schema).map_err(|e| format!("Invalid response schema: {}", e))?,
            ))
        } else {
            None
        };

        let handler = Arc::new(handler);
        Ok(Self {
            handler_factory: Arc::new({
                let handler = Arc::clone(&handler);
                move || Ok(Arc::clone(&handler))
            }),
            handler,
            message_schema: message_validator,
            response_schema: response_validator,
            admission: Arc::default(),
        })
    }

    /// Create new WebSocket state with a handler factory and optional validation schemas.
    ///
    /// The factory is invoked once per connection, enabling per-connection handler state.
    pub fn with_factory<F>(
        factory: F,
        message_schema: Option<serde_json::Value>,
        response_schema: Option<serde_json::Value>,
    ) -> Result<Self, String>
    where
        F: Fn() -> Result<H, String> + Send + Sync + 'static,
    {
        let message_validator = if let Some(schema) = message_schema {
            Some(Arc::new(
                SchemaValidator::new(schema).map_err(|e| format!("Invalid message schema: {}", e))?,
            ))
        } else {
            None
        };

        let response_validator = if let Some(schema) = response_schema {
            Some(Arc::new(
                SchemaValidator::new(schema).map_err(|e| format!("Invalid response schema: {}", e))?,
            ))
        } else {
            None
        };

        let factory = Arc::new(factory);
        let handler = factory()
            .map(Arc::new)
            .map_err(|e| format!("Failed to build WebSocket handler: {}", e))?;

        Ok(Self {
            handler_factory: Arc::new({
                let factory = Arc::clone(&factory);
                move || factory().map(Arc::new)
            }),
            handler,
            message_schema: message_validator,
            response_schema: response_validator,
            admission: Arc::default(),
        })
    }

    /// Replace the limits. `cors` is the CORS policy of the route, for the check of the `Origin` header.
    ///
    /// The state counts the connections from zero again, so call this before the route is registered.
    ///
    /// # Errors
    ///
    /// Returns an error if an allowed origin is not an origin.
    pub fn with_config(mut self, config: &WebSocketConfig, cors: Option<&CorsConfig>) -> Result<Self, ConfigError> {
        let origins = OriginPolicy::resolve("websocket.allowed_origins", config.allowed_origins.as_deref(), cors)?;
        self.admission = Arc::new(Admission::new(config, origins));
        Ok(self)
    }

    /// Invoke the connection hook for testing.
    pub async fn on_connect(&self) {
        self.handler.on_connect().await;
    }

    /// Invoke the disconnect hook for testing.
    pub async fn on_disconnect(&self) {
        self.handler.on_disconnect().await;
    }

    /// Validate and handle an incoming message without a socket transport.
    pub async fn handle_message_validated(&self, message: Value) -> Result<Option<Value>, String> {
        if let Some(validator) = &self.message_schema
            && !validator.is_valid(&message)
        {
            return Err("Message validation failed".to_string());
        }

        let response = self.handler.handle_message(message).await;
        if let Some(ref value) = response
            && let Some(validator) = &self.response_schema
            && !validator.is_valid(value)
        {
            return Ok(None);
        }

        Ok(response)
    }
}

/// WebSocket upgrade handler
///
/// This is the main entry point for WebSocket connections. Use this as an Axum route
/// handler by passing it to an Axum router's `.route()` method with `get()`.
///
/// # Arguments
/// * `ws` - WebSocket upgrade from Axum, or the reason why the request is not a valid handshake
/// * `State(state)` - Application state containing the handler and optional schemas
///
/// # Returns
/// An Axum response that upgrades the connection to WebSocket, or a problem document: when the request is not a
/// valid handshake, 403 if the `Origin` header is not allowed, or 503 if the route already has the maximum number of
/// connections
///
/// A panic of the handler is logged and closes this connection only, with code 1011.
///
/// On a [`Server`](crate::Server), the connection is closed with code 1001 when neither side sends a text or a binary
/// message for `ServerConfig::stream_idle_timeout_ms`. Pings and pongs do not count. When the server aborts its
/// connections, a call of the handler that still runs is dropped.
///
/// # Example
///
/// ```ignore
/// use axum::{Router, routing::get, extract::State};
///
/// let state = WebSocketState::new(MyHandler);
/// let router = Router::new()
///     .route("/ws", get(websocket_handler::<MyHandler>))
///     .with_state(state);
/// ```
pub async fn websocket_handler<H: WebSocketHandler + 'static>(
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
    State(state): State<WebSocketState<H>>,
    uri: Uri,
    headers: HeaderMap,
    extensions: Extensions,
) -> Response {
    let ws = match ws {
        Ok(ws) => ws,
        Err(rejection) => return refuse_handshake(&rejection),
    };
    let admission = &state.admission;
    // A proxy in front of the server may end TLS, so the scheme that the client used is not known here. ~keep
    let permit = match admission
        .origins
        .check(&uri, &headers, None)
        .and_then(|()| admission.connections.try_acquire())
    {
        Ok(permit) => permit,
        Err(error) => return error.into_axum(),
    };
    let abort = extensions
        .get::<ServerAbort>()
        .map_or_else(CancellationToken::new, |ServerAbort(abort)| abort.clone());
    let idle = IdleLimit::default();
    let limit = idle.clone();
    let mut response = ws
        .max_frame_size(admission.max_frame_size)
        .max_message_size(admission.max_message_size)
        .on_upgrade(move |socket| handle_socket(socket, state, limit, abort, permit));
    response.extensions_mut().insert(idle);
    response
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

/// Check a message against its schema.
///
/// The failures read like those of a request body, but without the rejected values: the client already has them.
fn check_message(validator: &SchemaValidator, message: &Value) -> Result<(), Error> {
    let errors = validator.failures(message);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(Error::Validation { errors })
    }
}

/// Answer a message that cannot be handled with the problem document of `error`, as one text frame.
async fn send_problem(socket: &mut WebSocket, activity: &Activity, error: &Error) {
    let text = match error.to_problem().to_json() {
        Ok(text) => text,
        Err(err) => {
            error!(error = %err, "Failed to serialize a problem document");
            return;
        }
    };
    if let Err(err) = send_text(socket, activity, text).await {
        debug!(error = loggable_socket_error(&err), "Failed to send a problem document");
    }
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

/// Send a text frame and record its size.
async fn send_text(socket: &mut WebSocket, activity: &Activity, text: String) -> Result<(), axum::Error> {
    let size = text.len();
    socket.send(Message::Text(text.into())).await?;
    activity.record();
    trace_frame_sent("text", size);
    Ok(())
}

/// Tell the client with code 1009 that its message is too big.
async fn close_too_big(socket: &mut WebSocket) {
    let close = Message::Close(Some(CloseFrame {
        code: close_code::SIZE,
        reason: "message too big".into(),
    }));
    match tokio::time::timeout(CLOSE_LINGER, socket.send(close)).await {
        Ok(Ok(())) => tokio::time::sleep(CLOSE_LINGER).await,
        Ok(Err(e)) => debug!(error = loggable_socket_error(&e), "Failed to send close frame"),
        Err(_) => debug!("The client did not read the close frame in time"),
    }
}

/// Tell the client why the server ends the connection, and wait for its answer.
async fn close(socket: &mut WebSocket, code: u16, reason: &'static str) {
    let closing = async {
        let close = Message::Close(Some(CloseFrame {
            code,
            reason: reason.into(),
        }));
        socket.send(close).await?;
        while let Some(message) = socket.recv().await {
            message?;
        }
        Ok::<_, axum::Error>(())
    };
    match tokio::time::timeout(CLOSE_LINGER, closing).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => debug!(error = loggable_socket_error(&e), "Failed to close the connection"),
        Err(_) => debug!("The client did not answer the close frame in time"),
    }
}

/// Handle an individual WebSocket connection. The permit counts the connection until this returns.
///
/// A panic of the handler closes the connection. The handler still learns that the client is gone, except when the
/// panic came before `on_connect` returned. A connection without a message for longer than `idle` is closed.
///
/// `abort` drops the call of the handler that runs. Nothing polls the socket during such a call, so an error of the socket
/// would not end it.
async fn handle_socket<H: WebSocketHandler>(
    mut socket: WebSocket,
    state: WebSocketState<H>,
    idle: IdleLimit,
    abort: CancellationToken,
    _permit: ConnectionPermit,
) {
    debug!("WebSocket client connected");

    let connected = shield_task(async {
        let handler = (state.handler_factory)()?;
        handler.on_connect().await;
        Ok::<_, String>(handler)
    });
    let handler = match abort.run_until_cancelled(connected).await {
        Some(Some(Ok(handler))) => handler,
        Some(Some(Err(err))) => {
            error!(error = %err, "Failed to create WebSocket handler");
            return;
        }
        None => return,
        Some(None) => {
            close(&mut socket, close_code::ERROR, "internal error").await;
            return;
        }
    };

    let activity = Activity::default();
    let exchange = exchange_messages(&mut socket, handler.as_ref(), &state, &activity);
    let ended = abort
        .run_until_cancelled(shield_task(idle.watch(&activity, exchange)))
        .await;
    match ended {
        None | Some(Some(Some(()))) => {}
        Some(Some(None)) => close(&mut socket, close_code::AWAY, "idle timeout").await,
        Some(None) => close(&mut socket, close_code::ERROR, "internal error").await,
    }

    let abort_with_delay = async {
        abort.cancelled().await;
        tokio::time::sleep(CLOSE_LINGER).await;
    };
    tokio::select! {
        _ = shield_task(handler.on_disconnect()) => {}
        () = abort_with_delay => debug!("The WebSocket handler did not finish in time"),
    }
    debug!("WebSocket client disconnected");
}

/// Pass the messages of a client to the handler, until one side closes the connection.
///
/// Records each text and binary message in `activity`.
async fn exchange_messages<H: WebSocketHandler>(
    socket: &mut WebSocket,
    handler: &H,
    state: &WebSocketState<H>,
    activity: &Activity,
) {
    while let Some(msg) = socket.recv().await {
        match msg {
            Ok(Message::Text(text)) => {
                activity.record();
                trace_frame_received("text", text.len());

                match serde_json::from_str::<Value>(&text) {
                    Ok(json_msg) => {
                        if let Some(validator) = &state.message_schema
                            && let Err(invalid) = check_message(validator, &json_msg)
                        {
                            error!("Message validation failed");
                            send_problem(socket, activity, &invalid).await;
                            continue;
                        }

                        if let Some(response) = handler.handle_message(json_msg).await {
                            if let Some(validator) = &state.response_schema
                                && !validator.is_valid(&response)
                            {
                                error!("Response validation failed");
                                continue;
                            }

                            let response_text = serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_string());

                            if let Err(e) = send_text(socket, activity, response_text).await {
                                error!(error = loggable_socket_error(&e), "Failed to send response");
                                break;
                            }
                        }
                    }
                    Err(e) => {
                        warn!(
                            json.error.line = e.line(),
                            json.error.column = e.column(),
                            "Failed to parse JSON message"
                        );
                        let malformed = Error::MalformedBody {
                            detail: "Invalid JSON in WebSocket message".to_string(),
                        };
                        send_problem(socket, activity, &malformed).await;
                    }
                }
            }
            Ok(Message::Binary(data)) => {
                let size = data.len();
                activity.record();
                trace_frame_received("binary", size);
                if let Err(e) = socket.send(Message::Binary(data)).await {
                    error!(error = loggable_socket_error(&e), "Failed to send binary response");
                    break;
                }
                activity.record();
                trace_frame_sent("binary", size);
            }
            Ok(Message::Ping(data)) => {
                let size = data.len();
                trace_frame_received("ping", size);
                if let Err(e) = socket.send(Message::Pong(data)).await {
                    error!(error = loggable_socket_error(&e), "Failed to send pong");
                    break;
                }
                trace_frame_sent("pong", size);
            }
            Ok(Message::Pong(data)) => {
                trace_frame_received("pong", data.len());
            }
            Ok(Message::Close(close_frame)) => {
                let code: u16 = close_frame.as_ref().map(|f| f.code).unwrap_or(1005);
                // The reason is text chosen by the peer, so only its length is recorded. ~keep
                let reason_size = close_frame.as_ref().map(|f| f.reason.as_str().len()).unwrap_or(0);
                debug!(
                    websocket.close.code = code,
                    websocket.close.reason_size = reason_size,
                    "WebSocket client closed the connection"
                );
                break;
            }
            Err(e) => {
                let error = loggable_socket_error(&e);
                if error.starts_with(SIZE_ERROR) {
                    warn!(error, "WebSocket message over the size limit");
                    close_too_big(socket).await;
                } else {
                    error!(error, "WebSocket error");
                }
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn a_request_that_is_not_a_handshake_gets_a_problem() {
        use axum::extract::FromRequestParts;
        use axum::http::{Request, header};

        let bad_request = "bad_request";
        let cases = [
            (Request::get("/ws").body(()).unwrap(), 400, bad_request),
            (Request::post("/ws").body(()).unwrap(), 405, "method_not_allowed"),
            (
                Request::get("/ws")
                    .header(header::CONNECTION, "upgrade")
                    .header(header::UPGRADE, "websocket")
                    .header(header::SEC_WEBSOCKET_VERSION, "13")
                    .header(header::SEC_WEBSOCKET_KEY, "dGhlIHNhbXBsZSBub25jZQ==")
                    .body(())
                    .unwrap(),
                426,
                bad_request,
            ),
        ];

        for (request, status, code) in cases {
            let (mut parts, ()) = request.into_parts();
            let rejection = WebSocketUpgrade::from_request_parts(&mut parts, &())
                .await
                .expect_err("not a handshake");
            let mut response = refuse_handshake(&rejection);
            let body = std::mem::take(response.body_mut());
            let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
            let problem: Value = serde_json::from_slice(&bytes).unwrap();

            assert_eq!(response.status().as_u16(), status);
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON
            );
            assert_eq!(problem["status"], status);
            assert_eq!(problem["code"], code);
            if status == 405 {
                assert_eq!(response.headers()[header::ALLOW], "GET");
            }
        }
    }

    #[test]
    fn an_invalid_message_lists_each_failure_without_its_value() {
        let validator = SchemaValidator::new(json!({
            "type": "object",
            "properties": {
                "type": { "const": "chat" },
                "channel": { "type": "string" },
                "tags": { "type": "array", "minItems": 2 },
                "user": { "type": "object", "properties": { "a/b": { "minLength": 3 } } }
            },
            "required": ["channel"],
            "additionalProperties": false
        }))
        .unwrap();
        let message = json!({
            "type": "SENTINEL minLength",
            "tags": ["SENTINEL"],
            "user": { "a/b": "hi" },
            "other": "SENTINEL",
            "second": "SENTINEL"
        });

        let error = check_message(&validator, &message).expect_err("the message is invalid");
        let problem = serde_json::to_value(error.to_problem()).unwrap();
        let mut failures = problem["errors"].as_array().unwrap().clone();
        failures.sort_by_key(|failure| failure["loc"].to_string());

        assert_eq!(problem["code"], "validation_error");
        assert_eq!(problem["status"], 422);
        assert_eq!(
            Value::Array(failures),
            json!([
                { "type": "missing", "loc": ["body", "channel"], "msg": "Field required" },
                {
                    "type": "validation_error",
                    "loc": ["body", "other"],
                    "msg": "Additional properties are not allowed",
                    "ctx": { "additional_properties": false, "unexpected_field": "other" }
                },
                {
                    "type": "validation_error",
                    "loc": ["body", "second"],
                    "msg": "Additional properties are not allowed",
                    "ctx": { "additional_properties": false, "unexpected_field": "second" }
                },
                {
                    "type": "too_short",
                    "loc": ["body", "tags"],
                    "msg": "List should have at least 2 item after validation",
                    "ctx": { "min_length": 2 }
                },
                { "type": "validation_error", "loc": ["body", "type"], "msg": "\"chat\" was expected" },
                {
                    "type": "string_too_short",
                    "loc": ["body", "user", "a/b"],
                    "msg": "String should have at least 3 characters",
                    "ctx": { "min_length": 3 }
                }
            ])
        );
        assert!(!problem.to_string().contains("SENTINEL"), "{problem}");
        assert!(!problem.to_string().contains("\"hi\""), "{problem}");
        assert!(check_message(&validator, &json!({ "channel": "chat" })).is_ok());
    }

    #[test]
    fn a_message_failure_reads_like_that_of_a_request_body() {
        use spikard_core::ProblemFieldError;

        for (rule, value) in [
            (json!({ "minLength": 3 }), json!("ab")),
            (json!({ "maxLength": 3 }), json!("abcd")),
            (json!({ "minimum": 3 }), json!(2)),
            (json!({ "exclusiveMinimum": 3 }), json!(3)),
            (json!({ "maximum": 3 }), json!(4)),
            (json!({ "exclusiveMaximum": 3 }), json!(3)),
            (json!({ "enum": ["a", "b", "c"] }), json!("d")),
            (json!({ "pattern": "^a+$" }), json!("b")),
            (json!({ "type": "array", "minItems": 2 }), json!([1])),
            (json!({ "type": "array", "maxItems": 1 }), json!([1, 2])),
            (json!({ "type": "string" }), json!(1)),
            (json!({ "type": "integer" }), json!("x")),
            (json!({ "type": "number" }), json!("x")),
            (json!({ "type": "boolean" }), json!("x")),
            (json!({ "type": "object" }), json!("x")),
            (json!({ "type": "string", "format": "email" }), json!("x")),
            (json!({ "type": "string", "format": "uuid" }), json!("x")),
            (json!({ "type": "string", "format": "date-time" }), json!("x")),
            (json!({ "type": "string", "format": "date" }), json!("x")),
        ] {
            let schema = json!({ "type": "object", "properties": { "field": rule } });
            let message = json!({ "field": value });
            let validator = SchemaValidator::new(schema.clone()).unwrap();
            let body_failures: Vec<ProblemFieldError> = validator
                .validate(&message)
                .expect_err("the body is invalid")
                .errors
                .into_iter()
                .map(|detail| ProblemFieldError {
                    input: None,
                    ..ProblemFieldError::from(detail)
                })
                .collect();

            let Err(Error::Validation { errors }) = check_message(&validator, &message) else {
                panic!("expected a validation error for {schema}");
            };

            assert_eq!(errors.len(), 1, "{schema}");
            assert_eq!(errors, body_failures, "{schema}");
        }
    }

    #[test]
    fn a_failure_without_a_condition_of_its_own_masks_the_value() {
        for (schema, message, msg) in [
            (
                json!({ "propertyNames": { "maxLength": 3 } }),
                json!({ "SENTINEL": 1 }),
                "value is longer than 3 characters",
            ),
            (
                json!({ "uniqueItems": true }),
                json!(["SENTINEL", "SENTINEL"]),
                "value has non-unique elements",
            ),
            (
                json!({ "type": ["string", "null"] }),
                json!({ "SENTINEL": 1 }),
                "Input should be a valid null or string",
            ),
        ] {
            let validator = SchemaValidator::new(schema.clone()).unwrap();

            let Err(Error::Validation { errors }) = check_message(&validator, &message) else {
                panic!("expected a validation error for {schema}");
            };

            assert_eq!(errors.len(), 1, "{schema}");
            assert_eq!(errors[0].msg, msg, "{schema}");
            assert_eq!(errors[0].loc, ["body"], "{schema}");
        }
    }

    #[test]
    fn a_catastrophic_pattern_checks_an_adversarial_message_in_bounded_time() {
        let (sender, receiver) = std::sync::mpsc::channel();
        // On its own thread, so a hang fails the test instead of blocking it. ~keep
        std::thread::spawn(move || {
            let schema = json!({ "type": "string", "pattern": "^(a+)+$" });
            let state = WebSocketState::with_schemas(EchoHandler, Some(schema), None).unwrap();
            let message = Value::String("a".repeat(100_000) + "!");
            sender.send(check_message(state.message_schema.as_ref().unwrap(), &message).is_err())
        });

        let refused = receiver
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the check panicked or exceeded the time limit");
        assert!(refused);
    }

    #[test]
    fn a_pattern_that_needs_backtracking_is_refused_when_the_state_is_built() {
        let schema = json!({ "type": "string", "pattern": r"^(a+)+\1$" });

        let message = WebSocketState::with_schemas(EchoHandler, Some(schema.clone()), None).unwrap_err();
        assert!(message.contains("Invalid message schema"), "{message}");
        let message = WebSocketState::with_factory(|| Ok(EchoHandler), None, Some(schema)).unwrap_err();
        assert!(message.contains("Invalid response schema"), "{message}");
    }

    #[derive(Debug)]
    struct EchoHandler;

    impl WebSocketHandler for EchoHandler {
        async fn handle_message(&self, message: Value) -> Option<Value> {
            Some(message)
        }
    }

    #[derive(Debug)]
    struct TrackingHandler {
        connect_count: Arc<AtomicUsize>,
        disconnect_count: Arc<AtomicUsize>,
        message_count: Arc<AtomicUsize>,
        messages: Arc<Mutex<Vec<Value>>>,
    }

    impl TrackingHandler {
        fn new() -> Self {
            Self {
                connect_count: Arc::new(AtomicUsize::new(0)),
                disconnect_count: Arc::new(AtomicUsize::new(0)),
                message_count: Arc::new(AtomicUsize::new(0)),
                messages: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl WebSocketHandler for TrackingHandler {
        async fn handle_message(&self, message: Value) -> Option<Value> {
            self.message_count.fetch_add(1, Ordering::SeqCst);
            self.messages.lock().unwrap().push(message.clone());
            Some(message)
        }

        async fn on_connect(&self) {
            self.connect_count.fetch_add(1, Ordering::SeqCst);
        }

        async fn on_disconnect(&self) {
            self.disconnect_count.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[derive(Debug)]
    struct SelectiveHandler;

    impl WebSocketHandler for SelectiveHandler {
        async fn handle_message(&self, message: Value) -> Option<Value> {
            if message.get("respond").is_some_and(|v| v.as_bool().unwrap_or(false)) {
                Some(serde_json::json!({"response": "acknowledged"}))
            } else {
                None
            }
        }
    }

    #[derive(Debug)]
    struct TransformHandler;

    impl WebSocketHandler for TransformHandler {
        async fn handle_message(&self, message: Value) -> Option<Value> {
            message.as_object().map_or(None, |obj| {
                let mut resp = obj.clone();
                resp.insert("processed".to_string(), Value::Bool(true));
                Some(Value::Object(resp))
            })
        }
    }

    #[test]
    fn loggable_socket_error_drops_only_the_utf8_detail() {
        let utf8 = axum::Error::new("UTF-8 encoding error: SENTINEL");
        let capacity = axum::Error::new("Space limit exceeded: Message too long: 9 > 8");

        assert_eq!(loggable_socket_error(&utf8), "UTF-8 encoding error");
        assert_eq!(
            loggable_socket_error(&capacity),
            "Space limit exceeded: Message too long: 9 > 8"
        );
    }

    #[test]
    fn test_websocket_state_creation() {
        let handler: EchoHandler = EchoHandler;
        let state: WebSocketState<EchoHandler> = WebSocketState::new(handler);
        let cloned: WebSocketState<EchoHandler> = state.clone();
        assert!(Arc::ptr_eq(&state.handler, &cloned.handler));
    }

    #[test]
    fn test_websocket_state_with_valid_schema() {
        let handler: EchoHandler = EchoHandler;
        let schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "type": {"type": "string"}
            }
        });

        let result: Result<WebSocketState<EchoHandler>, String> =
            WebSocketState::with_schemas(handler, Some(schema), None);
        assert!(result.is_ok());
    }

    #[test]
    fn test_websocket_state_with_invalid_schema() {
        let handler: EchoHandler = EchoHandler;
        let invalid_schema: serde_json::Value = serde_json::json!({
            "type": "not_a_real_type",
            "invalid": "schema"
        });

        let result: Result<WebSocketState<EchoHandler>, String> =
            WebSocketState::with_schemas(handler, Some(invalid_schema), None);
        assert!(result.is_err());
        if let Err(error_msg) = result {
            assert!(error_msg.contains("Invalid message schema"));
        }
    }

    #[test]
    fn test_websocket_state_with_both_schemas() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {"action": {"type": "string"}}
        });
        let response_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {"result": {"type": "string"}}
        });

        let result: Result<WebSocketState<EchoHandler>, String> =
            WebSocketState::with_schemas(handler, Some(message_schema), Some(response_schema));
        assert!(result.is_ok());
        let state: WebSocketState<EchoHandler> = result.unwrap();
        assert!(state.message_schema.is_some());
        assert!(state.response_schema.is_some());
    }

    #[test]
    fn test_websocket_state_cloning_preserves_schemas() {
        let handler: EchoHandler = EchoHandler;
        let schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {"id": {"type": "integer"}}
        });

        let state: WebSocketState<EchoHandler> = WebSocketState::with_schemas(handler, Some(schema), None).unwrap();
        let cloned: WebSocketState<EchoHandler> = state.clone();

        assert!(cloned.message_schema.is_some());
        assert!(cloned.response_schema.is_none());
        assert!(Arc::ptr_eq(&state.handler, &cloned.handler));
    }

    #[tokio::test]
    async fn test_tracking_handler_lifecycle() {
        let handler: TrackingHandler = TrackingHandler::new();
        handler.on_connect().await;
        assert_eq!(handler.connect_count.load(Ordering::SeqCst), 1);

        let msg: Value = serde_json::json!({"test": "data"});
        let _response: Option<Value> = handler.handle_message(msg).await;
        assert_eq!(handler.message_count.load(Ordering::SeqCst), 1);

        handler.on_disconnect().await;
        assert_eq!(handler.disconnect_count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn test_selective_handler_responds_conditionally() {
        let handler: SelectiveHandler = SelectiveHandler;

        let respond_msg: Value = serde_json::json!({"respond": true});
        let response1: Option<Value> = handler.handle_message(respond_msg).await;
        assert!(response1.is_some());
        assert_eq!(response1.unwrap(), serde_json::json!({"response": "acknowledged"}));

        let no_respond_msg: Value = serde_json::json!({"respond": false});
        let response2: Option<Value> = handler.handle_message(no_respond_msg).await;
        assert!(response2.is_none());
    }

    #[tokio::test]
    async fn test_transform_handler_modifies_message() {
        let handler: TransformHandler = TransformHandler;
        let original: Value = serde_json::json!({"name": "test"});
        let transformed: Option<Value> = handler.handle_message(original).await;

        assert!(transformed.is_some());
        let resp: Value = transformed.unwrap();
        assert_eq!(resp.get("name").unwrap(), "test");
        assert_eq!(resp.get("processed").unwrap(), true);
    }

    #[tokio::test]
    async fn test_echo_handler_preserves_json_types() {
        let handler: EchoHandler = EchoHandler;

        let messages: Vec<Value> = vec![
            serde_json::json!({"string": "value"}),
            serde_json::json!({"number": 42}),
            serde_json::json!({"float": 3.14}),
            serde_json::json!({"bool": true}),
            serde_json::json!({"null": null}),
            serde_json::json!({"array": [1, 2, 3]}),
        ];

        for msg in messages {
            let response: Option<Value> = handler.handle_message(msg.clone()).await;
            assert!(response.is_some());
            assert_eq!(response.unwrap(), msg);
        }
    }

    #[tokio::test]
    async fn test_tracking_handler_accumulates_messages() {
        let handler: TrackingHandler = TrackingHandler::new();

        let messages: Vec<Value> = vec![
            serde_json::json!({"id": 1}),
            serde_json::json!({"id": 2}),
            serde_json::json!({"id": 3}),
        ];

        for msg in messages {
            let _: Option<Value> = handler.handle_message(msg).await;
        }

        assert_eq!(handler.message_count.load(Ordering::SeqCst), 3);
        let stored: Vec<Value> = handler.messages.lock().unwrap().clone();
        assert_eq!(stored.len(), 3);
        assert_eq!(stored[0].get("id").unwrap(), 1);
        assert_eq!(stored[1].get("id").unwrap(), 2);
        assert_eq!(stored[2].get("id").unwrap(), 3);
    }

    #[tokio::test]
    async fn test_echo_handler_with_nested_json() {
        let handler: EchoHandler = EchoHandler;
        let nested: Value = serde_json::json!({
            "level1": {
                "level2": {
                    "level3": {
                        "value": "deeply nested"
                    }
                }
            }
        });

        let response: Option<Value> = handler.handle_message(nested.clone()).await;
        assert!(response.is_some());
        assert_eq!(response.unwrap(), nested);
    }

    #[tokio::test]
    async fn test_echo_handler_with_large_array() {
        let handler: EchoHandler = EchoHandler;
        let large_array: Value = serde_json::json!({
            "items": (0..1000).collect::<Vec<i32>>()
        });

        let response: Option<Value> = handler.handle_message(large_array.clone()).await;
        assert!(response.is_some());
        assert_eq!(response.unwrap(), large_array);
    }

    #[tokio::test]
    async fn test_echo_handler_with_unicode() {
        let handler: EchoHandler = EchoHandler;
        let unicode_msg: Value = serde_json::json!({
            "emoji": "🚀",
            "chinese": "你好",
            "arabic": "مرحبا",
            "mixed": "Hello 世界 🌍"
        });

        let response: Option<Value> = handler.handle_message(unicode_msg.clone()).await;
        assert!(response.is_some());
        assert_eq!(response.unwrap(), unicode_msg);
    }

    #[test]
    fn test_websocket_state_schemas_are_independent() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({"type": "object"});
        let response_schema: serde_json::Value = serde_json::json!({"type": "array"});

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), Some(response_schema)).unwrap();

        let cloned: WebSocketState<EchoHandler> = state.clone();

        assert!(state.message_schema.is_some());
        assert!(state.response_schema.is_some());
        assert!(cloned.message_schema.is_some());
        assert!(cloned.response_schema.is_some());
    }

    #[test]
    fn test_message_schema_validation_with_required_field() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {"type": {"type": "string"}},
            "required": ["type"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        assert!(state.message_schema.is_some());
        assert!(state.response_schema.is_none());

        let valid_msg: Value = serde_json::json!({"type": "test"});
        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();
        assert!(validator.is_valid(&valid_msg));

        let invalid_msg: Value = serde_json::json!({"other": "field"});
        assert!(!validator.is_valid(&invalid_msg));
    }

    #[test]
    fn test_response_schema_validation_with_required_field() {
        let handler: EchoHandler = EchoHandler;
        let response_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {"status": {"type": "string"}},
            "required": ["status"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, None, Some(response_schema)).unwrap();

        assert!(state.message_schema.is_none());
        assert!(state.response_schema.is_some());

        let valid_response: Value = serde_json::json!({"status": "ok"});
        let validator: &SchemaValidator = state.response_schema.as_ref().unwrap();
        assert!(validator.is_valid(&valid_response));

        let invalid_response: Value = serde_json::json!({"other": "field"});
        assert!(!validator.is_valid(&invalid_response));
    }

    #[test]
    fn test_invalid_message_schema_returns_error() {
        let handler: EchoHandler = EchoHandler;
        let invalid_schema: serde_json::Value = serde_json::json!({
            "type": "invalid_type_value",
            "properties": {}
        });

        let result: Result<WebSocketState<EchoHandler>, String> =
            WebSocketState::with_schemas(handler, Some(invalid_schema), None);

        assert!(result.is_err());
        match result {
            Err(error_msg) => assert!(error_msg.contains("Invalid message schema")),
            Ok(_) => panic!("Expected error but got Ok"),
        }
    }

    #[test]
    fn test_invalid_response_schema_returns_error() {
        let handler: EchoHandler = EchoHandler;
        let invalid_schema: serde_json::Value = serde_json::json!({
            "type": "definitely_not_valid"
        });

        let result: Result<WebSocketState<EchoHandler>, String> =
            WebSocketState::with_schemas(handler, None, Some(invalid_schema));

        assert!(result.is_err());
        match result {
            Err(error_msg) => assert!(error_msg.contains("Invalid response schema")),
            Ok(_) => panic!("Expected error but got Ok"),
        }
    }

    #[tokio::test]
    async fn test_handler_returning_none_response() {
        let handler: SelectiveHandler = SelectiveHandler;

        let no_response_msg: Value = serde_json::json!({"respond": false});
        let result: Option<Value> = handler.handle_message(no_response_msg).await;

        assert!(result.is_none());
    }

    #[tokio::test]
    async fn test_handler_with_complex_schema_validation() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "user": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer"},
                        "name": {"type": "string"}
                    },
                    "required": ["id", "name"]
                },
                "action": {"type": "string"}
            },
            "required": ["user", "action"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let valid_msg: Value = serde_json::json!({
            "user": {"id": 123, "name": "Alice"},
            "action": "create"
        });
        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();
        assert!(validator.is_valid(&valid_msg));

        let invalid_msg: Value = serde_json::json!({
            "user": {"id": "not_an_int", "name": "Bob"},
            "action": "create"
        });
        assert!(!validator.is_valid(&invalid_msg));
    }

    #[tokio::test]
    async fn test_tracking_handler_with_multiple_message_types() {
        let handler: TrackingHandler = TrackingHandler::new();

        let messages: Vec<Value> = vec![
            serde_json::json!({"type": "text", "content": "hello"}),
            serde_json::json!({"type": "image", "url": "http://example.com/image.png"}),
            serde_json::json!({"type": "video", "duration": 120}),
        ];

        for msg in messages {
            let _: Option<Value> = handler.handle_message(msg).await;
        }

        assert_eq!(handler.message_count.load(Ordering::SeqCst), 3);
        let stored: Vec<Value> = handler.messages.lock().unwrap().clone();
        assert_eq!(stored.len(), 3);
        assert_eq!(stored[0].get("type").unwrap(), "text");
        assert_eq!(stored[1].get("type").unwrap(), "image");
        assert_eq!(stored[2].get("type").unwrap(), "video");
    }

    #[tokio::test]
    async fn test_selective_handler_with_explicit_false() {
        let handler: SelectiveHandler = SelectiveHandler;

        let msg: Value = serde_json::json!({"respond": false, "data": "test"});
        let response: Option<Value> = handler.handle_message(msg).await;

        assert!(response.is_none());
    }

    #[tokio::test]
    async fn test_selective_handler_without_respond_field() {
        let handler: SelectiveHandler = SelectiveHandler;

        let msg: Value = serde_json::json!({"data": "test"});
        let response: Option<Value> = handler.handle_message(msg).await;

        assert!(response.is_none());
    }

    #[tokio::test]
    async fn test_transform_handler_with_empty_object() {
        let handler: TransformHandler = TransformHandler;
        let original: Value = serde_json::json!({});
        let transformed: Option<Value> = handler.handle_message(original).await;

        assert!(transformed.is_some());
        let resp: Value = transformed.unwrap();
        assert_eq!(resp.get("processed").unwrap(), true);
        assert_eq!(resp.as_object().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn test_transform_handler_preserves_all_fields() {
        let handler: TransformHandler = TransformHandler;
        let original: Value = serde_json::json!({
            "field1": "value1",
            "field2": 42,
            "field3": true,
            "nested": {"key": "value"}
        });
        let transformed: Option<Value> = handler.handle_message(original.clone()).await;

        assert!(transformed.is_some());
        let resp: Value = transformed.unwrap();
        assert_eq!(resp.get("field1").unwrap(), "value1");
        assert_eq!(resp.get("field2").unwrap(), 42);
        assert_eq!(resp.get("field3").unwrap(), true);
        assert_eq!(resp.get("nested").unwrap(), &serde_json::json!({"key": "value"}));
        assert_eq!(resp.get("processed").unwrap(), true);
    }

    #[tokio::test]
    async fn test_transform_handler_with_non_object_input() {
        let handler: TransformHandler = TransformHandler;

        let array: Value = serde_json::json!([1, 2, 3]);
        let response1: Option<Value> = handler.handle_message(array).await;
        assert!(response1.is_none());

        let string: Value = serde_json::json!("not an object");
        let response2: Option<Value> = handler.handle_message(string).await;
        assert!(response2.is_none());

        let number: Value = serde_json::json!(42);
        let response3: Option<Value> = handler.handle_message(number).await;
        assert!(response3.is_none());
    }

    /// Test message validation failure with schema constraint
    #[test]
    fn test_message_schema_rejects_wrong_type() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {"id": {"type": "integer"}},
            "required": ["id"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let invalid_msg: Value = serde_json::json!({"id": "not_an_integer"});
        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();
        assert!(!validator.is_valid(&invalid_msg));
    }

    /// Test response schema validation failure
    #[test]
    fn test_response_schema_rejects_invalid_type() {
        let handler: EchoHandler = EchoHandler;
        let response_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {"count": {"type": "integer"}},
            "required": ["count"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, None, Some(response_schema)).unwrap();

        let invalid_response: Value = serde_json::json!([1, 2, 3]);
        let validator: &SchemaValidator = state.response_schema.as_ref().unwrap();
        assert!(!validator.is_valid(&invalid_response));
    }

    /// Test message with multiple required fields missing
    #[test]
    fn test_message_missing_multiple_required_fields() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "user_id": {"type": "integer"},
                "action": {"type": "string"},
                "timestamp": {"type": "string"}
            },
            "required": ["user_id", "action", "timestamp"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let invalid_msg: Value = serde_json::json!({"other": "value"});
        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();
        assert!(!validator.is_valid(&invalid_msg));

        let partial_msg: Value = serde_json::json!({"user_id": 123});
        assert!(!validator.is_valid(&partial_msg));
    }

    /// Test deeply nested schema validation with required nested properties
    #[test]
    fn test_deeply_nested_schema_validation_failure() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "metadata": {
                    "type": "object",
                    "properties": {
                        "request": {
                            "type": "object",
                            "properties": {
                                "id": {"type": "string"}
                            },
                            "required": ["id"]
                        }
                    },
                    "required": ["request"]
                }
            },
            "required": ["metadata"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let invalid_msg: Value = serde_json::json!({
            "metadata": {
                "request": {}
            }
        });
        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();
        assert!(!validator.is_valid(&invalid_msg));
    }

    /// Test array property validation with items constraint
    #[test]
    fn test_array_property_type_validation() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "ids": {
                    "type": "array",
                    "items": {"type": "integer"}
                }
            }
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();

        let valid_msg: Value = serde_json::json!({"ids": [1, 2, 3]});
        assert!(validator.is_valid(&valid_msg));

        let invalid_msg: Value = serde_json::json!({"ids": [1, "two", 3]});
        assert!(!validator.is_valid(&invalid_msg));

        let invalid_msg2: Value = serde_json::json!({"ids": "not_an_array"});
        assert!(!validator.is_valid(&invalid_msg2));
    }

    /// Test enum/const property validation
    #[test]
    fn test_enum_property_validation() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "status": {
                    "type": "string",
                    "enum": ["pending", "active", "completed"]
                }
            },
            "required": ["status"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();

        let valid_msg: Value = serde_json::json!({"status": "active"});
        assert!(validator.is_valid(&valid_msg));

        let invalid_msg: Value = serde_json::json!({"status": "unknown"});
        assert!(!validator.is_valid(&invalid_msg));
    }

    /// Test minimum/maximum constraints on numbers
    #[test]
    fn test_number_range_validation() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "age": {
                    "type": "integer",
                    "minimum": 0,
                    "maximum": 150
                }
            },
            "required": ["age"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();

        let valid_msg: Value = serde_json::json!({"age": 25});
        assert!(validator.is_valid(&valid_msg));

        let invalid_msg: Value = serde_json::json!({"age": -1});
        assert!(!validator.is_valid(&invalid_msg));

        let invalid_msg2: Value = serde_json::json!({"age": 200});
        assert!(!validator.is_valid(&invalid_msg2));
    }

    /// Test string length constraints
    #[test]
    fn test_string_length_validation() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "username": {
                    "type": "string",
                    "minLength": 3,
                    "maxLength": 20
                }
            },
            "required": ["username"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();

        let valid_msg: Value = serde_json::json!({"username": "alice"});
        assert!(validator.is_valid(&valid_msg));

        let invalid_msg: Value = serde_json::json!({"username": "ab"});
        assert!(!validator.is_valid(&invalid_msg));

        let invalid_msg2: Value =
            serde_json::json!({"username": "this_is_a_very_long_username_over_twenty_characters"});
        assert!(!validator.is_valid(&invalid_msg2));
    }

    /// Test pattern (regex) validation
    #[test]
    fn test_pattern_validation() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "email": {
                    "type": "string",
                    "pattern": "^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\\.[a-zA-Z]{2,}$"
                }
            },
            "required": ["email"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();

        let valid_msg: Value = serde_json::json!({"email": "user@example.com"});
        assert!(validator.is_valid(&valid_msg));

        let invalid_msg: Value = serde_json::json!({"email": "user@example"});
        assert!(!validator.is_valid(&invalid_msg));

        let invalid_msg2: Value = serde_json::json!({"email": "userexample.com"});
        assert!(!validator.is_valid(&invalid_msg2));
    }

    /// Test additionalProperties constraint
    #[test]
    fn test_additional_properties_validation() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"}
            },
            "additionalProperties": false
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();

        let valid_msg: Value = serde_json::json!({"name": "Alice"});
        assert!(validator.is_valid(&valid_msg));

        let invalid_msg: Value = serde_json::json!({"name": "Bob", "age": 30});
        assert!(!validator.is_valid(&invalid_msg));
    }

    /// Test oneOf constraint (mutually exclusive properties)
    #[test]
    fn test_one_of_constraint() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "oneOf": [
                {
                    "properties": {"type": {"const": "text"}},
                    "required": ["type"]
                },
                {
                    "properties": {"type": {"const": "number"}},
                    "required": ["type"]
                }
            ]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();

        let valid_msg: Value = serde_json::json!({"type": "text"});
        assert!(validator.is_valid(&valid_msg));

        let invalid_msg: Value = serde_json::json!({"type": "unknown"});
        assert!(!validator.is_valid(&invalid_msg));
    }

    /// Test anyOf constraint (at least one match)
    #[test]
    fn test_any_of_constraint() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "value": {"type": ["string", "integer"]}
            },
            "required": ["value"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();

        let msg1: Value = serde_json::json!({"value": "text"});
        assert!(validator.is_valid(&msg1));

        let msg2: Value = serde_json::json!({"value": 42});
        assert!(validator.is_valid(&msg2));

        let invalid_msg: Value = serde_json::json!({"value": true});
        assert!(!validator.is_valid(&invalid_msg));
    }

    /// Test response validation with complex constraints
    #[test]
    fn test_response_schema_with_multiple_constraints() {
        let handler: EchoHandler = EchoHandler;
        let response_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "success": {"type": "boolean"},
                "data": {
                    "type": "object",
                    "properties": {
                        "items": {
                            "type": "array",
                            "items": {"type": "object"},
                            "minItems": 1
                        }
                    },
                    "required": ["items"]
                }
            },
            "required": ["success", "data"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, None, Some(response_schema)).unwrap();

        let validator: &SchemaValidator = state.response_schema.as_ref().unwrap();

        let valid_response: Value = serde_json::json!({
            "success": true,
            "data": {
                "items": [{"id": 1}]
            }
        });
        assert!(validator.is_valid(&valid_response));

        let invalid_response: Value = serde_json::json!({
            "success": true,
            "data": {
                "items": []
            }
        });
        assert!(!validator.is_valid(&invalid_response));

        let invalid_response2: Value = serde_json::json!({
            "success": true
        });
        assert!(!validator.is_valid(&invalid_response2));
    }

    /// Test null type validation
    #[test]
    fn test_null_value_validation() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "optional_field": {"type": ["string", "null"]},
                "required_field": {"type": "string"}
            },
            "required": ["required_field"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();

        let msg1: Value = serde_json::json!({
            "optional_field": null,
            "required_field": "value"
        });
        assert!(validator.is_valid(&msg1));

        let msg2: Value = serde_json::json!({"required_field": "value"});
        assert!(validator.is_valid(&msg2));

        let invalid_msg: Value = serde_json::json!({"required_field": null});
        assert!(!validator.is_valid(&invalid_msg));
    }

    /// Test schema with default values (they don't change validation)
    #[test]
    fn test_schema_with_defaults_still_validates() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "status": {
                    "type": "string",
                    "default": "pending"
                }
            }
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();

        let msg: Value = serde_json::json!({});
        assert!(validator.is_valid(&msg));
    }

    /// Test both message and response schema validation together
    #[test]
    fn test_both_schemas_validate_independently() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {"action": {"type": "string"}},
            "required": ["action"]
        });
        let response_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {"result": {"type": "string"}},
            "required": ["result"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), Some(response_schema)).unwrap();

        let msg_validator: &SchemaValidator = state.message_schema.as_ref().unwrap();
        let resp_validator: &SchemaValidator = state.response_schema.as_ref().unwrap();

        let valid_msg: Value = serde_json::json!({"action": "test"});
        let invalid_response: Value = serde_json::json!({"data": "oops"});

        assert!(msg_validator.is_valid(&valid_msg));
        assert!(!resp_validator.is_valid(&invalid_response));

        let invalid_msg: Value = serde_json::json!({"data": "oops"});
        let valid_response: Value = serde_json::json!({"result": "ok"});

        assert!(!msg_validator.is_valid(&invalid_msg));
        assert!(resp_validator.is_valid(&valid_response));
    }

    /// Test validation with very long/large payload
    #[test]
    fn test_validation_with_large_payload() {
        let handler: EchoHandler = EchoHandler;
        let message_schema: serde_json::Value = serde_json::json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "items": {"type": "integer"}
                }
            },
            "required": ["items"]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();

        let mut items = Vec::new();
        for i in 0..10_000 {
            items.push(i);
        }
        let large_msg: Value = serde_json::json!({"items": items});

        assert!(validator.is_valid(&large_msg));
    }

    /// Test validation error doesn't panic with invalid schema combinations
    #[test]
    fn test_mutually_exclusive_schema_properties() {
        let handler: EchoHandler = EchoHandler;

        let message_schema: serde_json::Value = serde_json::json!({
            "allOf": [
                {
                    "type": "object",
                    "properties": {"a": {"type": "string"}},
                    "required": ["a"]
                },
                {
                    "type": "object",
                    "properties": {"b": {"type": "integer"}},
                    "required": ["b"]
                }
            ]
        });

        let state: WebSocketState<EchoHandler> =
            WebSocketState::with_schemas(handler, Some(message_schema), None).unwrap();

        let validator: &SchemaValidator = state.message_schema.as_ref().unwrap();

        let valid_msg: Value = serde_json::json!({"a": "text", "b": 42});
        assert!(validator.is_valid(&valid_msg));

        let invalid_msg: Value = serde_json::json!({"a": "text"});
        assert!(!validator.is_valid(&invalid_msg));
    }
}
