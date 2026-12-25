use crate::support::{Server, TestResult};
use serde_json::json;

fn start() -> TestResult<Server> {
    Server::start(env!("CARGO_BIN_EXE_error-handling"), &[])
}

#[test]
fn a_known_order_is_returned() -> TestResult {
    let reply = start()?.get("/orders/1", &[])?;

    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()?, json!({ "status": "open" }));
    Ok(())
}

#[test]
fn an_unknown_order_is_a_not_found_problem() -> TestResult {
    let reply = start()?.get("/orders/9", &[])?;

    assert_eq!(reply.status, 404);
    assert_eq!(reply.header("content-type"), Some("application/problem+json"));
    assert_eq!(
        reply.json()?,
        json!({
            "type": "https://goldziher.github.io/spikard/errors/not-found",
            "title": "Resource Not Found",
            "status": 404,
            "detail": "There is no such order",
        })
    );
    Ok(())
}

#[test]
fn cancelling_a_shipped_order_is_a_conflict() -> TestResult {
    let server = start()?;

    let conflict = server.delete("/orders/2")?;
    assert_eq!(conflict.status, 409);
    assert_eq!(
        conflict.json()?,
        json!({
            "type": "https://example.com/problems/order-shipped",
            "title": "Order Already Shipped",
            "status": 409,
            "detail": "A shipped order cannot be cancelled",
            "order_id": "2",
        })
    );

    let cancelled = server.delete("/orders/1")?;
    assert_eq!(cancelled.status, 200);
    assert_eq!(cancelled.json()?, json!({ "status": "cancelled" }));
    Ok(())
}
