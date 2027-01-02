//! Per-route compression: `Route.compression` must add a real `CompressionLayer` to that
//! route's `MethodRouter`, not merely flow into `OpenAPI` metadata. No server-global compression
//! is configured in these tests, so any `content-encoding` header observed can only have come
//! from the per-route layer — proving it is genuinely per-route, not accidentally global.
//!
//! The tests of `quality` also configure the server, because a route replaces its setting.

#[path = "common/problems.rs"]
mod problems;

use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderValue, StatusCode};
use bytes::Bytes;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    CompressionConfig, Handler, HandlerResult, HttpResponse, RequestData, ResponseBody, Route, ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Handler returning a compressible JSON body comfortably above any reasonable `min_size`
/// threshold.
struct LargeBodyHandler;

impl Handler for LargeBodyHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let payload = format!("{{\"data\":\"{}\"}}", "x".repeat(2000));
            Ok(HttpResponse::new(StatusCode::OK)
                .with_header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
                .with_body(ResponseBody::Bytes(Bytes::from(payload))))
        })
    }
}

fn compressed_route() -> Route {
    Route {
        method: "GET".parse().unwrap(),
        path: "/compressed".to_string(),
        handler_name: "large_body".to_string(),
        compression: Some(CompressionConfig {
            gzip: true,
            brotli: true,
            min_size: 0,
            quality: 6,
        }),
        ..Default::default()
    }
}

fn plain_route() -> Route {
    Route {
        method: "GET".parse().unwrap(),
        path: "/plain".to_string(),
        handler_name: "large_body".to_string(),
        ..Default::default()
    }
}

#[tokio::test]
async fn route_with_compression_config_gets_content_encoding() {
    let config = ServerConfig::default();
    let router = build_router_with_handlers_and_config(
        vec![(compressed_route(), Arc::new(LargeBodyHandler) as Arc<dyn Handler>)],
        config,
        Vec::new(),
    )
    .expect("router");

    let server = problems::server(router);

    let response = server.get("/compressed").add_header("accept-encoding", "gzip").await;

    assert_eq!(response.status_code(), StatusCode::OK);
    assert_eq!(
        response.header("content-encoding").to_str().unwrap(),
        "gzip",
        "route-level compression should encode the response"
    );
}

#[tokio::test]
async fn route_without_compression_config_gets_no_content_encoding() {
    let config = ServerConfig::default();
    let router = build_router_with_handlers_and_config(
        vec![
            (compressed_route(), Arc::new(LargeBodyHandler) as Arc<dyn Handler>),
            (plain_route(), Arc::new(LargeBodyHandler) as Arc<dyn Handler>),
        ],
        config,
        Vec::new(),
    )
    .expect("router");

    let server = problems::server(router);

    let response = server.get("/plain").add_header("accept-encoding", "gzip").await;

    assert_eq!(response.status_code(), StatusCode::OK);
    assert!(
        !response.contains_header("content-encoding"),
        "a route with no compression config, and no server-global compression, must not be compressed"
    );
}

/// Text whose compressed size depends on the quality: words in an order that repeats only in part.
fn varied_text() -> String {
    const WORDS: [&str; 16] = [
        "amber", "basalt", "cedar", "delta", "ember", "fjord", "granite", "harbor", "island", "juniper", "kelp",
        "lagoon", "meadow", "nebula", "orchard", "prairie",
    ];
    let mut state: u32 = 1;
    let words: Vec<&str> = (0..8_000)
        .map(|_| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            WORDS[(state >> 16) as usize % WORDS.len()]
        })
        .collect();
    words.join(" ")
}

struct TextHandler;

impl Handler for TextHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            Ok(HttpResponse::new(StatusCode::OK)
                .with_header(CONTENT_TYPE, HeaderValue::from_static("text/plain"))
                .with_body(ResponseBody::Bytes(Bytes::from(varied_text()))))
        })
    }
}

fn with_quality(quality: u32) -> CompressionConfig {
    CompressionConfig {
        quality,
        ..CompressionConfig::default()
    }
}

/// The router of a server with one route, `GET /text`.
fn text_router(
    server: Option<CompressionConfig>,
    route: Option<CompressionConfig>,
) -> Result<axum::Router, spikard_http::BuildError> {
    let config = ServerConfig {
        compression: server,
        ..ServerConfig::default()
    };
    let route = Route {
        method: "GET".parse().unwrap(),
        path: "/text".to_string(),
        handler_name: "text".to_string(),
        compression: route,
        ..Default::default()
    };
    build_router_with_handlers_and_config(
        vec![(route, Arc::new(TextHandler) as Arc<dyn Handler>)],
        config,
        Vec::new(),
    )
}

async fn compressed_size(server: u32, route: Option<u32>, encoding: &str) -> usize {
    let router = text_router(Some(with_quality(server)), route.map(with_quality)).expect("router");

    let response = problems::server(router)
        .get("/text")
        .add_header("accept-encoding", encoding)
        .await;

    assert_eq!(response.status_code(), StatusCode::OK);
    assert_eq!(response.header("content-encoding").to_str().unwrap(), encoding);
    response.as_bytes().len()
}

#[tokio::test]
async fn a_higher_quality_gives_a_smaller_response() {
    for encoding in ["gzip", "br"] {
        let low = compressed_size(1, None, encoding).await;
        let high = compressed_size(9, None, encoding).await;

        assert!(high < low, "{encoding}: {high} bytes at quality 9, {low} at quality 1");
        assert!(low < varied_text().len(), "{encoding}: {low}");
    }
}

#[tokio::test]
async fn the_quality_of_a_route_replaces_the_one_of_the_server() {
    for encoding in ["gzip", "br"] {
        let own = compressed_size(1, Some(9), encoding).await;

        assert_eq!(own, compressed_size(9, None, encoding).await, "{encoding}");
        assert_ne!(own, compressed_size(1, None, encoding).await, "{encoding}");
    }
}

#[tokio::test]
async fn gzip_uses_its_highest_quality_for_one_that_only_brotli_has() {
    assert_eq!(
        compressed_size(11, None, "gzip").await,
        compressed_size(9, None, "gzip").await
    );
}

#[test]
fn a_quality_out_of_range_is_an_error_of_the_build() {
    let server = text_router(Some(with_quality(12)), None).expect_err("quality 12 on the server");
    let route = text_router(None, Some(with_quality(12))).expect_err("quality 12 on the route");

    assert_eq!(
        server.to_string(),
        "compression.quality: must be at most 11, the highest quality of brotli"
    );
    assert_eq!(
        route.to_string(),
        "routes[GET /text].compression.quality: must be at most 11, the highest quality of brotli"
    );
}
