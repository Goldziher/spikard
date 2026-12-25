//! What a client receives when a handler of a language binding fails.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use serde_json::Value;
use spikard::{App, RequestContext, get, handler_result_from_response};
use tower::util::ServiceExt;

const MAX_BODY: usize = 64 * 1024;

#[tokio::test]
async fn a_failed_binding_handler_answers_a_fixed_problem() {
    let mut app = App::new();
    app.route(get("/fail"), |_ctx: RequestContext| async move {
        handler_result_from_response(Err("ValueError: refused by the handler".into()))
    })
    .expect("route");
    let request = Request::get("/fail").body(Body::empty()).expect("request");

    let response = app
        .into_router()
        .expect("router")
        .oneshot(request)
        .await
        .expect("the router answers every request");

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    let bytes = to_bytes(response.into_body(), MAX_BODY).await.expect("body");
    let body = String::from_utf8(bytes.to_vec()).expect("UTF-8 body");
    let problem: Value = serde_json::from_str(&body).expect("a problem document");
    assert_eq!(problem["title"], "Internal Server Error");
    assert_eq!(problem["status"], 500);
    assert_eq!(problem["detail"], "The request handler failed");
    assert!(!body.contains("refused"), "{body}");
}
