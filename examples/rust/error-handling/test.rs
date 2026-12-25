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
    assert_eq!(
        reply.header("content-type"),
        Some("application/problem+json; charset=utf-8")
    );
    let problem = reply.json()?;
    assert_eq!(problem["type"], "https://goldziher.github.io/spikard/errors/not-found");
    assert_eq!(problem["title"], "Resource Not Found");
    assert_eq!(problem["status"], 404);
    assert_eq!(problem["detail"], "There is no such order");
    Ok(())
}

#[test]
fn cancelling_a_shipped_order_is_a_conflict() -> TestResult {
    let server = start()?;

    let conflict = server.delete("/orders/2")?;
    assert_eq!(conflict.status, 409);
    let problem = conflict.json()?;
    assert_eq!(problem["type"], "https://example.com/problems/order-shipped");
    assert_eq!(problem["title"], "Order Already Shipped");
    assert_eq!(problem["status"], 409);
    assert_eq!(problem["detail"], "A shipped order cannot be cancelled");
    assert_eq!(problem["code"], "order_shipped");
    assert_eq!(problem["order_id"], "2");

    let cancelled = server.delete("/orders/1")?;
    assert_eq!(cancelled.status, 200);
    assert_eq!(cancelled.json()?, json!({ "status": "cancelled" }));
    Ok(())
}
