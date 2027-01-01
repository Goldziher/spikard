//! A server with one WebSocket route, and what several tests do with its clients.
//!
//! Included by path from the test binaries that use it.

#![allow(dead_code)]

use axum::Router;
use axum_test::{TestServer, TestServerConfig, TestWebSocket, Transport, WsMessage};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    CloseReason, Error, ServerConfig, WebSocketContext, WebSocketHandler, WebSocketHandlerFactory, WebSocketPayload,
    WebSocketRoute, WebSocketSender,
};
use std::future::Future;
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// Longer than anything here takes.
const WAIT_LIMIT: Duration = Duration::from_secs(10);

/// Sends each message back.
pub struct Echo;

impl WebSocketHandler for Echo {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        socket.send(message).await.map_err(Error::internal)
    }
}

/// Reports how the connection of another handler ended.
pub struct Reported<H> {
    handler: H,
    closed: UnboundedSender<CloseReason>,
}

impl<H> Reported<H> {
    pub const fn new(handler: H, closed: UnboundedSender<CloseReason>) -> Self {
        Self { handler, closed }
    }
}

impl<H: WebSocketHandler> WebSocketHandler for Reported<H> {
    async fn on_open(&mut self, socket: &WebSocketSender) -> Result<(), Error> {
        self.handler.on_open(socket).await
    }

    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        self.handler.on_message(socket, message).await
    }

    async fn on_close(&mut self, reason: CloseReason) {
        self.handler.on_close(reason.clone()).await;
        // The test may have ended already.
        let _ = self.closed.send(reason);
    }
}

/// A factory of the handlers that `create` returns, and the end of each connection.
pub fn reported<H: WebSocketHandler>(
    create: impl Fn() -> H + Send + Sync + 'static,
) -> (impl WebSocketHandlerFactory, UnboundedReceiver<CloseReason>) {
    let (closed, reasons) = unbounded_channel();
    let factory = move |_: WebSocketContext| {
        let handler = Reported {
            handler: create(),
            closed: closed.clone(),
        };
        async move { Ok::<_, Error>(handler) }
    };
    (factory, reasons)
}

pub fn router(config: ServerConfig, route: WebSocketRoute<impl WebSocketHandlerFactory>) -> Router {
    let mut builder = RouterBuilder::new(config);
    builder.websocket(route);
    builder.build().expect("a valid route").into_router()
}

pub fn server(config: ServerConfig, route: WebSocketRoute<impl WebSocketHandlerFactory>) -> TestServer {
    TestServer::new_with_config(
        router(config, route),
        TestServerConfig {
            transport: Some(Transport::HttpRandomPort),
            ..TestServerConfig::default()
        },
    )
}

pub async fn connect(server: &TestServer, path: &str) -> TestWebSocket {
    server.get_websocket(path).await.into_websocket().await
}

/// Fail instead of waiting for ever.
pub async fn within<T>(task: impl Future<Output = T>) -> T {
    tokio::time::timeout(WAIT_LIMIT, task).await.expect("a result in time")
}

/// The code and the reason of the next message, which has to be a close frame.
pub async fn receive_close(socket: &mut TestWebSocket) -> (u16, String) {
    match within(socket.receive_message()).await {
        WsMessage::Close(Some(frame)) => (frame.code.into(), frame.reason.to_string()),
        other => panic!("expected a close frame with a code, got {other:?}"),
    }
}
