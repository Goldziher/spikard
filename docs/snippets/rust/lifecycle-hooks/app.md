```rust
use axum::http::HeaderValue;
use serde_json::json;
use spikard::{
    App, HookOutcome, HttpResponse, LifecycleHookRef, LifecycleHooksConfig, ProblemDetails, RequestContext, get,
    request_hook, response_hook,
};

fn hook(name: &str) -> LifecycleHookRef {
    LifecycleHookRef {
        name: name.to_string(),
        handler: name.to_string(),
        ..LifecycleHookRef::default()
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();

    app.on_request(request_hook("require-tenant", |request| async move {
        if request.headers().contains_key("x-tenant") {
            return Ok(HookOutcome::Continue(request));
        }
        Err(ProblemDetails::bad_request("The x-tenant header is required").into())
    }));

    app.on_response(response_hook("add-region", |mut response| async move {
        response
            .headers_mut()
            .insert("x-region", HeaderValue::from_static("eu-north"));
        Ok(response)
    }));

    // A hook runs only on the routes that name it.
    let hooks = LifecycleHooksConfig {
        on_request: vec![hook("require-tenant")],
        on_response: vec![hook("add-region")],
        ..LifecycleHooksConfig::default()
    };

    app.route(get("/projects").lifecycle_hooks(hooks), |_ctx: RequestContext| async {
        Ok(HttpResponse::json(json!({ "projects": ["apollo"] })))
    })?;
    app.route(get("/health"), |_ctx: RequestContext| async {
        Ok(HttpResponse::json(json!({ "status": "ok" })))
    })?;

    app.run().await?;
    Ok(())
}
```
