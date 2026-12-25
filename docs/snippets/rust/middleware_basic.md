```rust
use serde_json::json;
use spikard::{App, HttpResponse, RateLimitConfig, RequestContext, get};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    let rate_limit = RateLimitConfig::per_second(10).with_burst(20);

    app.route(
        get("/reports").request_id(true).request_timeout(5).rate_limit(rate_limit),
        |_ctx: RequestContext| async { Ok(HttpResponse::json(json!({ "status": "ok" }))) },
    )?;

    app.run().await?;
    Ok(())
}
```
