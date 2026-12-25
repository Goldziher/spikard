```rust
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json};
use serde_json::json;
use spikard::{App, RequestContext, get, post};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(get("/health"), |_ctx: RequestContext| async {
        Ok(Json(json!({ "status": "ok" })).into_response())
    })?;

    app.route(post("/jobs"), |_ctx: RequestContext| async {
        Ok((StatusCode::ACCEPTED, [("location", "/jobs/1")], Json(json!({ "id": 1 }))).into_response())
    })?;

    app.run().await?;
    Ok(())
}
```
