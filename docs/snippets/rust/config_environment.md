```rust
use std::env;

use axum::response::{IntoResponse, Json};
use serde_json::json;
use spikard::{App, RequestContext, ServerConfig, get};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = ServerConfig::builder()
        .host(env::var("SPIKARD_HOST").unwrap_or_else(|_| "127.0.0.1".into()))
        .port(env::var("SPIKARD_PORT").ok().and_then(|port| port.parse().ok()).unwrap_or(8000))
        .build()?;

    let mut app = App::new().config(config);

    app.route(get("/health"), |_ctx: RequestContext| async {
        Ok(Json(json!({ "status": "ok" })).into_response())
    })?;

    app.run().await?;
    Ok(())
}
```
