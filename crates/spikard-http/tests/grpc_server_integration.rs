//! gRPC against the server of the crate, through a client that does not come from this repository.

use axum::Router;
use axum::routing::get;
use bytes::{Buf, BufMut, Bytes};
use futures::channel::mpsc;
use futures_util::{StreamExt, stream};
use spikard_http::grpc::{
    GrpcConfig, GrpcHandler, GrpcHandlerResult, GrpcRequestData, GrpcResponseData, GrpcService, MessageStream, RpcMode,
    StreamingRequest,
};
use spikard_http::{ApiKeyConfig, RouterBuilder, Server, ServerConfig, ServerError, ServerHandle};
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tonic::client::Grpc;
use tonic::codec::{Codec, DecodeBuf, Decoder, EncodeBuf, Encoder, Streaming};
use tonic::codegen::http::uri::PathAndQuery;
use tonic::metadata::MetadataMap;
use tonic::transport::{Channel, Endpoint};
use tonic::{Code, Request, Status};

const WAIT_LIMIT: Duration = Duration::from_secs(10);

const MODES: [(RpcMode, &str); 4] = [
    (RpcMode::Unary, "Unary"),
    (RpcMode::ServerStreaming, "ServerStream"),
    (RpcMode::ClientStreaming, "ClientStream"),
    (RpcMode::BidirectionalStreaming, "Bidirectional"),
];

/// Passes the bytes of a message on, so that no `.proto` file is needed.
#[derive(Clone, Copy)]
struct RawCodec;

impl Codec for RawCodec {
    type Encode = Bytes;
    type Decode = Bytes;
    type Encoder = Self;
    type Decoder = Self;

    fn encoder(&mut self) -> Self {
        *self
    }

    fn decoder(&mut self) -> Self {
        *self
    }
}

impl Encoder for RawCodec {
    type Item = Bytes;
    type Error = Status;

    fn encode(&mut self, item: Bytes, dst: &mut EncodeBuf<'_>) -> Result<(), Status> {
        dst.put(item);
        Ok(())
    }
}

impl Decoder for RawCodec {
    type Item = Bytes;
    type Error = Status;

    fn decode(&mut self, src: &mut DecodeBuf<'_>) -> Result<Option<Bytes>, Status> {
        Ok(Some(src.copy_to_bytes(src.remaining())))
    }
}

/// Changes each message, and fails for the message `fail`.
struct Shout;

fn shout(message: &Bytes) -> Result<Bytes, Status> {
    if message.as_ref() == b"fail" {
        return Err(Status::failed_precondition("the order is closed"));
    }
    Ok([message.as_ref(), b"!"].concat().into())
}

fn response(payload: Bytes) -> GrpcResponseData {
    GrpcResponseData {
        payload,
        metadata: MetadataMap::new(),
    }
}

impl GrpcHandler for Shout {
    fn call(&self, request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send + '_>> {
        Box::pin(async move { shout(&request.payload).map(response) })
    }

    fn service_name(&self) -> &str {
        "test.Shout"
    }

    fn call_server_stream(
        &self,
        request: GrpcRequestData,
    ) -> Pin<Box<dyn Future<Output = Result<MessageStream, Status>> + Send + '_>> {
        Box::pin(async move {
            let answer = shout(&request.payload)?;
            let last = if answer.as_ref() == b"late!" {
                Err(Status::data_loss("the rest is missing"))
            } else {
                Ok(answer.clone())
            };
            let messages: MessageStream = Box::pin(stream::iter([Ok(answer), last]));
            Ok(messages)
        })
    }

    fn call_client_stream(
        &self,
        request: StreamingRequest,
    ) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send + '_>> {
        Box::pin(async move {
            let mut messages = request.message_stream;
            let mut answer = Vec::new();
            while let Some(message) = messages.next().await {
                answer.extend_from_slice(&shout(&message?)?);
            }
            Ok(response(answer.into()))
        })
    }

    fn call_bidi_stream(
        &self,
        request: StreamingRequest,
    ) -> Pin<Box<dyn Future<Output = Result<MessageStream, Status>> + Send + '_>> {
        Box::pin(async move {
            let answers = request
                .message_stream
                .map(|message| message.and_then(|message| shout(&message)));
            let answers: MessageStream = Box::pin(answers);
            Ok(answers)
        })
    }
}

