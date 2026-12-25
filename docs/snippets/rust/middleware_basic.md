```rust
use axum::response::{IntoResponse, Json};
use serde_json::json;
use spikard::{App, RateLimitConfig, RequestContext, get};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    let rate_limit = RateLimitConfig { per_second: 10, burst: 20, ip_based: true };

    app.route(
        get("/reports").request_id(true).request_timeout(5).rate_limit(rate_limit),
        |_ctx: RequestContext| async { Ok(Json(json!({ "status": "ok" })).into_response()) },
    )?;

    app.run().await?;
    Ok(())
}
```
