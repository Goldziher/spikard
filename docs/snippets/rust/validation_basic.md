```rust
use axum::response::{IntoResponse, Json};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spikard::{App, RequestContext, post};

#[derive(Deserialize, JsonSchema, Serialize)]
struct Payment {
    id: String,
    amount: f64,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(
        post("/payments").request_body::<Payment>().response_body::<Payment>(),
        |ctx: RequestContext| async move {
            // An invalid body gets a 422 response and never reaches this handler.
            let payment: Payment = ctx.json()?;
            Ok(Json(payment).into_response())
        },
    )?;

    app.run().await?;
    Ok(())
}
```
