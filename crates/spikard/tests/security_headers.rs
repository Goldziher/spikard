//! The security headers of the routes that an `App` merges into its router.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use spikard::{
    App, AppError, FrameOptions, HttpResponse, RequestContext, SecurityHeadersConfig, ServerConfig, SseEvent,
    SseEventProducer,
};
use std::future::Future;
use tower::ServiceExt;

struct OneEvent;

impl SseEventProducer for OneEvent {
    fn next_event(&self) -> impl Future<Output = Option<SseEvent>> + Send {
        async { Some(SseEvent::new(serde_json::json!({"message": "hello"}))) }
    }
}

struct Echo;

impl spikard::WebSocketHandler for Echo {
    fn handle_message(&self, message: serde_json::Value) -> impl Future<Output = Option<serde_json::Value>> + Send {
        async { Some(message) }
    }
}

fn app(security_headers: SecurityHeadersConfig) -> App {
    let mut app = App::new().config(ServerConfig {
        security_headers,
        ..ServerConfig::default()
    });
    app.route(spikard::get("/route"), |_ctx: RequestContext| async {
        Ok(HttpResponse::text("route"))
    })
    .expect("route");
    app.sse("/events", OneEvent);
    app.websocket("/ws", Echo);
    app.merge_axum_router(axum::Router::new().route("/attached", axum::routing::get(|| async { "attached" })))
}

/// Check the headers of every kind of route, and of a path that no route has.
async fn assert_headers(router: &axum::Router, expected_frame_options: &[&str]) {
    for (path, status) in [
        ("/route", Some(StatusCode::OK)),
        ("/events", Some(StatusCode::OK)),
        ("/attached", Some(StatusCode::OK)),
        // Without a connection to upgrade, only the headers of the refusal matter.
        ("/ws", None),
        ("/unknown", Some(StatusCode::NOT_FOUND)),
    ] {
        let request = Request::builder().uri(path).body(Body::empty()).expect("request");
        let response = router.clone().oneshot(request).await.expect("response");

        match status {
            Some(status) => assert_eq!(response.status(), status, "{path}"),
            None => assert_ne!(response.status(), StatusCode::NOT_FOUND, "{path}"),
        }
        for (name, expected) in [
            ("x-content-type-options", &["nosniff"][..]),
            ("x-frame-options", expected_frame_options),
        ] {
            let values: Vec<_> = response.headers().get_all(name).iter().collect();
            assert_eq!(values, expected, "{path}: {name}");
        }
    }
}

#[tokio::test]
async fn into_router_sends_nosniff_on_merged_routes() {
    let router = app(SecurityHeadersConfig::default()).into_router().expect("router");

    assert_headers(&router, &[]).await;
}

#[tokio::test]
async fn into_router_and_config_sends_configured_headers_on_merged_routes() {
    let (router, config) = app(SecurityHeadersConfig {
        frame_options: Some(FrameOptions::Deny),
        ..SecurityHeadersConfig::default()
    })
    .into_router_and_config()
    .expect("router");

    assert_eq!(config.security_headers.frame_options, Some(FrameOptions::Deny));
    assert_headers(&router, &["DENY"]).await;
}

#[test]
fn into_router_rejects_a_value_that_cannot_be_sent() {
    let error = app(SecurityHeadersConfig {
        frame_ancestors: vec!["https://example.com; script-src *".to_string()],
        ..SecurityHeadersConfig::default()
    })
    .into_router()
    .expect_err("invalid source");

    assert!(matches!(&error, AppError::Server(message) if message.contains("security_headers.frame_ancestors")));
}
