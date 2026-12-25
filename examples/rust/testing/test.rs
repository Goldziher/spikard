#[path = "app.rs"]
mod app;

use crate::support::{Server, TestResult};

// region: in-process
use app::build_app;
use serde_json::json;
use spikard::testing::TestServer;
use spikard::{Body, Request};

#[tokio::test]
async fn adds_the_numbers_in_process() -> TestResult {
    let server = TestServer::from_app(build_app()?)?;
    let request = Request::post("/sum")
        .header("content-type", "application/json")
        .body(Body::from(json!({ "numbers": [1, 2, 3] }).to_string()))?;

    let response = server.call(request).await?;

    assert_eq!(response.status, 200);
    assert_eq!(response.json()?, json!({ "sum": 6 }));
    Ok(())
}
// endregion

#[test]
fn adds_the_numbers_over_a_socket() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_testing"), &[])?;
    let reply = server.post("/sum", &json!({ "numbers": [4, 5] }).to_string())?;

    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()?, json!({ "sum": 9 }));
    Ok(())
}
