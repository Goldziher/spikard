use crate::support::{Server, TestResult};
use serde_json::json;

#[test]
fn greets_the_name_in_the_path() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_hello-world"), &[])?;
    let reply = server.get("/hello/Ada", &[])?;

    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()?, json!({ "message": "Hello, Ada!" }));
    Ok(())
}

#[test]
fn an_unknown_path_is_not_found() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_hello-world"), &[])?;
    let reply = server.get("/goodbye", &[])?;

    assert_eq!(reply.status, 404);
    assert!(!reply.body.contains("Hello"), "unexpected body: {}", reply.body);
    Ok(())
}
