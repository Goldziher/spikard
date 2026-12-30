//! Clients for the SSE and WebSocket routes of a server that listens on a socket.
//!
//! The test clients of the language bindings use them. They read incrementally, unlike [`SseStream`](super::SseStream),
//! which needs a response that has ended. Every method takes `&self`, so that one thread can close a connection while
//! another one waits for a message.

use bytes::Bytes;
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Empty};
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use std::net::SocketAddr;
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

/// The error of a call on a connection that is closed.
const CLOSED: &str = "the connection is closed";

/// The most bytes of one event that the client keeps.
const MAX_EVENT_BYTES: usize = 16 * 1024 * 1024;

/// One event as the client received it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(alef, alef(skip))]
pub struct LiveSseEvent {
    /// The event type
    pub event: Option<String>,
    /// The data lines, joined with a line break
    pub data: String,
    /// The last ID of the stream
    pub id: Option<String>,
    /// The reconnect time in milliseconds
    pub retry: Option<u64>,
}

/// A stream of server-sent events.
#[cfg_attr(alef, alef(skip))]
pub struct LiveSse {
    reader: Mutex<SseReader>,
    closed: CancellationToken,
}

struct SseReader {
    body: Option<Incoming>,
    /// Bytes that are not a whole line yet
    pending: Vec<u8>,
    /// The event that is being read
    event: LiveSseEvent,
    has_data: bool,
    last_id: Option<String>,
    /// Drives the connection. Dropping it closes the socket.
    _connection: Option<AbortOnDropHandle<()>>,
}

impl LiveSse {
    /// Request `path` from the server at `address`.
    ///
    /// # Errors
    ///
    /// Returns a text with the status and the body when the server does not answer 200, and with the cause when the
    /// connection fails.
    pub async fn connect(address: SocketAddr, path: &str, headers: &[(String, String)]) -> Result<Self, String> {
        let stream = TcpStream::connect(address).await.map_err(|error| error.to_string())?;
        let (mut sender, connection) = hyper::client::conn::http1::handshake::<_, Empty<Bytes>>(TokioIo::new(stream))
            .await
            .map_err(|error| error.to_string())?;
        let connection = AbortOnDropHandle::new(tokio::spawn(async move {
            // The reader of the body gets the error.
            let _ = connection.await;
        }));
        let mut request = hyper::Request::get(path)
            .header("host", address.to_string())
            .header("accept", "text/event-stream");
        for (name, value) in headers {
            request = request.header(name.as_str(), value.as_str());
        }
        let request = request.body(Empty::<Bytes>::new()).map_err(|error| error.to_string())?;
        let response = sender.send_request(request).await.map_err(|error| error.to_string())?;
        let status = response.status();
        let body = response.into_body();
        if status != hyper::StatusCode::OK {
            let body = body.collect().await.map_err(|error| error.to_string())?.to_bytes();
            return Err(format!(
                "the server answered {}: {}",
                status.as_u16(),
                String::from_utf8_lossy(&body)
            ));
        }
        Ok(Self {
            reader: Mutex::new(SseReader {
                body: Some(body),
                pending: Vec::new(),
                event: LiveSseEvent::default(),
                has_data: false,
                last_id: None,
                _connection: Some(connection),
            }),
            closed: CancellationToken::new(),
        })
    }

    /// The next event. `None` when the stream has ended or was closed.
    ///
    /// Dropping the future loses nothing.
    ///
    /// # Errors
    ///
    /// Returns the cause when the connection fails, and a text when an event is too large.
    pub async fn next_event(&self) -> Result<Option<LiveSseEvent>, String> {
        let read = async { self.reader.lock().await.next_event().await };
        self.closed.run_until_cancelled(read).await.unwrap_or(Ok(None))
    }

    /// Close the connection. A call of [`next_event`](Self::next_event) that waits returns.
    pub async fn close(&self) {
        self.closed.cancel();
        let mut reader = self.reader.lock().await;
        reader.body = None;
        reader._connection = None;
    }
}

impl SseReader {
    async fn next_event(&mut self) -> Result<Option<LiveSseEvent>, String> {
        loop {
            while let Some(end) = self.pending.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.pending.drain(..=end).collect();
                let line = String::from_utf8_lossy(&line);
                if let Some(event) = self.line(line.trim_end_matches(['\r', '\n'])) {
                    return Ok(Some(event));
                }
            }
            let Some(body) = self.body.as_mut() else {
                return Ok(None);
            };
            let Some(frame) = body.frame().await else {
                self.body = None;
                return Ok(None);
            };
            if let Ok(data) = frame.map_err(|error| error.to_string())?.into_data() {
                self.pending.extend_from_slice(&data);
                if self.pending.len() + self.event.data.len() > MAX_EVENT_BYTES {
                    return Err("an event is too large".to_owned());
                }
            }
        }
    }

    /// Read one line. A blank line completes an event.
    fn line(&mut self, line: &str) -> Option<LiveSseEvent> {
        if line.is_empty() {
            let mut event = std::mem::take(&mut self.event);
            if !std::mem::take(&mut self.has_data) {
                return None;
            }
            event.id.clone_from(&self.last_id);
            return Some(event);
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => self.event.event = Some(value.to_owned()),
            "data" => {
                if self.has_data {
                    self.event.data.push('\n');
                }
                self.event.data.push_str(value);
                self.has_data = true;
            }
            "id" => self.last_id = Some(value.to_owned()),
            "retry" => self.event.retry = value.parse().ok(),
            _ => {}
        }
        None
    }
}

