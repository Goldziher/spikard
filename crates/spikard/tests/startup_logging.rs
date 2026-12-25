//! `App::run` reports how many routes the application registered.
//!
//! This binary installs one global subscriber, so it holds a single test.

#[path = "../../spikard-http/tests/common/log_capture.rs"]
mod log_capture;

use axum::body::Body;
use axum::http::StatusCode;
use axum::routing::get;
use log_capture::{CapturedEvent, CapturedLogs};
use spikard::{App, Method, RequestContext, RouteBuilder, ServerConfig};
use tracing::Level;

const HANDLER_ROUTES: usize = 10;

#[tokio::test]
async fn app_run_logs_one_info_event_with_the_route_count() {
    let logs = CapturedLogs::install_globally();
    let mut app = App::new().config(ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        graceful_shutdown: false,
        ..ServerConfig::default()
    });
    for index in 0..HANDLER_ROUTES {
        app.route(
            RouteBuilder::new(Method::Get, format!("/route-{index}")),
            |_ctx: RequestContext| async move {
                axum::http::Response::builder()
                    .status(StatusCode::OK)
                    .body(Body::empty())
                    .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))
            },
        )
        .expect("route registration");
    }

    app.attach_axum_router(
        axum::Router::new()
            .route("/attached-a", get(|| async { "a" }))
            .route("/attached-b", get(|| async { "b" })),
    );

    let server = tokio::spawn(app.run());
    let started = logs.wait_for(|event| event.has_message("server started")).await;
    server.abort();

    // The attached router holds two routes and counts as one.
    assert_eq!(started.field("route_count"), Some("11"));
    let events = logs.events();
    let info: Vec<&CapturedEvent> = events.iter().filter(|event| event.level == Level::INFO).collect();
    assert_eq!(info.len(), 1, "expected only the startup event at info: {info:?}");
}
