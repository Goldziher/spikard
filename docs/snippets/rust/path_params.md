```rust
use serde_json::json;
use spikard::{App, HttpResponse, RequestContext, get};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(get("/orders/{order_id:int}"), |ctx: RequestContext| async move {
        let id: Option<i64> = ctx.path_param("order_id").and_then(|id| id.parse().ok());
        let details = ctx.query_value().get("details").cloned();
        Ok(HttpResponse::json(json!({ "id": id, "details": details })))
    })?;

    app.run().await?;
    Ok(())
}
```
