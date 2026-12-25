```rust
use axum::response::{IntoResponse, Json};
use serde_json::json;
use spikard::{App, RequestContext, ServerConfig, get};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = ServerConfig::builder()
        .host("0.0.0.0")
        .port(8080)
        .request_timeout(Some(60))
        .max_body_size(Some(5 * 1024 * 1024))
        .build()?;

    let mut app = App::new().config(config);

    app.route(get("/health"), |_ctx: RequestContext| async {
        Ok(Json(json!({ "status": "ok" })).into_response())
    })?;

    app.run().await?;
    Ok(())
}
```
