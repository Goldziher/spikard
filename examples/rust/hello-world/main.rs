//! A route that returns JSON.

// region: app
use axum::response::{IntoResponse, Json};
use serde_json::json;
use spikard::{App, RequestContext, get};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(get("/hello/{name}"), |ctx: RequestContext| async move {
        let name = ctx.path_param("name").unwrap_or("World");
        Ok(Json(json!({ "message": format!("Hello, {name}!") })).into_response())
    })?;

    app.run().await?;
    Ok(())
}
// endregion
