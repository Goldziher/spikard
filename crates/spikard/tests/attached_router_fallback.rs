//! An attached Axum router with a fallback of its own does not replace the 404 problem of the server.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use axum::routing::get;
use serde_json::Value;
use spikard::App;
use tower::util::ServiceExt;

const MAX_BODY: usize = 64 * 1024;

fn attached_router() -> Router {
    Router::new()
        .route("/extra", get(|| async { "extra" }))
        .fallback(|| async { "index" })
}

async fn request(router: &Router, path: &str) -> Response<Body> {
    let request = Request::get(path).body(Body::empty()).expect("request");
    router
        .clone()
        .oneshot(request)
        .await
        .expect("the router answers every request")
}

async fn body(response: Response<Body>) -> Vec<u8> {
    to_bytes(response.into_body(), MAX_BODY).await.expect("body").to_vec()
}

async fn assert_unknown_path_is_a_problem(router: &Router) {
    assert_eq!(body(request(router, "/extra").await).await, b"extra");

    let response = request(router, "/missing").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let content_type = response.headers()[header::CONTENT_TYPE].to_str().expect("text");
    assert!(content_type.starts_with("application/problem+json"), "{content_type}");
    let problem: Value = serde_json::from_slice(&body(response).await).expect("a problem document");
    assert_eq!(problem["code"], "not_found");
}

#[tokio::test]
async fn routers_with_a_fallback_do_not_replace_the_not_found_problem() {
    let router = App::new()
        .merge_axum_router(attached_router())
        .merge_axum_router(Router::new().fallback(|| async { "another index" }))
        .into_router()
        .expect("the routers merge")
        .into_router();
    assert_unknown_path_is_a_problem(&router).await;

    let mut app = App::new();
    app.attach_axum_router(attached_router());
    let (router, _config) = app.into_router_and_config().expect("the routers merge");
    assert_unknown_path_is_a_problem(&router).await;
}

#[tokio::test]
async fn an_attached_wildcard_route_answers_an_unknown_path() {
    let router = App::new()
        .merge_axum_router(attached_router())
        .merge_axum_router(Router::new().route("/{*path}", get(|| async { "index" })))
        .into_router()
        .expect("the routers merge")
        .into_router();

    assert_eq!(body(request(&router, "/extra").await).await, b"extra");
    assert_eq!(body(request(&router, "/missing/page").await).await, b"index");
}
