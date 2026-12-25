```rust
use axum::response::{IntoResponse, Json};
use serde_json::json;
use spikard::{App, RequestContext, delete, get};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(get("/health"), |_ctx: RequestContext| async {
        Ok(Json(json!({ "status": "ok" })).into_response())
    })?;

    app.route(delete("/users/{id:int}"), |ctx: RequestContext| async move {
        Ok(Json(json!({ "deleted": ctx.path_param("id") })).into_response())
    })?;

    app.run().await?;
    Ok(())
}
```
