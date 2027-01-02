//! A gRPC service. A preview behind the feature `unstable-grpc` of the `spikard` crate.

// region: handler
mod messages;

use messages::{GetUserRequest, User};
use prost::Message;
use spikard::grpc::{GrpcHandler, GrpcHandlerResult, GrpcRequestData, GrpcResponseData};
use std::future::Future;
use std::pin::Pin;
use tonic::Status;
use tonic::metadata::MetadataMap;

/// Answers `GetUser`. It receives and returns the bytes of a message.
struct GetUser;

impl GrpcHandler for GetUser {
    fn call(&self, request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send + '_>> {
        Box::pin(async move {
            let GetUserRequest { id } = GetUserRequest::decode(request.payload)
                .map_err(|_| Status::invalid_argument("the message is not a GetUserRequest"))?;
            if id != 1 {
                return Err(Status::not_found("no such user"));
            }
            let user = User {
                id,
                name: "Ada".to_string(),
                email: "ada@example.com".to_string(),
                created_at: "2026-01-01T00:00:00Z".to_string(),
            };
            Ok(GrpcResponseData {
                payload: user.encode_to_vec().into(),
                metadata: MetadataMap::new(),
            })
        })
    }

    fn service_name(&self) -> &'static str {
        "userservice.UserService"
    }
}
// endregion

// region: app
use spikard::grpc::{GrpcConfig, GrpcService, RpcMode};
use spikard::{App, ServerConfig};
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let config = ServerConfig::builder().port(port).build()?;

    // The name includes the package of the `.proto` file.
    let service = GrpcService::new("userservice.UserService")?.method("GetUser", RpcMode::Unary, Arc::new(GetUser))?;

    let mut app = App::new().config(config);
    app.grpc_service(service, GrpcConfig::default())?;
    app.run().await?;
    Ok(())
}
// endregion
