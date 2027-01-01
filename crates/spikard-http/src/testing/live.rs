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
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use crate::TestingError;

/// The most bytes of one event that the client keeps.
const MAX_EVENT_BYTES: usize = 16 * 1024 * 1024;

/// How long [`LiveSocket::close`] waits for the close frame to be written.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);

fn connection_failed(error: impl std::error::Error + Send + Sync + 'static) -> TestingError {
    TestingError::Connection(Box::new(error))
}

/// One event as the client received it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(alef, alef(skip))]
#[non_exhaustive]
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
#[non_exhaustive]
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
    connection_task: Option<AbortOnDropHandle<()>>,
}

impl LiveSse {
    /// Request `path` from the server at `address`.
    ///
    /// # Errors
    ///
    /// Returns [`TestingError::Refused`] when the server does not answer 200, and [`TestingError::Connection`] when the
    /// connection fails.
    pub async fn connect(address: SocketAddr, path: &str, headers: &[(String, String)]) -> Result<Self, TestingError> {
        let stream = TcpStream::connect(address).await.map_err(connection_failed)?;
        let (mut sender, connection) = hyper::client::conn::http1::handshake::<_, Empty<Bytes>>(TokioIo::new(stream))
            .await
            .map_err(connection_failed)?;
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
        let request = request.body(Empty::<Bytes>::new()).map_err(connection_failed)?;
        let response = sender.send_request(request).await.map_err(connection_failed)?;
        let status = response.status();
        let body = response.into_body();
        if status != hyper::StatusCode::OK {
            let body = body.collect().await.map_err(connection_failed)?.to_bytes();
            return Err(TestingError::Refused {
                status: status.as_u16(),
                body: Some(String::from_utf8_lossy(&body).into_owned()),
            });
        }
        Ok(Self {
            reader: Mutex::new(SseReader {
                body: Some(body),
                pending: Vec::new(),
                event: LiveSseEvent::default(),
                has_data: false,
                last_id: None,
                connection_task: Some(connection),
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
    /// Returns [`TestingError::Connection`] when the connection fails, and [`TestingError::EventTooLarge`].
    pub async fn next_event(&self) -> Result<Option<LiveSseEvent>, TestingError> {
        let read = async { self.reader.lock().await.next_event().await };
        self.closed.run_until_cancelled(read).await.unwrap_or(Ok(None))
    }

    /// Close the connection. A call of [`next_event`](Self::next_event) that waits returns.
    pub async fn close(&self) {
        self.closed.cancel();
        let mut reader = self.reader.lock().await;
        reader.body = None;
        reader.connection_task = None;
    }
}

impl SseReader {
    async fn next_event(&mut self) -> Result<Option<LiveSseEvent>, TestingError> {
        loop {
            if let Some(event) = self.buffered_event()? {
                return Ok(Some(event));
            }
            let Some(body) = self.body.as_mut() else {
                return Ok(None);
            };
            let Some(frame) = body.frame().await else {
                self.body = None;
                return Ok(None);
            };
            if let Ok(data) = frame.map_err(connection_failed)?.into_data() {
                self.pending.extend_from_slice(&data);
            }
        }
    }

    /// The next event that the bytes received so far complete.
    ///
    /// A frame can hold several events, so the size limit applies line by line to the event that is being read, not to
    /// all the bytes that wait.
    fn buffered_event(&mut self) -> Result<Option<LiveSseEvent>, TestingError> {
        while let Some(end) = self.pending.iter().position(|byte| *byte == b'\n') {
            self.check_size(end + 1)?;
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            if let Some(event) = self.line(line.trim_end_matches(['\r', '\n'])) {
                return Ok(Some(event));
            }
        }
        self.check_size(self.pending.len())?;
        Ok(None)
    }

    /// Fail when the current event and `more` bytes of it exceed the limit.
    const fn check_size(&self, more: usize) -> Result<(), TestingError> {
        if self.event.data.len() + more > MAX_EVENT_BYTES {
            return Err(TestingError::EventTooLarge);
        }
        Ok(())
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
#[non_exhaustive]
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
    /// Returns [`TestingError::Refused`] when the server refuses the handshake, and [`TestingError::Connection`] when
    /// the connection fails.
    pub async fn connect(address: SocketAddr, path: &str, headers: &[(String, String)]) -> Result<Self, TestingError> {
        let mut request = format!("ws://{address}{path}")
            .into_client_request()
            .map_err(connection_failed)?;
        for (name, value) in headers {
            let name = hyper::header::HeaderName::from_bytes(name.as_bytes()).map_err(connection_failed)?;
            let value = hyper::header::HeaderValue::from_str(value).map_err(connection_failed)?;
            request.headers_mut().insert(name, value);
        }
        let (socket, _) = tokio_tungstenite::connect_async(request)
            .await
            .map_err(|error| match error {
                WsError::Http(response) => TestingError::Refused {
                    status: response.status().as_u16(),
                    body: None,
                },
                other => connection_failed(other),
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
    /// Returns [`TestingError::Connection`] when the message cannot be sent.
    pub async fn send_text(&self, text: String) -> Result<(), TestingError> {
        self.send(Message::Text(text.into())).await
    }

    /// Send a binary message.
    ///
    /// # Errors
    ///
    /// Returns [`TestingError::Connection`] when the message cannot be sent.
    pub async fn send_binary(&self, data: Vec<u8>) -> Result<(), TestingError> {
        self.send(Message::Binary(data.into())).await
    }

    async fn send(&self, message: Message) -> Result<(), TestingError> {
        self.sink.lock().await.send(message).await.map_err(connection_failed)
    }

    /// The next text, binary or close message. Dropping the future loses nothing.
    ///
    /// # Errors
    ///
    /// Returns [`TestingError::Closed`] when the connection is closed, and [`TestingError::Connection`] when it fails.
    pub async fn receive(&self) -> Result<LiveMessage, TestingError> {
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
                    Some(Err(error)) => return Err(connection_failed(error)),
                    None => return Err(TestingError::Closed),
                }
            }
        };
        self.closed
            .run_until_cancelled(read)
            .await
            .unwrap_or(Err(TestingError::Closed))
    }

    /// Close the connection. A call of [`receive`](Self::receive) that waits returns. A second call does nothing.
    ///
    /// It returns after at most a second, also when the server takes no data.
    pub async fn close(&self, code: u16, reason: String) {
        if self.closed.is_cancelled() {
            return;
        }
        let frame = CloseFrame {
            code: CloseCode::from(code),
            reason: reason.into(),
        };
        // First, so that a waiting `receive` returns although the write may not. ~keep
        self.closed.cancel();
        // This fails when the server has closed the connection already, or takes no data.
        let _ = tokio::time::timeout(CLOSE_TIMEOUT, self.send(Message::Close(Some(frame)))).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(pending: Vec<u8>) -> SseReader {
        SseReader {
            body: None,
            pending,
            event: LiveSseEvent::default(),
            has_data: false,
            last_id: None,
            connection_task: None,
        }
    }

    #[test]
    fn the_size_limit_ignores_the_events_that_follow() {
        let data = "a".repeat(MAX_EVENT_BYTES - 32);
        let next = "b".repeat(64);
        let mut reader = reader(format!("data: {data}\n\ndata: {next}\n\n").into_bytes());

        let first = reader.buffered_event().expect("within the limit").expect("an event");
        let second = reader.buffered_event().expect("within the limit").expect("an event");

        assert_eq!(first.data.len(), data.len());
        assert_eq!(second.data, next);
    }

    #[test]
    fn an_event_over_the_size_limit_fails_complete_or_not() {
        let line = format!("data: {}\n", "a".repeat(MAX_EVENT_BYTES / 2));
        let complete = format!("{line}{line}\n");
        let unfinished = "a".repeat(MAX_EVENT_BYTES + 1);

        for bytes in [complete, unfinished] {
            assert!(reader(bytes.into_bytes()).buffered_event().is_err());
        }
    }

    #[tokio::test]
    async fn a_close_returns_when_the_server_takes_no_data() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let address = listener.local_addr().expect("an address");
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("a connection");
            let socket = tokio_tungstenite::accept_async(stream).await.expect("a handshake");
            std::future::pending::<()>().await;
            drop(socket);
        });
        let socket = LiveSocket::connect(address, "/", &[]).await.expect("an open socket");

        let calls = async {
            tokio::join!(
                // More than the socket buffers hold, so the write waits and keeps the sink. ~keep
                tokio::time::timeout(Duration::from_secs(5), socket.send_binary(vec![0; 64 * 1024 * 1024])),
                socket.receive(),
                async {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    socket.close(1000, String::new()).await;
                },
            )
        };
        let (_, received, ()) = tokio::time::timeout(Duration::from_secs(10), calls)
            .await
            .expect("close and receive return");

        assert!(matches!(received, Err(TestingError::Closed)), "{received:?}");
        server.abort();
    }
}
