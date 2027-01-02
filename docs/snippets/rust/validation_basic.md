```rust
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use spikard::{App, HandlerError, HttpResponse, RequestContext, post};

#[derive(Deserialize, JsonSchema, Serialize)]
struct Payment {
    id: String,
    amount: f64,
}

spikard::impl_schema!(Payment);

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(
        post("/payments").request_body::<Payment>().response_body::<Payment>(),
        |ctx: RequestContext| async move {
            // An invalid body gets a 422 response and never reaches this handler.
            let payment: Payment = ctx.json()?;
            HttpResponse::json_from(&payment).map_err(HandlerError::internal)
        },
    )?;

    app.run().await?;
    Ok(())
}
```
