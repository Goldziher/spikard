```rust
use axum::response::{IntoResponse, Json};
use serde_json::json;
use spikard::{App, RequestContext, ServerConfig, get};
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = ServerConfig::builder()
        .provide_value("app_name", "orders".to_string())
        .provide_factory("db_pool", |_resolved| async { Ok("pool(localhost)".to_string()) })
        .build()?;

    let mut app = App::new().config(config);

    app.route(
        get("/stats").handler_dependencies(vec!["app_name".into(), "db_pool".into()]),
        |ctx: RequestContext| async move {
            let deps = ctx.dependencies();
            let app_name: Option<Arc<String>> = deps.as_ref().and_then(|deps| deps.get("app_name"));
            let db_pool: Option<Arc<String>> = deps.as_ref().and_then(|deps| deps.get("db_pool"));
            Ok(Json(json!({ "app": app_name.as_deref(), "db": db_pool.as_deref() })).into_response())
        },
    )?;

    app.run().await?;
    Ok(())
}
```