/// A message that the client received.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(alef, alef(skip))]
pub enum LiveMessage {
    /// A text message
    Text(String),
    /// A binary message
    Binary(Vec<u8>),
    /// The server closed the connection
    Close {
        /// The close code; 1005 when the frame has none
        code: u16,
        /// The reason, which can be empty
        reason: String,
    },
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// A WebSocket connection.
#[cfg_attr(alef, alef(skip))]
pub struct LiveSocket {
    sink: Mutex<SplitSink<Socket, Message>>,
    stream: Mutex<SplitStream<Socket>>,
    closed: CancellationToken,
}

impl LiveSocket {
    /// Open a WebSocket to `path` on the server at `address`.
    ///
    /// # Errors
    ///
    /// Returns a text with the status when the server refuses the handshake, and with the cause when the connection
    /// fails.
    pub async fn connect(address: SocketAddr, path: &str, headers: &[(String, String)]) -> Result<Self, String> {
        let mut request = format!("ws://{address}{path}")
            .into_client_request()
            .map_err(|error| error.to_string())?;
        for (name, value) in headers {
            let name = hyper::header::HeaderName::from_bytes(name.as_bytes()).map_err(|error| error.to_string())?;
            let value = hyper::header::HeaderValue::from_str(value).map_err(|error| error.to_string())?;
            request.headers_mut().insert(name, value);
        }
        let (socket, _) = tokio_tungstenite::connect_async(request)
            .await
            .map_err(|error| match error {
                WsError::Http(response) => format!("the server answered {}", response.status().as_u16()),
                other => other.to_string(),
            })?;
        let (sink, stream) = socket.split();
        Ok(Self {
            sink: Mutex::new(sink),
            stream: Mutex::new(stream),
            closed: CancellationToken::new(),
        })
    }

    /// Send a text message.
    ///
    /// # Errors
    ///
    /// Returns the cause when the message cannot be sent.
    pub async fn send_text(&self, text: String) -> Result<(), String> {
        self.send(Message::Text(text.into())).await
    }

    /// Send a binary message.
    ///
    /// # Errors
    ///
    /// Returns the cause when the message cannot be sent.
    pub async fn send_binary(&self, data: Vec<u8>) -> Result<(), String> {
        self.send(Message::Binary(data.into())).await
    }

    async fn send(&self, message: Message) -> Result<(), String> {
        self.sink
            .lock()
            .await
            .send(message)
            .await
            .map_err(|error| error.to_string())
    }

    /// The next text, binary or close message. Dropping the future loses nothing.
    ///
    /// # Errors
    ///
    /// Returns a text when the connection is closed, and the cause when it fails.
    pub async fn receive(&self) -> Result<LiveMessage, String> {
        let read = async {
            let mut stream = self.stream.lock().await;
            loop {
                match stream.next().await {
                    Some(Ok(Message::Text(text))) => return Ok(LiveMessage::Text(text.as_str().to_owned())),
                    Some(Ok(Message::Binary(data))) => return Ok(LiveMessage::Binary(data.to_vec())),
                    Some(Ok(Message::Close(frame))) => {
                        return Ok(frame.map_or_else(
                            || LiveMessage::Close {
                                code: 1005,
                                reason: String::new(),
                            },
                            |frame| LiveMessage::Close {
                                code: frame.code.into(),
                                reason: frame.reason.as_str().to_owned(),
                            },
                        ));
                    }
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return Err(error.to_string()),
                    None => return Err(CLOSED.to_owned()),
                }
            }
        };
        self.closed
            .run_until_cancelled(read)
            .await
            .unwrap_or_else(|| Err(CLOSED.to_owned()))
    }

    /// Close the connection. A call of [`receive`](Self::receive) that waits returns. A second call does nothing.
    pub async fn close(&self, code: u16, reason: String) {
        if self.closed.is_cancelled() {
            return;
        }
        let frame = CloseFrame {
            code: CloseCode::from(code),
            reason: reason.into(),
        };
        // This fails when the server has closed the connection already.
        let _ = self.send(Message::Close(Some(frame))).await;
        self.closed.cancel();
    }
}
