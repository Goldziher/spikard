//! A shared value and a per-request value, injected by key.

// region: app
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json};
use serde_json::json;
use spikard::{App, RequestContext, ServerConfig, get};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

fn dependency<T: Send + Sync + 'static>(ctx: &RequestContext, key: &str) -> Result<Arc<T>, (StatusCode, String)> {
    ctx.dependencies()
        .and_then(|dependencies| dependencies.get(key))
        .ok_or_else(|| (StatusCode::INTERNAL_SERVER_ERROR, "missing dependency".to_string()))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let visits = Arc::new(AtomicU64::new(0));

    let config = ServerConfig::builder()
        .provide_value("shop", "Corner Shop".to_string())
        .provide_factory("visit", move |_resolved| {
            let visits = Arc::clone(&visits);
            async move { Ok(visits.fetch_add(1, Ordering::Relaxed) + 1) }
        })
        .build()?;

    let mut app = App::new().config(config);

    // A route receives only the dependencies it names.
    app.route(
        get("/").handler_dependencies(vec!["shop".to_string(), "visit".to_string()]),
        |ctx: RequestContext| async move {
            let shop: Arc<String> = dependency(&ctx, "shop")?;
            let visit: Arc<u64> = dependency(&ctx, "visit")?;
            Ok(Json(json!({ "shop": *shop, "visit": *visit })).into_response())
        },
    )?;

    app.run().await?;
    Ok(())
}
// endregion
