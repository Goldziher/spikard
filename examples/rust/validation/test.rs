use crate::support::{Server, TestResult};
use serde_json::{Value, json};

fn start() -> TestResult<Server> {
    Server::start(env!("CARGO_BIN_EXE_validation"), &[])
}

#[test]
fn a_valid_order_is_created() -> TestResult {
    let reply = start()?.post("/orders", &json!({ "item": "tea", "quantity": 2 }).to_string())?;

    assert_eq!(reply.status, 201);
    assert_eq!(reply.json()?, json!({ "item": "tea", "quantity": 2 }));
    Ok(())
}

#[test]
fn every_invalid_field_is_reported() -> TestResult {
    let reply = start()?.post("/orders", &json!({ "item": "", "quantity": 0 }).to_string())?;

    assert_eq!(reply.status, 422);
    let problem = reply.json()?;
    assert_eq!(problem["title"], "Request Validation Failed");
    assert_eq!(problem["detail"], "2 validation errors in request");
    let mut messages: Vec<(&Value, &Value)> = problem["errors"]
        .as_array()
        .ok_or("errors is not an array")?
        .iter()
        .map(|error| (&error["loc"][1], &error["msg"]))
        .collect();
    messages.sort_by_key(|(field, _)| field.to_string());
    assert_eq!(
        messages,
        [
            (&json!("item"), &json!("String should have at least 2 characters")),
            (&json!("quantity"), &json!("Input should be greater than or equal to 1")),
        ]
    );
    Ok(())
}

#[test]
fn malformed_json_is_a_bad_request() -> TestResult {
    let reply = start()?.post("/orders", "{\"item\":")?;

    assert_eq!(reply.status, 400);
    assert_eq!(reply.json()?["detail"], "Invalid JSON in request body");
    Ok(())
}
