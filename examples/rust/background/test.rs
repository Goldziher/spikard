#[path = "app.rs"]
mod app;

use crate::support::{Server, TestResult};

// region: test
use app::build_app;
use spikard::testing::TestServer;
use spikard::{Body, Request};
use tokio::sync::mpsc;
use tokio::time::{Duration, timeout};

#[tokio::test]
async fn the_task_finishes_after_the_response() -> Result<(), Box<dyn std::error::Error>> {
    let (done, mut finished) = mpsc::channel(1);
    let server = TestServer::from_app(build_app(done)?)?;
    let request = Request::post("/reports")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"id":7}"#))?;

    let response = server.call(request).await?;

    assert_eq!(response.status, 202);
    // Wait for the task with a limit, so that a task that never finishes fails the test.
    assert_eq!(timeout(Duration::from_secs(5), finished.recv()).await?, Some(7));
    Ok(())
}
// endregion

#[test]
fn accepts_a_report_over_a_socket() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_background"), &[])?;
    let reply = server.post("/reports", r#"{"id":3}"#)?;

    assert_eq!(reply.status, 202);
    assert_eq!(reply.json()?, serde_json::json!({ "queued": 3 }));
    Ok(())
}
