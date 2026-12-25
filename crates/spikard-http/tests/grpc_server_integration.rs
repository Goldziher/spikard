//! gRPC against the server of the crate, through a client that does not come from this repository.

use axum::Router;
use axum::routing::get;
use bytes::{Buf, BufMut, Bytes};
use futures_util::{StreamExt, stream};
use spikard_http::grpc::{
    GrpcConfig, GrpcHandler, GrpcHandlerResult, GrpcRequestData, GrpcResponseData, GrpcService, MessageStream, RpcMode,
    StreamingRequest,
};
use spikard_http::{RouterBuilder, Server, ServerConfig, ServerHandle};
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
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
    let config = ServerConfig {
        port: 0,
        ..ServerConfig::default()
    };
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

    // The preface of a client and an empty SETTINGS frame. ~keep
    let received = exchange(
        server.local_addr(),
        b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\x00\x00\x00\x04\x00\x00\x00\x00\x00",
    )
    .await;

    assert!(
        received.is_empty() || received.starts_with(b"HTTP/1.1 400"),
        "{}",
        String::from_utf8_lossy(&received)
    );
}
