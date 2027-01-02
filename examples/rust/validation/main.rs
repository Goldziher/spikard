//! A request body checked against the schema of a Rust type.

// region: app
use axum::http::StatusCode;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spikard::{App, HandlerError, HttpResponse, RequestContext, ServerConfig, post};

#[derive(Deserialize, JsonSchema, Serialize)]
struct Order {
    #[schemars(length(min = 2))]
    item: String,
    #[schemars(range(min = 1, max = 100))]
    quantity: u32,
}

spikard::impl_schema!(Order);

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let mut app = App::new().config(ServerConfig::builder().port(port).build()?);

    app.route(
        post("/orders").request_body::<Order>(),
        |ctx: RequestContext| async move {
            let order: Order = ctx.json()?;
            let response = HttpResponse::json_from(&order).map_err(HandlerError::internal)?;
            Ok(response.with_status(StatusCode::CREATED))
        },
    )?;

    app.run().await?;
    Ok(())
}
// endregion
