```rust
use axum::http::header::LOCATION;
use axum::http::{HeaderValue, StatusCode};
use serde_json::json;
use spikard::{App, HttpResponse, RequestContext, get, post};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(get("/health"), |_ctx: RequestContext| async {
        Ok(HttpResponse::json(json!({ "status": "ok" })))
    })?;

    app.route(post("/jobs"), |_ctx: RequestContext| async {
        Ok(HttpResponse::json(json!({ "id": 1 }))
            .with_status(StatusCode::ACCEPTED)
            .with_header(LOCATION, HeaderValue::from_static("/jobs/1")))
    })?;

    app.run().await?;
    Ok(())
}
```
