//! What a handler reads from the request context.

use axum::body::{Body, to_bytes};
use axum::http::header::CONTENT_TYPE;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use spikard::{App, HttpResponse, RequestContext, post};
use tower::util::ServiceExt;

/// Send `{"a":1}` to `app` with the declared content type.
async fn send(app: App, path: &str, content_type: Option<&str>) -> (StatusCode, Value) {
    let mut request = Request::post(path);
    if let Some(content_type) = content_type {
        request = request.header(CONTENT_TYPE, content_type);
    }
    let request = request.body(Body::from(r#"{"a":1}"#)).expect("request");

    let response = app
        .into_router()
        .expect("router")
        .into_router()
        .oneshot(request)
        .await
        .expect("response");

    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.expect("body");
    (status, serde_json::from_slice(&body).expect("JSON body"))
}

#[tokio::test]
async fn json_follows_the_declared_content_type() {
    for (content_type, expected) in [
        (Some("application/json"), StatusCode::OK),
        (None, StatusCode::OK),
        (Some("text/plain"), StatusCode::UNSUPPORTED_MEDIA_TYPE),
    ] {
        let mut app = App::new();
        app.route(post("/echo"), |ctx: RequestContext| async move {
            Ok(HttpResponse::json(ctx.json::<Value>()?))
        })
        .expect("route");

        let (status, body) = send(app, "/echo", content_type).await;

        assert_eq!(status, expected, "{content_type:?}");
        if status == StatusCode::OK {
            assert_eq!(body, json!({ "a": 1 }), "{content_type:?}");
        }
    }
}

#[tokio::test]
async fn body_value_answers_415_for_another_content_type() {
    for (content_type, expected) in [
        (Some("application/json"), StatusCode::OK),
        (Some("text/plain"), StatusCode::UNSUPPORTED_MEDIA_TYPE),
    ] {
        let mut app = App::new();
        app.route(post("/echo"), |ctx: RequestContext| async move {
            Ok(HttpResponse::json(ctx.body_value()?.clone()))
        })
        .expect("route");

        let (status, _) = send(app, "/echo", content_type).await;

        assert_eq!(status, expected, "{content_type:?}");
    }
}

#[tokio::test]
async fn a_request_without_a_token_has_no_claims() {
    let mut app = App::new();
    app.route(post("/claims"), |ctx: RequestContext| async move {
        Ok(HttpResponse::json(json!({
            "claims": ctx.claims(),
            "method": ctx.data().method().as_str(),
            "content_type": ctx.header("Content-Type"),
        })))
    })
    .expect("route");

    let (status, body) = send(app, "/claims", Some("application/json")).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "claims": null, "method": "POST", "content_type": "application/json" })
    );
}

#[tokio::test]
async fn a_handler_reads_repeated_query_values_without_a_parameter_schema() {
    let mut app = App::new();
    app.route(post("/tags"), |ctx: RequestContext| async move {
        Ok(HttpResponse::json(json!(ctx.raw_query_params())))
    })
    .expect("route");

    let (status, body) = send(app, "/tags?tag=a&tag=b", None).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "tag": ["a", "b"] }));
}
