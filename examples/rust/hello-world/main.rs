//! A route that returns JSON.

// region: app
use serde_json::json;
use spikard::{App, HttpResponse, RequestContext, ServerConfig, get};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let mut app = App::new().config(ServerConfig::builder().port(port).build()?);

    app.route(get("/hello/{name}"), |ctx: RequestContext| async move {
        let name = ctx.path_param("name").unwrap_or("World");
        Ok(HttpResponse::json(json!({ "message": format!("Hello, {name}!") })))
    })?;

    app.run().await?;
    Ok(())
}
// endregion
