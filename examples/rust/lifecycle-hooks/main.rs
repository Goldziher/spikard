//! One hook that can answer before the handler, and one that changes the response.

// region: app
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::IntoResponse;
use serde_json::json;
use spikard::{
    App, HookResult, HttpResponse, LifecycleHookRef, LifecycleHooksConfig, ProblemDetails, RequestContext, get,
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
            return Ok(HookResult::Continue(request));
        }
        let problem = ProblemDetails::bad_request("The x-tenant header is required")
            .to_json()
            .map_err(|error| error.to_string())?;
        let headers = [(header::CONTENT_TYPE, "application/problem+json")];
        Ok(HookResult::ShortCircuit(
            (StatusCode::BAD_REQUEST, headers, problem).into_response(),
        ))
    }));

    app.on_response(response_hook("add-region", |mut response| async move {
        response
            .headers_mut()
            .insert("x-region", HeaderValue::from_static("eu-north"));
        Ok(HookResult::Continue(response))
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
// endregion
