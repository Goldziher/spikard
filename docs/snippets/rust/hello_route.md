```rust
use axum::response::{IntoResponse, Json};
use serde::Serialize;
use spikard::{App, RequestContext, get};

#[derive(Serialize)]
struct User {
    id: i64,
    name: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(get("/users/{id:int}"), |ctx: RequestContext| async move {
        let id = ctx.path_param("id").and_then(|id| id.parse().ok()).unwrap_or_default();
        Ok(Json(User { id, name: "Alice".into() }).into_response())
    })?;

    app.run().await?; // listens on 127.0.0.1:8000
    Ok(())
}
```
