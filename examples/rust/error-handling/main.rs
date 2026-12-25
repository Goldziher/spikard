//! Failures answered as RFC 9457 problem details.

// region: app
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Json, Response};
use serde_json::json;
use spikard::{App, ProblemDetails, RequestContext, delete, get};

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

fn problem_response(problem: &ProblemDetails) -> Response {
    let headers = [(header::CONTENT_TYPE, "application/problem+json")];
    (problem.status_code(), headers, Json(problem)).into_response()
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.route(get("/orders/{id}"), |ctx: RequestContext| async move {
        let Some(order) = find_order(&ctx) else {
            return Ok(problem_response(&ProblemDetails::not_found("There is no such order")));
        };
        Ok(Json(json!({ "status": order.status })).into_response())
    })?;

    app.route(delete("/orders/{id}"), |ctx: RequestContext| async move {
        let Some(order) = find_order(&ctx) else {
            return Ok(problem_response(&ProblemDetails::not_found("There is no such order")));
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
            return Ok(problem_response(&problem));
        }
        Ok(Json(json!({ "status": "cancelled" })).into_response())
    })?;

    app.run().await?;
    Ok(())
}
// endregion