/// An application with one HTTP route, and with the gRPC service when `grpc` has its settings.
async fn start(grpc: Option<GrpcConfig>) -> ServerHandle {
    start_with(ServerConfig::default(), grpc).await
}

async fn start_with(config: ServerConfig, grpc: Option<GrpcConfig>) -> ServerHandle {
    let config = ServerConfig { port: 0, ..config };
    let mut builder = RouterBuilder::new(config);
    builder.attach(Router::new().route("/health", get(|| async { "from the route" })));
    if let Some(config) = grpc {
        let mut service = GrpcService::new("test.Shout").expect("a valid name");
        for (mode, method) in MODES {
            service = service.method(method, mode, Arc::new(Shout)).expect("a new method");
        }
        builder.grpc(service, config);
    }
    Server::start(builder.build().expect("a valid application"))
        .await
        .expect("a free port")
}

async fn connect(address: SocketAddr) -> Channel {
    Endpoint::from_shared(format!("http://{address}"))
        .expect("a valid address")
        .timeout(WAIT_LIMIT)
        .connect()
        .await
        .expect("the server accepts the connection")
}

/// What a client gets from a call: the messages, and the status when it is not OK.
#[derive(Default)]
struct Outcome {
    messages: Vec<Bytes>,
    failure: Option<Status>,
}

impl Outcome {
    fn of_one(result: Result<tonic::Response<Bytes>, Status>) -> Self {
        match result {
            Ok(response) => Self {
                messages: vec![response.into_inner()],
                failure: None,
            },
            Err(status) => Self {
                messages: Vec::new(),
                failure: Some(status),
            },
        }
    }

    async fn of_many(result: Result<tonic::Response<Streaming<Bytes>>, Status>) -> Self {
        let mut outcome = Self::default();
        let mut messages = match result {
            Ok(response) => response.into_inner(),
            Err(status) => {
                outcome.failure = Some(status);
                return outcome;
            }
        };
        loop {
            match messages.message().await {
                Ok(Some(message)) => outcome.messages.push(message),
                Ok(None) => return outcome,
                Err(status) => {
                    outcome.failure = Some(status);
                    return outcome;
                }
            }
        }
    }

    fn assert_failure(&self, code: Code, message: &str, case: &str) {
        let status = self.failure.as_ref().unwrap_or_else(|| panic!("{case}: no failure"));
        assert_eq!((status.code(), status.message()), (code, message), "{case}");
    }
}

