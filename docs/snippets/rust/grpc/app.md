```rust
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
```
