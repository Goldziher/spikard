//! A route that returns JSON.

// region: app
use serde_json::json;
use spikard::{App, HttpResponse, RequestContext, get};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(get("/hello/{name}"), |ctx: RequestContext| async move {
        let name = ctx.path_param("name").unwrap_or("World");
        Ok(HttpResponse::json(json!({ "message": format!("Hello, {name}!") })))
    })?;

    app.run().await?;
    Ok(())
}
// endregion
