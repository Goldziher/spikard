```rust
use axum::response::{IntoResponse, Json};
use serde_json::json;
use spikard::testing::test_client_from_app;
use spikard::{App, RequestContext, get};

#[tokio::test]
async fn hello_returns_a_message() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();
    app.route(get("/hello"), |_ctx: RequestContext| async {
        Ok(Json(json!({ "message": "Hello, World!" })).into_response())
    })?;

    let client = test_client_from_app(app)?;
    let response = client.get("/hello", None, None).await?;

    assert_eq!(response.status, 200);
    assert_eq!(response.json()?, json!({ "message": "Hello, World!" }));
    Ok(())
}
```
