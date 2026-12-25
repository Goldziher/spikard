//! Failures answered as RFC 9457 problem details.

// region: app
use axum::http::StatusCode;
use serde_json::json;
use spikard::{App, HandlerError, HttpResponse, ProblemDetails, RequestContext, ServerConfig, delete, get};

struct Order {
    id: &'static str,
    status: &'static str,
}

const ORDERS: [Order; 2] = [
    Order {
        id: "1",
        status: "open",
    },
    Order {
        id: "2",
        status: "shipped",
    },
];

fn find_order(ctx: &RequestContext) -> Option<&'static Order> {
    let id = ctx.path_param("id")?;
    ORDERS.iter().find(|order| order.id == id)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let mut app = App::new().config(ServerConfig::builder().port(port).build()?);

    app.route(get("/orders/{id}"), |ctx: RequestContext| async move {
        let Some(order) = find_order(&ctx) else {
            return Err(HandlerError::from(ProblemDetails::not_found("There is no such order")));
        };
        Ok(HttpResponse::json(json!({ "status": order.status })))
    })?;

    app.route(delete("/orders/{id}"), |ctx: RequestContext| async move {
        let Some(order) = find_order(&ctx) else {
            return Err(HandlerError::from(ProblemDetails::not_found("There is no such order")));
        };
        if order.status == "shipped" {
            let problem = ProblemDetails::new(
                "https://example.com/problems/order-shipped",
                "Order Already Shipped",
                StatusCode::CONFLICT,
            )
            .with_detail("A shipped order cannot be cancelled")
            .with_extension("code", json!("order_shipped"))
            .with_extension("order_id", json!(order.id));
            return Err(HandlerError::from(problem));
        }
        Ok(HttpResponse::json(json!({ "status": "cancelled" })))
    })?;

    app.run().await?;
    Ok(())
}
// endregion
