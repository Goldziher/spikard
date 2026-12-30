//! Handlers for the Payments API of `testing_data/openapi_schemas`: every payment exists.

use axum::http::StatusCode;
use spikard::{App, AppError, HandlerError, HandlerResult, HttpResponse, RequestContext};

use super::models;
use super::routes::{Handlers, build_app};

pub struct ApiHandlers;

impl Handlers for ApiHandlers {
    async fn create_payment(&self, _context: RequestContext) -> HandlerResult {
        Ok(HttpResponse::new(StatusCode::CREATED))
    }

    async fn get_payment(&self, _context: RequestContext) -> HandlerResult {
        let payment: models::Payment = serde_json::from_value(serde_json::json!({
            "kind": "card",
            "amount": 1,
            "payer": { "name": "Ada" },
        }))
        .map_err(HandlerError::internal)?;
        HttpResponse::json_from(&payment).map_err(HandlerError::internal)
    }
}

/// The application that these handlers serve.
///
/// # Errors
///
/// Fails when a route cannot be registered.
pub fn app() -> Result<App, AppError> {
    build_app(ApiHandlers)
}
