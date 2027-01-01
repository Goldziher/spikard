//! A handler sends when it wants to, knows the request of its connection, and is not shared with another one.

#[path = "common/raw_http.rs"]
#[allow(dead_code, reason = "no test here repeats a request")]
mod raw_http;
#[path = "common/websocket.rs"]
mod websocket;

use axum::http::{HeaderName, HeaderValue};
use bytes::Bytes;
use raw_http::{Connection, serve};
use serde_json::{Value, json};
use spikard_http::{
    CloseFrame, CloseReason, Error, ProblemCode, ServerConfig, WebSocketConfig, WebSocketContext, WebSocketHandler,
    WebSocketPayload, WebSocketRoute, WebSocketSender,
};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use websocket::{Echo, Reported, connect, receive_close, reported, router, server, within};

const HANDSHAKE_HEADERS: &str = "Host: localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
                                 Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n";

/// Sends three messages when the connection opens, and answers none.
struct Greeter;

impl WebSocketHandler for Greeter {
    async fn on_open(&mut self, socket: &WebSocketSender) -> Result<(), Error> {
        for count in 1..=3 {
            socket
                .send_json(&json!({"count": count}))
                .await
                .map_err(Error::internal)?;
        }
        Ok(())
    }

    async fn on_message(&mut self, _socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        Ok(())
    }
}

#[tokio::test]
async fn pushes_three_messages_on_open() {
    let (factory, _reasons) = reported(|| Greeter);
    let server = server(ServerConfig::default(), WebSocketRoute::new("/ws", factory));
    let mut socket = connect(&server, "/ws").await;

    for count in 1..=3 {
        assert_eq!(within(socket.receive_json::<Value>()).await, json!({"count": count}));
    }
    tokio::time::timeout(Duration::from_millis(100), socket.receive_message())
        .await
        .expect_err("there are only three messages");
}

/// Sends from a task that ends with the connection.
struct Ticker {
    context: WebSocketContext,
    ended: Option<oneshot::Sender<()>>,
}

impl WebSocketHandler for Ticker {
    async fn on_open(&mut self, socket: &WebSocketSender) -> Result<(), Error> {
        let socket = socket.clone();
        let cancelled = self.context.cancellation().cancelled();
        let ended = self.ended.take();
        tokio::spawn(async move {
            let ticks = async {
                for tick in 0.. {
                    if socket.send_json(&tick).await.is_err() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            };
            tokio::select! {
                () = ticks => {}
                () = cancelled => {}
            }
            ended.map(|ended| ended.send(()))
        });
        Ok(())
    }

    async fn on_message(&mut self, _socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        Ok(())
    }
}

#[tokio::test]
async fn a_task_of_the_handler_sends_until_the_connection_is_over() {
    let (tasks, mut started) = unbounded_channel();
    let factory = move |context: WebSocketContext| {
        let (ended, task) = oneshot::channel();
        let registered = tasks.send(task).map_err(|_| Error::internal("the test is over"));
        async move {
            registered?;
            Ok::<_, Error>(Ticker {
                context,
                ended: Some(ended),
            })
        }
    };
    let server = server(ServerConfig::default(), WebSocketRoute::new("/ws", factory));
    let mut socket = connect(&server, "/ws").await;

    for tick in 0..5 {
        assert_eq!(within(socket.receive_json::<Value>()).await, json!(tick));
    }
    let task = started.recv().await.expect("the factory ran");
    drop(socket);

    within(task).await.expect("the task ends");
}

/// Sends what it knows about the request.
struct Describe(WebSocketContext);

impl WebSocketHandler for Describe {
    async fn on_open(&mut self, socket: &WebSocketSender) -> Result<(), Error> {
        let request = self.0.request();
        let user = request.header("x-user").and_then(|user| user.to_str().ok());
        let description = json!({
            "route": request.route(),
            "path": request.path(),
            "room": request.path_params().get("room"),
            "user": user,
            "query": request.query(),
            "protocol": self.0.protocol(),
        });
        socket.send_json(&description).await.map_err(Error::internal)
    }

