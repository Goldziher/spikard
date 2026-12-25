//! One hook that can answer before the handler, and one that changes the response.

// region: app
use axum::http::HeaderValue;
use serde_json::json;
use spikard::{
    App, HookOutcome, HttpResponse, ProblemDetails, RequestContext, ServerConfig, get, request_hook, response_hook,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let mut app = App::new().config(ServerConfig::builder().port(port).build()?);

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

    // The hooks run on every route.
    app.route(get("/projects"), |_ctx: RequestContext| async {
        Ok(HttpResponse::json(json!({ "projects": ["apollo"] })))
    })?;
    app.route(get("/health"), |_ctx: RequestContext| async {
        Ok(HttpResponse::json(json!({ "status": "ok" })))
    })?;

    app.run().await?;
    Ok(())
}
// endregion
