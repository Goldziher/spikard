```rust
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
```
