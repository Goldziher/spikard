//! A shared value and a per-request value, injected by key.

// region: app
use serde_json::json;
use spikard::{App, HandlerError, HttpResponse, RequestContext, ServerConfig, get};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

fn dependency<T: Send + Sync + 'static>(ctx: &RequestContext, key: &str) -> Result<Arc<T>, HandlerError> {
    ctx.dependencies()
        .and_then(|dependencies| dependencies.get(key))
        .ok_or_else(|| HandlerError::internal(format!("missing dependency: {key}")))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let visits = Arc::new(AtomicU64::new(0));

    let config = ServerConfig::builder()
        .port(port)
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
            Ok(HttpResponse::json(json!({ "shop": *shop, "visit": *visit })))
        },
    )?;

    app.run().await?;
    Ok(())
}
// endregion
