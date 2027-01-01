#[path = "messages.rs"]
mod messages;

use crate::support::{Server, TestResult};
use messages::{GetUserRequest, User};
use prost::Message;
use std::time::Duration;
use tonic::client::Grpc;
use tonic::codec::{Codec, DecodeBuf, Decoder, EncodeBuf, Encoder};
use tonic::codegen::http::uri::PathAndQuery;
use tonic::transport::Endpoint;
use tonic::{Code, Request, Status};

const CALL_TIMEOUT: Duration = Duration::from_secs(20);

/// Writes a `GetUserRequest` and reads a `User`.
#[derive(Clone, Copy)]
struct GetUserCodec;

impl Codec for GetUserCodec {
    type Encode = GetUserRequest;
    type Decode = User;
    type Encoder = Self;
    type Decoder = Self;

    fn encoder(&mut self) -> Self {
        *self
    }

    fn decoder(&mut self) -> Self {
        *self
    }
}

impl Encoder for GetUserCodec {
    type Item = GetUserRequest;
    type Error = Status;

    fn encode(&mut self, item: GetUserRequest, dst: &mut EncodeBuf<'_>) -> Result<(), Status> {
        item.encode(dst).map_err(|error| Status::internal(error.to_string()))
    }
}

impl Decoder for GetUserCodec {
    type Item = User;
    type Error = Status;

    fn decode(&mut self, src: &mut DecodeBuf<'_>) -> Result<Option<User>, Status> {
        User::decode(src)
            .map(Some)
            .map_err(|error| Status::internal(error.to_string()))
    }
}

/// Call `GetUser` on a running example. The inner result is the answer of the service.
async fn get_user(server: &Server, id: i32) -> TestResult<Result<User, Status>> {
    let channel = Endpoint::from_shared(format!("http://127.0.0.1:{}", server.port()))?
        .timeout(CALL_TIMEOUT)
        .connect()
        .await?;
    let mut client = Grpc::new(channel);
    client.ready().await?;
    let path = PathAndQuery::from_static("/userservice.UserService/GetUser");
    let response = client
        .unary(Request::new(GetUserRequest { id }), path, GetUserCodec)
        .await;
    Ok(response.map(tonic::Response::into_inner))
}

#[tokio::test]
async fn answers_with_the_user() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_grpc"), &[])?;

    let user = get_user(&server, 1).await??;

    assert_eq!(user.id, 1);
    assert_eq!(user.name, "Ada");
    assert_eq!(user.email, "ada@example.com");
    Ok(())
}

#[tokio::test]
async fn reports_an_unknown_user() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_grpc"), &[])?;

    let answer = get_user(&server, 2).await?;

    assert_eq!(answer.map_err(|status| status.code()), Err(Code::NotFound));
    Ok(())
}
