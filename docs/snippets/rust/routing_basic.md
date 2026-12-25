```rust
use serde_json::json;
use spikard::{App, HttpResponse, RequestContext, delete, get};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(get("/health"), |_ctx: RequestContext| async {
        Ok(HttpResponse::json(json!({ "status": "ok" })))
    })?;

    app.route(delete("/users/{id:int}"), |ctx: RequestContext| async move {
        Ok(HttpResponse::json(json!({ "deleted": ctx.path_param("id") })))
    })?;

    app.run().await?;
    Ok(())
}
```