async fn call(channel: &Channel, mode: RpcMode, method: &str, messages: &[&'static str]) -> Outcome {
    let mut client = Grpc::new(channel.clone());
    client.ready().await.expect("an open connection");
    let path: PathAndQuery = format!("/test.Shout/{method}").parse().expect("a valid path");
    let messages: Vec<Bytes> = messages
        .iter()
        .map(|text| Bytes::from_static(text.as_bytes()))
        .collect();
    let first = messages.first().cloned().expect("a message");
    let all = stream::iter(messages);
    match mode {
        RpcMode::Unary => Outcome::of_one(client.unary(Request::new(first), path, RawCodec).await),
        RpcMode::ClientStreaming => Outcome::of_one(client.client_streaming(Request::new(all), path, RawCodec).await),
        RpcMode::ServerStreaming => {
            Outcome::of_many(client.server_streaming(Request::new(first), path, RawCodec).await).await
        }
        RpcMode::BidirectionalStreaming => {
            Outcome::of_many(client.streaming(Request::new(all), path, RawCodec).await).await
        }
        other => panic!("{other:?} has no test"),
    }
}

#[tokio::test]
async fn a_client_calls_a_method_of_each_mode() {
    let server = start(Some(GrpcConfig::default())).await;
    let channel = connect(server.local_addr()).await;
    let mut exercised = 0;

    for (mode, method) in MODES {
        let (sent, expected): (&[&str], &[&str]) = match mode {
            RpcMode::Unary => (&["a"], &["a!"]),
            RpcMode::ServerStreaming => (&["a"], &["a!", "a!"]),
            RpcMode::ClientStreaming => (&["a", "b"], &["a!b!"]),
            _ => (&["a", "b"], &["a!", "b!"]),
        };
        let outcome = call(&channel, mode, method, sent).await;
        assert!(outcome.failure.is_none(), "{method}: {:?}", outcome.failure);
        assert_eq!(outcome.messages, expected, "{method}");

        let outcome = call(&channel, mode, method, &["fail"]).await;
        outcome.assert_failure(Code::FailedPrecondition, "the order is closed", method);
        assert!(outcome.messages.is_empty(), "{method}: {:?}", outcome.messages);
        exercised += 1;
    }

    assert_eq!(exercised, 4);
}

/// Open a bidirectional call and leave its request open. The first item is the sender for more messages.
async fn converse(channel: &Channel) -> (mpsc::UnboundedSender<Bytes>, Streaming<Bytes>) {
    let mut client = Grpc::new(channel.clone());
    client.ready().await.expect("an open connection");
    let (sender, messages) = mpsc::unbounded();
    let path = PathAndQuery::from_static("/test.Shout/Bidirectional");
    let answers = client
        .streaming(Request::new(messages), path, RawCodec)
        .await
        .expect("the call starts")
        .into_inner();
    (sender, answers)
}

/// Send one message and wait for the answer to it.
async fn say(sender: &mpsc::UnboundedSender<Bytes>, answers: &mut Streaming<Bytes>, text: &'static str) -> Bytes {
    sender
        .unbounded_send(Bytes::from_static(text.as_bytes()))
        .expect("the call is open");
    tokio::time::timeout(WAIT_LIMIT, answers.message())
        .await
        .expect("an answer while the request is open")
        .expect("no failure")
        .expect("a message")
}

#[tokio::test]
async fn a_message_is_answered_before_the_client_sends_the_next_one() {
    let server = start(Some(GrpcConfig::default())).await;
    let channel = connect(server.local_addr()).await;
    let (sender, mut answers) = converse(&channel).await;

    assert_eq!(say(&sender, &mut answers, "a").await, "a!");
    assert_eq!(say(&sender, &mut answers, "b").await, "b!");

    drop(sender);
    assert!(answers.message().await.expect("no failure").is_none());
}

#[tokio::test]
async fn a_call_in_progress_completes_after_a_stop() {
    let server = start(Some(GrpcConfig::default())).await;
    let channel = connect(server.local_addr()).await;
    let (sender, mut answers) = converse(&channel).await;
    assert_eq!(say(&sender, &mut answers, "a").await, "a!");

    server.stop();
    // Long enough for the server to tell the client that it takes no more calls. ~keep
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(say(&sender, &mut answers, "b").await, "b!");
    drop(sender);
    assert!(answers.message().await.expect("no failure").is_none());

    tokio::time::timeout(WAIT_LIMIT, server.wait())
        .await
        .expect("the server ends")
        .expect("every call completed");
}

#[tokio::test]
async fn a_call_that_does_not_end_is_aborted() {
    let config = ServerConfig {
        shutdown_timeout_ms: Some(300),
        ..ServerConfig::default()
    };
    let server = start_with(config, Some(GrpcConfig::default())).await;
    let channel = connect(server.local_addr()).await;
    let (sender, mut answers) = converse(&channel).await;
    assert_eq!(say(&sender, &mut answers, "a").await, "a!");

    let error = tokio::time::timeout(WAIT_LIMIT, server.shutdown())
        .await
        .expect("the server ends")
        .expect_err("the call is open");

    assert!(
        matches!(&*error, ServerError::DrainTimeout { aborted_connections: 1 }),
        "{error}"
    );
    answers.message().await.expect_err("the connection is gone");
}

/// Call the client-streaming method with a request that does not end.
async fn call_without_end(channel: &Channel) -> Status {
    let mut client = Grpc::new(channel.clone());
    client.ready().await.expect("an open connection");
    let path = PathAndQuery::from_static("/test.Shout/ClientStream");
    let endless = Request::new(stream::pending::<Bytes>());
    client
        .client_streaming(endless, path, RawCodec)
        .await
        .expect_err("the method cannot answer")
}

#[tokio::test]
async fn a_method_that_does_not_answer_exceeds_its_deadline() {
    let limited_server = ServerConfig {
        response_headers_timeout_ms: Some(200),
        ..ServerConfig::default()
    };
    let limited_service = GrpcConfig {
        request_timeout: Some(1),
        ..GrpcConfig::default()
    };
    for (config, grpc, message) in [
        (
            limited_server,
            GrpcConfig::default(),
            "The request did not complete within the time limit",
        ),
        (
            ServerConfig::default(),
            limited_service,
            "The method did not answer within 1 s",
        ),
    ] {
        let server = start_with(config, Some(grpc)).await;
        let channel = connect(server.local_addr()).await;

        let status = call_without_end(&channel).await;

        assert_eq!((status.code(), status.message()), (Code::DeadlineExceeded, message));
    }
}

#[tokio::test]
async fn a_call_without_credentials_is_unauthenticated() {
    let config = ServerConfig {
        api_key_auth: Some(ApiKeyConfig::from_keys(["server-key"])),
        ..ServerConfig::default()
    };
    let server = start_with(config, Some(GrpcConfig::default())).await;
    let channel = connect(server.local_addr()).await;

    let outcome = call(&channel, RpcMode::Unary, "Unary", &["a"]).await;

    let status = outcome.failure.expect("there is no key");
    assert_eq!(status.code(), Code::Unauthenticated, "{status:?}");
}

#[tokio::test]
async fn a_stream_that_fails_late_delivers_its_messages_and_then_the_status() {
    let server = start(Some(GrpcConfig::default())).await;
    let channel = connect(server.local_addr()).await;

    let outcome = call(&channel, RpcMode::ServerStreaming, "ServerStream", &["late"]).await;

    assert_eq!(outcome.messages, ["late!"]);
    outcome.assert_failure(Code::DataLoss, "the rest is missing", "ServerStream");
}

#[tokio::test]
async fn an_unknown_method_is_unimplemented() {
    let server = start(Some(GrpcConfig::default())).await;
    let channel = connect(server.local_addr()).await;

    let outcome = call(&channel, RpcMode::Unary, "Missing", &["a"]).await;

    let status = outcome.failure.expect("no such method");
    assert_eq!(status.code(), Code::Unimplemented, "{status:?}");
}

#[tokio::test]
async fn the_connection_announces_the_stream_limit() {
    let server = start(Some(GrpcConfig {
        max_concurrent_streams: 7,
        ..GrpcConfig::default()
    }))
    .await;
    let stream = TcpStream::connect(server.local_addr()).await.expect("connect");
    let (client, connection) = h2::client::handshake(stream).await.expect("send the preface");
    tokio::spawn(connection);

    let announced = async {
        while client.current_max_send_streams() != 7 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };

    tokio::time::timeout(WAIT_LIMIT, announced)
        .await
        .expect("a SETTINGS frame with the limit");
}

/// Send `request` on a new connection and read until the server closes it.
async fn exchange(address: SocketAddr, request: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect(address).await.expect("connect");
    stream.write_all(request).await.expect("write the request");
    let mut received = Vec::new();
    // The server can reset a connection with unread bytes, which is a way to refuse it. ~keep
    let _ = tokio::time::timeout(WAIT_LIMIT, stream.read_to_end(&mut received))
        .await
        .expect("the server closes the connection");
    received
}

#[tokio::test]
async fn an_http1_route_works_beside_grpc() {
    let server = start(Some(GrpcConfig::default())).await;

    let received = exchange(
        server.local_addr(),
        b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;

    let received = String::from_utf8(received).expect("a text response");
    assert!(received.starts_with("HTTP/1.1 200"), "{received}");
    assert!(received.ends_with("from the route"), "{received}");
}

#[tokio::test]
async fn an_http2_client_is_refused_without_a_grpc_service() {
    let server = start(None).await;

    let received = exchange(server.local_addr(), HTTP2_HELLO).await;

    assert!(
        received.is_empty() || received.starts_with(b"HTTP/1.1 400"),
        "{}",
        String::from_utf8_lossy(&received)
    );
}

/// The preface of a client and an empty SETTINGS frame.
const HTTP2_HELLO: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\x00\x00\x00\x04\x00\x00\x00\x00\x00";

const FRAME_SETTINGS: u8 = 4;
const FRAME_PING: u8 = 6;

/// The types of the HTTP/2 frames in `received`.
fn frame_types(mut received: &[u8]) -> Vec<u8> {
    let mut types = Vec::new();
    while let Some((&[a, b, c, kind, ..], rest)) = received.split_first_chunk::<9>() {
        types.push(kind);
        let length = usize::try_from(u32::from_be_bytes([0, a, b, c])).expect("24 bits");
        received = rest.get(length..).unwrap_or_default();
    }
    types
}

#[tokio::test]
async fn a_client_that_does_not_answer_a_ping_is_disconnected() {
    let server = start(Some(GrpcConfig {
        keepalive_interval: 1,
        keepalive_timeout: 1,
        ..GrpcConfig::default()
    }))
    .await;

    let received = exchange(server.local_addr(), HTTP2_HELLO).await;

    let types = frame_types(&received);
    assert_eq!(types.first(), Some(&FRAME_SETTINGS), "{types:?}");
    assert!(types.contains(&FRAME_PING), "{types:?}");
}

#[tokio::test]
async fn a_server_without_keep_alive_sends_no_ping() {
    let server = start(Some(GrpcConfig {
        enable_keepalive: false,
        keepalive_interval: 1,
        keepalive_timeout: 1,
        ..GrpcConfig::default()
    }))
    .await;
    let mut stream = TcpStream::connect(server.local_addr()).await.expect("connect");
    stream.write_all(HTTP2_HELLO).await.expect("write the preface");

    let mut received = Vec::new();
    tokio::time::timeout(Duration::from_secs(3), stream.read_to_end(&mut received))
        .await
        .expect_err("the connection stays open");

    let types = frame_types(&received);
    assert_eq!(types.first(), Some(&FRAME_SETTINGS), "{types:?}");
    assert!(!types.contains(&FRAME_PING), "{types:?}");
}

#[tokio::test]
async fn a_client_has_a_limited_time_for_its_first_bytes() {
    let limit = Duration::from_millis(300);
    let config = ServerConfig {
        header_read_timeout_ms: Some(300),
        ..ServerConfig::default()
    };
    let server = start_with(config, Some(GrpcConfig::default())).await;

    for sent in ["", "PRI * HTTP/2.0\r\n", "GET /health HTTP/1.1\r\n"] {
        let start = Instant::now();

        let received = exchange(server.local_addr(), sent.as_bytes()).await;

        assert!(received.is_empty(), "{sent:?}: {}", String::from_utf8_lossy(&received));
        assert!(start.elapsed() >= limit, "{sent:?}: {:?}", start.elapsed());
    }
}

#[tokio::test]
async fn an_http1_request_can_arrive_in_pieces() {
    let server = start(Some(GrpcConfig::default())).await;
    let mut stream = TcpStream::connect(server.local_addr()).await.expect("connect");
    stream.set_nodelay(true).expect("a TCP option");

    // The first piece could also be the start of the HTTP/2 preface. ~keep
    for piece in [
        "P",
        "UT /health HTTP/1.1\r\nHost: localhost\r\n",
        "Connection: close\r\n\r\n",
    ] {
        stream.write_all(piece.as_bytes()).await.expect("write a piece");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let mut received = String::new();
    tokio::time::timeout(WAIT_LIMIT, stream.read_to_string(&mut received))
        .await
        .expect("the server closes the connection")
        .expect("a text response");
    assert!(received.starts_with("HTTP/1.1 405"), "{received}");
}
