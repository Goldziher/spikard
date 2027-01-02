//! The readiness checks of an `App`.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use spikard::{App, AppError, HandlerError, HealthConfig, ProblemDetails, ServerConfig};
use tower::ServiceExt;

async fn passes() -> Result<(), HandlerError> {
    Ok(())
}

async fn fails() -> Result<(), HandlerError> {
    Err(HandlerError::internal("the database does not answer"))
}

fn app() -> App {
    App::new().config(ServerConfig {
        health: Some(HealthConfig::default()),
        ..ServerConfig::default()
    })
}

#[tokio::test]
async fn the_readiness_endpoint_runs_the_checks_of_the_application() {
    let mut app = app();
    app.readiness_check("cache", passes)
        .and_then(|app| app.readiness_check("database", fails))
        .expect("two names");
    let router = app.into_router().expect("a valid application").into_router();
    let request = Request::get("/readyz").body(Body::empty()).expect("a valid request");

    let response = router.oneshot(request).await.expect("a router is infallible");

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = to_bytes(response.into_body(), usize::MAX).await.expect("a body");
    let problem: ProblemDetails = serde_json::from_slice(&body).expect("a problem");
    let failed: Vec<_> = problem.errors.iter().map(|failure| failure.loc.join(".")).collect();
    assert_eq!(failed, ["readiness.database"]);
}

#[test]
fn two_checks_cannot_have_one_name() {
    let mut app = app();
    app.readiness_check("database", passes).expect("the first check");

    let error = app
        .readiness_check("database", fails)
        .err()
        .expect("the name is in use");

    assert!(
        matches!(&error, AppError::Server(message) if message.contains("\"database\"")),
        "{error}"
    );
}
