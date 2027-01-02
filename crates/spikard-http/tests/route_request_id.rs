//! Per-route request-id: `Route.request_id` lets a route opt into `x-request-id`
//! generation/propagation even when `ServerConfig.enable_request_id` (the server-global default)
//! is off. `ServerConfig::default()` has `enable_request_id: false`, so any `x-request-id` header
//! observed in these tests can only have come from the per-route layer.
//!
//! The last tests cover the validation of an ID that a client sends, per route and server-wide.

#[path = "common/problems.rs"]
mod problems;

use axum::http::{HeaderValue, StatusCode};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{Handler, HandlerResult, HttpResponse, RequestData, RequestIdConfig, Route, ServerConfig};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

struct OkHandler;

impl Handler for OkHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(HttpResponse::text("ok")) })
    }
}

fn request_id_route() -> Route {
    Route {
        method: "GET".parse().unwrap(),
        path: "/with-id".to_string(),
        handler_name: "ok".to_string(),
        request_id: Some(RequestIdConfig { enabled: true }),
        ..Default::default()
    }
}

fn plain_route() -> Route {
    Route {
        method: "GET".parse().unwrap(),
        path: "/without-id".to_string(),
        handler_name: "ok".to_string(),
        ..Default::default()
    }
}

fn build_router() -> axum::Router {
    let config = ServerConfig {
        enable_request_id: false,
        ..ServerConfig::default()
    };
    build_router_with_handlers_and_config(
        vec![
            (request_id_route(), Arc::new(OkHandler) as Arc<dyn Handler>),
            (plain_route(), Arc::new(OkHandler) as Arc<dyn Handler>),
        ],
        config,
        Vec::new(),
    )
    .expect("router")
}

#[tokio::test]
async fn route_with_request_id_enabled_gets_header_despite_disabled_server_global() {
    let server = problems::server(build_router());

    let response = server.get("/with-id").await;

    assert_eq!(response.status_code(), StatusCode::OK);
    assert!(
        response.contains_header("x-request-id"),
        "route-level `request_id: {{enabled: true}}` should generate x-request-id even though \
         the server-global default is off"
    );
    assert!(!response.header("x-request-id").to_str().unwrap().is_empty());
}

#[tokio::test]
async fn route_without_request_id_config_gets_no_header() {
    let server = problems::server(build_router());

    let response = server.get("/without-id").await;

    assert_eq!(response.status_code(), StatusCode::OK);
    assert!(
        !response.contains_header("x-request-id"),
        "a route with no `request_id` config, and a disabled server-global default, must not \
         carry x-request-id — otherwise this would just be global behavior wearing a per-route hat"
    );
}

/// Echoes the `x-request-id` values that reach the handler, so a test sees what a log line would get.
struct EchoRequestIdHandler;

impl Handler for EchoRequestIdHandler {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        let seen: Vec<String> = request_data
            .headers()
            .get_all("x-request-id")
            .iter()
            .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
            .collect();
        Box::pin(async move { Ok(HttpResponse::text(seen.join("|"))) })
    }
}

/// One router that enables request IDs on the route, and one that enables them for the server.
fn echo_routers() -> [axum::Router; 2] {
    [(true, false), (false, true)].map(|(on_route, on_server)| {
        let route = Route {
            request_id: on_route.then_some(RequestIdConfig { enabled: true }),
            ..request_id_route()
        };
        let config = ServerConfig {
            enable_request_id: on_server,
            ..ServerConfig::default()
        };
        build_router_with_handlers_and_config(
            vec![(route, Arc::new(EchoRequestIdHandler) as Arc<dyn Handler>)],
            config,
            Vec::new(),
        )
        .expect("router")
    })
}

/// Send `ids` as `x-request-id` headers; return the ID in the response and the one the handler saw.
async fn exchange(router: axum::Router, ids: &[&[u8]]) -> (String, String) {
    let mut request = axum::http::Request::get("/with-id")
        .body(axum::body::Body::empty())
        .expect("request");
    for id in ids {
        request
            .headers_mut()
            .append("x-request-id", HeaderValue::from_bytes(id).expect("header value"));
    }

    let response = router.oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let returned: Vec<_> = response.headers().get_all("x-request-id").iter().collect();
    assert_eq!(returned.len(), 1, "one request ID per response");
    let returned = returned[0].to_str().expect("ASCII request ID").to_string();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (returned, String::from_utf8(body.to_vec()).expect("UTF-8 body"))
}

#[tokio::test]
async fn valid_inbound_request_id_is_preserved() {
    let longest = [b'a'; 128];
    let ids: [&[u8]; 3] = [b"trace-123", b"A.b_C-9", &longest];
    for router in echo_routers() {
        for id in ids {
            let expected = std::str::from_utf8(id).expect("ASCII");
            let (returned, seen) = exchange(router.clone(), &[id]).await;
            assert_eq!(returned, expected);
            assert_eq!(seen, expected);
        }
    }
}

#[tokio::test]
async fn invalid_inbound_request_id_is_replaced() {
    let too_long = [b'a'; 129];
    // A tab is the only control character that a `HeaderValue` can hold; hyper answers a request
    // with another one before the router sees it.
    let requests: [&[&[u8]]; 7] = [
        &[b""],
        &[b"trace 123"],
        &[b"trace\t123"],
        &[b"trace;forged=1"],
        &[b"caf\xc3\xa9"],
        &[&too_long],
        &[b"trace-1", b"trace-2"],
    ];
    for router in echo_routers() {
        for ids in requests {
            let (returned, seen) = exchange(router.clone(), ids).await;
            assert!(
                Uuid::parse_str(&returned).is_ok(),
                "{ids:?} was not replaced: {returned}"
            );
            assert_eq!(seen, returned, "the handler sees the ID that the client gets");
        }
    }
}

#[tokio::test]
async fn server_wide_request_ids_cover_static_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("hello.txt"), "hello").expect("write file");
    let config = ServerConfig {
        enable_request_id: true,
        static_files: vec![
            serde_json::from_value(serde_json::json!({
                "directory": dir.path(),
                "route_prefix": "/static"
            }))
            .expect("static files configuration"),
        ],
        ..ServerConfig::default()
    };
    let router = build_router_with_handlers_and_config(Vec::new(), config, Vec::new()).expect("router");
    let server = axum_test::TestServer::new(router);

    let response = server.get("/static/hello.txt").await;

    assert_eq!(response.status_code(), StatusCode::OK);
    let id = response.header("x-request-id");
    assert!(Uuid::parse_str(id.to_str().expect("ASCII request ID")).is_ok());
}
