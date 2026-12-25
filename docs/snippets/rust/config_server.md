```rust
use std::time::Duration;

use serde_json::json;
use spikard::{App, HttpResponse, RequestContext, ServerConfig, get};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = ServerConfig::builder()
        .host("0.0.0.0")
        .port(8080)
        .response_headers_timeout(Duration::from_secs(60))
        .max_body_size(Some(5 * 1024 * 1024))
        .build()?;

    let mut app = App::new().config(config);

    app.route(get("/health"), |_ctx: RequestContext| async {
        Ok(HttpResponse::json(json!({ "status": "ok" })))
    })?;

    app.run().await?;
    Ok(())
}
```
