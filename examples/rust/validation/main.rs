//! A request body checked against the schema of a Rust type.

// region: app
use axum::http::StatusCode;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spikard::{App, HandlerError, HttpResponse, RequestContext, post};

#[derive(Deserialize, JsonSchema, Serialize)]
struct Order {
    #[schemars(length(min = 2))]
    item: String,
    #[schemars(range(min = 1, max = 100))]
    quantity: u32,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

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
