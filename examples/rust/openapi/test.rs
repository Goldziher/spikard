use crate::support::{Server, TestResult};
use serde_json::json;

// Compiled here for the tests that the generator wrote, in `api/tests.rs`.
#[allow(
    unused,
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    reason = "the lints of this workspace are not those of the generator"
)]
#[rustfmt::skip]
mod api;

fn start() -> TestResult<Server> {
    Server::start(env!("CARGO_BIN_EXE_openapi"), &[])
}

#[test]
fn a_valid_order_reaches_the_handler() -> TestResult {
    let reply = start()?.post("/orders", &json!({ "item": "tea", "quantity": 2 }).to_string())?;

    assert_eq!(reply.status, 201);
    assert_eq!(reply.json()?, json!({ "item": "tea", "total": 6 }));
    Ok(())
}

#[test]
fn a_limit_of_the_document_is_checked() -> TestResult {
    let reply = start()?.post("/orders", &json!({ "item": "tea", "quantity": 0 }).to_string())?;

    assert_eq!(reply.status, 422);
    let problem = reply.json()?;
    assert_eq!(problem["title"], "Request Validation Failed");
    let errors = problem["errors"].as_array().ok_or("errors is not an array")?;
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["loc"], json!(["body", "quantity"]));
    assert_eq!(errors[0]["msg"], "Input should be greater than or equal to 1");
    Ok(())
}

#[test]
fn malformed_json_is_a_bad_request() -> TestResult {
    let reply = start()?.post("/orders", "{\"item\":")?;

    assert_eq!(reply.status, 400);
    assert_eq!(reply.json()?["detail"], "Invalid JSON in request body");
    Ok(())
}
