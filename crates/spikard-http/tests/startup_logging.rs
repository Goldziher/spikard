//! An application installs its own subscriber, starts a server and receives the server's events.
//!
//! This binary installs one global subscriber, so it holds a single test.

#[path = "common/log_capture.rs"]
mod log_capture;

use axum::http::StatusCode;
use log_capture::{CapturedEvent, CapturedLogs};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    Handler, HandlerResult, HttpResponse, Method, RequestData, Route, RouteMetadata, Server, ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tracing::Level;

const ROUTE_COUNT: usize = 10;

struct OkHandler;

impl Handler for OkHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Ok(HttpResponse::new(StatusCode::OK)) })
    }
}

fn routes() -> Vec<(Route, Arc<dyn Handler>)> {
    (0..ROUTE_COUNT)
        .map(|index| {
            let route = Route {
                method: Method::Get,
                path: format!("/route-{index}"),
                handler_name: format!("route_{index}"),
                ..Route::default()
            };
            (route, Arc::new(OkHandler) as Arc<dyn Handler>)
        })
        .collect()
}

#[tokio::test]
async fn ten_routes_log_one_info_event_to_the_application_subscriber() {
    let logs = CapturedLogs::install_globally();
    // Port 0 lets the system choose; the event must report the port that was bound.
    let config = ServerConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        ..ServerConfig::default()
    };
    let mut builder = RouterBuilder::new(config);
    for (route, handler) in routes() {
        let metadata = RouteMetadata {
            method: route.method.to_string(),
            path: route.path.clone(),
            handler_name: route.handler_name.clone(),
            ..RouteMetadata::default()
        };
        builder.route(route, metadata, handler).expect("a valid route");
    }

    let server = Server::start(builder.build().expect("router")).await.expect("server");
    let started = logs.wait_for(|event| event.has_message("server started")).await;

    assert_eq!(started.level, Level::INFO);
    assert_eq!(started.field("server.address"), Some("127.0.0.1"));
    assert_eq!(started.field("route_count"), Some("10"));
    let port: u16 = started
        .field("server.port")
        .and_then(|port| port.parse().ok())
        .expect("server.port is a port number");
    assert_eq!(server.local_addr().port(), port);
    tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("the reported port accepts connections");
    server.shutdown().await.expect("the server stops");

    let events = logs.events();
    let info: Vec<&CapturedEvent> = events.iter().filter(|event| event.level == Level::INFO).collect();
    assert_eq!(info.len(), 1, "expected only the startup event at info: {info:?}");

    let registered: Vec<&CapturedEvent> = events
        .iter()
        .filter(|event| event.has_message("Registered route"))
        .collect();
    assert_eq!(registered.len(), ROUTE_COUNT);
    assert!(
        registered
            .iter()
            .all(|event| event.level == Level::DEBUG && event.field("method") == Some("GET"))
    );
    assert!(registered.iter().any(|event| event.field("route") == Some("/route-9")));
}