    async fn on_message(&mut self, _socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        Ok(())
    }
}

#[tokio::test]
#[allow(clippy::literal_string_with_formatting_args, reason = "route templates have braces")]
async fn reads_path_param_and_header_from_context() {
    let route = WebSocketRoute::new("/rooms/{room}", |context: WebSocketContext| async {
        Ok(Describe(context))
    })
    .config(WebSocketConfig {
        subprotocols: vec!["chat.v2".to_string(), "chat.v1".to_string()],
        ..WebSocketConfig::default()
    });
    let server = server(ServerConfig::default(), route);
    let mut socket = server
        .get_websocket("/rooms/blue")
        .add_query_param("since", "abc")
        .add_header(HeaderName::from_static("x-user"), HeaderValue::from_static("ada"))
        .add_header(
            HeaderName::from_static("sec-websocket-protocol"),
            HeaderValue::from_static("chat.v1, other"),
        )
        .await
        .into_websocket()
        .await;

    assert_eq!(
        within(socket.receive_json::<Value>()).await,
        json!({
            "route": "/rooms/{room}",
            "path": "/rooms/blue",
            "room": "blue",
            "user": "ada",
            "query": {"since": "abc"},
            "protocol": "chat.v1",
        })
    );
}

#[tokio::test]
#[allow(clippy::literal_string_with_formatting_args, reason = "route templates have braces")]
async fn factory_error_is_a_problem_response_before_upgrade() {
    let route = WebSocketRoute::new("/rooms/{room}", |context: WebSocketContext| async move {
        match context.request().path_params().get("room").map(String::as_str) {
            Some("open") => Ok(Echo),
            Some("full") => Err(Error::Rejected {
                code: ProblemCode::Conflict,
                detail: Some("the room is full".to_string()),
                retry_after: None,
            }),
            _ => Err(Error::internal("SENTINEL")),
        }
    });
    let address = serve(router(ServerConfig::default(), route)).await;

    for (room, status, code) in [("full", "409", "conflict"), ("broken", "500", "internal_server_error")] {
        let request = format!("GET /rooms/{room} HTTP/1.1\r\n{HANDSHAKE_HEADERS}\r\n");
        let mut refused = Connection::open(address, &request).await;

        assert_eq!(refused.status(), status, "{room}: {}", refused.received);
        refused.read_until(&format!("\"code\":\"{code}\"")).await;
        assert!(!refused.received.contains("SENTINEL"), "{}", refused.received);
    }
    let request = format!("GET /rooms/open HTTP/1.1\r\n{HANDSHAKE_HEADERS}\r\n");
    assert_eq!(Connection::open(address, &request).await.status(), "101");
}

const CHUNK: usize = 256 * 1024;
/// Far more than the system keeps for a client that does not read, and only 128 MiB.
const MOST_CHUNKS: u32 = 512;

/// A message that starts with its number.
fn chunk(number: u32) -> WebSocketPayload {
    let mut bytes = vec![0; CHUNK];
    bytes[..4].copy_from_slice(&number.to_be_bytes());
    WebSocketPayload::Binary(Bytes::from(bytes))
}

#[derive(Debug, PartialEq, Eq)]
enum Progress {
    /// The buffer stays full after this number of messages
    Full(u32),
    /// `send` found room for one more
    Resumed,
}

/// Sends until the client is behind, and then one message more.
struct Flood(UnboundedSender<Progress>);

impl WebSocketHandler for Flood {
    async fn on_open(&mut self, socket: &WebSocketSender) -> Result<(), Error> {
        let mut number = 0;
        let mut attempts = 0;
        while number < MOST_CHUNKS && attempts < 30 {
            if socket.try_send(chunk(number)).is_ok() {
                number += 1;
                attempts = 0;
            } else {
                attempts += 1;
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        self.0.send(Progress::Full(number)).map_err(Error::internal)?;

        socket.send(chunk(number)).await.map_err(Error::internal)?;
        self.0.send(Progress::Resumed).map_err(Error::internal)
    }

    async fn on_message(&mut self, _socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        Ok(())
    }
}

#[tokio::test]
async fn a_full_buffer_holds_the_handler_back_until_the_client_reads() {
    let (sender, mut progress) = unbounded_channel();
    let route = WebSocketRoute::new("/ws", move |_: WebSocketContext| {
        let handler = Flood(sender.clone());
        async move { Ok(handler) }
    })
    .config(WebSocketConfig {
        send_buffer: Some(4),
        ..WebSocketConfig::default()
    });
    let server = server(ServerConfig::default(), route);
    let mut socket = connect(&server, "/ws").await;

    let Some(Progress::Full(sent)) = within(progress.recv()).await else {
        panic!("the handler reports a full buffer first");
    };
    assert!((4..MOST_CHUNKS).contains(&sent), "{sent} messages");
    assert!(progress.try_recv().is_err(), "the last message has no room yet");

    for number in 0..=sent {
        let message = within(socket.receive_bytes()).await;
        assert_eq!(message.len(), CHUNK);
        assert_eq!(message[..4], number.to_be_bytes());
    }
    assert_eq!(within(progress.recv()).await, Some(Progress::Resumed));
}

/// Sends without an end, from a task, and reports when that task stops.
struct Endless(UnboundedSender<()>);

impl WebSocketHandler for Endless {
    async fn on_open(&mut self, socket: &WebSocketSender) -> Result<(), Error> {
        let socket = socket.clone();
        let stopped = self.0.clone();
        tokio::spawn(async move {
            while socket.send(chunk(0)).await.is_ok() {}
            stopped.send(())
        });
        Ok(())
    }

    async fn on_message(&mut self, _socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        Ok(())
    }
}

#[tokio::test]
async fn stalled_client_is_closed_by_idle_timeout() {
    let (sender, mut stopped) = unbounded_channel();
    let (factory, mut reasons) = reported(move || Endless(sender.clone()));
    let config = ServerConfig {
        stream_idle_timeout_ms: Some(300),
        ..ServerConfig::default()
    };
    let server = server(config, WebSocketRoute::new("/ws", factory));
    let _socket = connect(&server, "/ws").await;

    assert_eq!(within(reasons.recv()).await, Some(CloseReason::IdleTimeout));
    within(stopped.recv()).await.expect("the waiting task goes on");
}

/// Never returns from a message.
struct Stuck;

impl WebSocketHandler for Stuck {
    async fn on_message(&mut self, _socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        std::future::pending().await
    }
}

#[tokio::test]
async fn a_client_that_leaves_ends_a_connection_whose_handler_does_not_return() {
    let (factory, mut reasons) = reported(|| Stuck);
    let config = ServerConfig {
        stream_idle_timeout_ms: Some(0),
        ..ServerConfig::default()
    };
    let server = server(config, WebSocketRoute::new("/ws", factory));
    let mut socket = connect(&server, "/ws").await;

    for _ in 0..20 {
        socket.send_text("unread").await;
    }
    socket.close().await;

    let reason = within(reasons.recv()).await;
    assert!(matches!(reason, Some(CloseReason::Client(_))), "{reason:?}");
}

/// Closes the connection once it is cancelled, and does not return.
struct ClosesLate(WebSocketContext);

impl WebSocketHandler for ClosesLate {
    async fn on_message(&mut self, socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        self.0.cancellation().cancelled().await;
        let frame = CloseFrame::new(CloseFrame::NORMAL, "late").map_err(Error::internal)?;
        socket.close(frame).await.map_err(Error::internal)?;
        std::future::pending().await
    }
}

#[tokio::test]
async fn a_close_after_the_client_left_keeps_the_grace_deadline() {
    let (closed, mut reasons) = unbounded_channel();
    let factory = move |context: WebSocketContext| {
        let handler = Reported::new(ClosesLate(context), closed.clone());
        async move { Ok::<_, Error>(handler) }
    };
    let config = ServerConfig {
        stream_idle_timeout_ms: Some(0),
        ..ServerConfig::default()
    };
    let server = server(config, WebSocketRoute::new("/ws", factory));
    let mut socket = connect(&server, "/ws").await;

    socket.send_text("wait").await;
    socket.close().await;

    assert!(within(reasons.recv()).await.is_some());
}

/// Takes a while for each message, answers it and reports it.
struct Slow(UnboundedSender<String>);

impl WebSocketHandler for Slow {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        tokio::time::sleep(Duration::from_millis(20)).await;
        self.0
            .send(String::from_utf8_lossy(message.as_bytes()).into_owned())
            .map_err(Error::internal)?;
        socket.send(message).await.map_err(Error::internal)
    }
}

#[tokio::test]
async fn a_handler_gets_every_message_of_a_client_that_left() {
    let (sender, mut handled) = unbounded_channel();
    let (factory, mut reasons) = reported(move || Slow(sender.clone()));
    let server = server(ServerConfig::default(), WebSocketRoute::new("/ws", factory));
    let mut socket = connect(&server, "/ws").await;

    for number in 0..20 {
        socket.send_text(number.to_string()).await;
    }
    socket.close().await;

    let reason = within(reasons.recv()).await;
    assert!(matches!(reason, Some(CloseReason::Client(_))), "{reason:?}");
    for number in 0..20 {
        assert_eq!(handled.try_recv(), Ok(number.to_string()));
    }
}

/// Answers with the number of messages that it got.
struct Counter(u32);

impl WebSocketHandler for Counter {
    async fn on_message(&mut self, socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        self.0 += 1;
        socket.send_json(&self.0).await.map_err(Error::internal)
    }
}

#[tokio::test]
async fn two_connections_count_independently() {
    let server = server(
        ServerConfig::default(),
        WebSocketRoute::new("/ws", |_: WebSocketContext| async { Ok(Counter(0)) }),
    );
    let mut first = connect(&server, "/ws").await;
    let mut second = connect(&server, "/ws").await;

    for expected in 1..=3 {
        first.send_text("next").await;
        assert_eq!(within(first.receive_json::<u32>()).await, expected);
    }
    second.send_text("next").await;
    assert_eq!(within(second.receive_json::<u32>()).await, 1);
}

/// Fails with the text that it gets.
struct Failing;

impl WebSocketHandler for Failing {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        socket.send(message.clone()).await.map_err(Error::internal)?;
        Err(Error::internal(format!("{message:?}")))
    }
}

#[tokio::test]
async fn an_error_of_the_handler_closes_with_1011_after_the_queued_messages() {
    let (factory, mut reasons) = reported(|| Failing);
    let server = server(ServerConfig::default(), WebSocketRoute::new("/ws", factory));
    let mut socket = connect(&server, "/ws").await;

    socket.send_text("SENTINEL").await;

    assert_eq!(within(socket.receive_text()).await, "SENTINEL");
    assert_eq!(receive_close(&mut socket).await, (1011, String::new()));
    assert_eq!(within(reasons.recv()).await, Some(CloseReason::HandlerFailed));
}
