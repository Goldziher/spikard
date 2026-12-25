// region: app
use axum::response::{IntoResponse, Json};
use serde_json::{Value, json};
use spikard::{App, AppError, RequestContext, post};

/// Build the application, so that `main` serves the same routes the tests call.
pub fn build_app() -> Result<App, AppError> {
    let mut app = App::new();

    app.route(
        post("/sum").request_schema_json(json!({
            "type": "object",
            "properties": { "numbers": { "type": "array", "items": { "type": "integer" } } },
            "required": ["numbers"],
        })),
        |ctx: RequestContext| async move {
            let numbers = ctx.body_value()["numbers"].as_array().cloned().unwrap_or_default();
            let sum: i64 = numbers.iter().filter_map(Value::as_i64).sum();
            Ok(Json(json!({ "sum": sum })).into_response())
        },
    )?;

    Ok(app)
}
// endregion
