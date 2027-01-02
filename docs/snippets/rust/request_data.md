```rust
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use spikard::{App, HttpResponse, RequestContext, post};

#[derive(Deserialize, JsonSchema)]
struct Order {
    item: String,
    quantity: u32,
}

spikard::impl_schema!(Order);

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(
        post("/orders/{order_id:int}").request_body::<Order>(),
        |ctx: RequestContext| async move {
            let order: Order = ctx.json()?;
            Ok(HttpResponse::json(json!({
                "id": ctx.path_param("order_id"),
                "item": order.item,
                "quantity": order.quantity,
                "client": ctx.header("user-agent"),
            })))
        },
    )?;

    app.run().await?;
    Ok(())
}
```
