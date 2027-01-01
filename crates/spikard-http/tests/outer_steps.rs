//! The steps around a route: a preflight, the compression that a route turns off, and a compressed request body.

#[path = "common/problems.rs"]
mod problems;

use axum::Router;
use axum::body::Body;
use axum::http::header::{
    ACCEPT_ENCODING, ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_REQUEST_METHOD, CONTENT_ENCODING, CONTENT_TYPE, ORIGIN,
};
use axum::http::{Request, StatusCode};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    ApiKeyConfig, CompressionConfig, CorsConfig, Handler, HandlerResult, HttpResponse, JwtConfig, Method, RequestData,
    Route, RouteMetadata, ServerConfig,
};
use std::future::Future;
use std::io::Write;
use std::pin::Pin;
use std::sync::Arc;
use tower::ServiceExt;

const TEXT_SIZE: usize = 4096;

/// Answers with a text that is worth compressing.
struct TextHandler;

impl Handler for TextHandler {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(HttpResponse::text("x".repeat(TEXT_SIZE))) })
    }
}

fn router(config: ServerConfig, routes: Vec<Route>) -> Router {
    let mut builder = RouterBuilder::new(config);
    for route in routes {
        let metadata = RouteMetadata {
            method: route.method.to_string(),
            path: route.path.clone(),
            handler_name: route.handler_name.clone(),
            ..RouteMetadata::default()
        };
        builder
            .route(route, metadata, Arc::new(TextHandler))
            .expect("valid route");
    }
    problems::checked(builder.build().expect("valid routes").into_router())
}

fn route(method: Method, path: &str) -> Route {
    Route {
        method,
        path: path.to_string(),
        handler_name: "text".to_string(),
        ..Route::default()
    }
}

#[tokio::test]
async fn cors_is_outside_the_authentication_of_the_server() {
    const APP: &str = "https://app.example.com";

    let api_key = ServerConfig {
        api_key_auth: Some(ApiKeyConfig::from_keys(["k1"])),
        ..ServerConfig::default()
    };
    let jwt = ServerConfig {
        jwt_auth: Some(JwtConfig::from_secret("a-test-secret-that-has-32-bytes!")),
        ..ServerConfig::default()
    };
    for (scheme, config) in [("api key", api_key), ("jwt", jwt)] {
        let cors = CorsConfig {
            allowed_origins: vec![APP.to_string()],
            allowed_methods: vec!["GET".to_string()],
            ..CorsConfig::default()
        };
        let items = Route {
            cors: Some(cors),
            ..route(Method::Get, "/items")
        };
        let router = router(config, vec![items]);
        let preflight = Request::options("/items")
            .header(ORIGIN, APP)
            .header(ACCESS_CONTROL_REQUEST_METHOD, "GET")
            .body(Body::empty())
            .expect("request");
        let without_credentials = Request::get("/items")
            .header(ORIGIN, APP)
            .body(Body::empty())
            .expect("request");

        let answered = router.clone().oneshot(preflight).await.expect("response");
        let refused = router.oneshot(without_credentials).await.expect("response");

        assert_eq!(answered.status(), StatusCode::NO_CONTENT, "{scheme}");
        assert_eq!(answered.headers()[ACCESS_CONTROL_ALLOW_ORIGIN], APP, "{scheme}");
        assert_eq!(refused.status(), StatusCode::UNAUTHORIZED, "{scheme}");
        assert_eq!(refused.headers()[ACCESS_CONTROL_ALLOW_ORIGIN], APP, "{scheme}");
    }
}

#[tokio::test]
async fn a_route_turns_off_the_compression_of_the_server() {
    let config = ServerConfig {
        compression: Some(CompressionConfig::default()),
        ..ServerConfig::default()
    };
    let plain = Route {
        compression: Some(CompressionConfig {
            gzip: false,
            brotli: false,
            ..CompressionConfig::default()
        }),
        ..route(Method::Get, "/plain")
    };
    let router = router(config, vec![route(Method::Get, "/compressed"), plain]);

    for (path, expected) in [("/compressed", Some("gzip")), ("/plain", None)] {
        let request = Request::get(path)
            .header(ACCEPT_ENCODING, "gzip")
            .body(Body::empty())
            .expect("request");
        let response = router.clone().oneshot(request).await.expect("response");

        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let coding = response.headers().get(CONTENT_ENCODING);
        assert_eq!(coding.map(|value| value.to_str().expect("ASCII")), expected, "{path}");
    }
}

#[tokio::test]
async fn a_compressed_body_over_the_limit_after_decompression_gets_413() {
    const LIMIT: usize = 64 * 1024;
    let config = ServerConfig {
        max_body_size: Some(LIMIT),
        ..ServerConfig::default()
    };
    let router = router(config, vec![route(Method::Post, "/upload")]);

    for (size, expected) in [(LIMIT, StatusCode::OK), (16 * LIMIT, StatusCode::PAYLOAD_TOO_LARGE)] {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        encoder.write_all(&vec![b'a'; size]).expect("compress");
        let body = encoder.finish().expect("compress");
        assert!(body.len() < LIMIT, "the compressed body is within the limit");
        let request = Request::post("/upload")
            .header(CONTENT_TYPE, "text/plain")
            .header(CONTENT_ENCODING, "gzip")
            .body(Body::from(body))
            .expect("request");

        let response = router.clone().oneshot(request).await.expect("response");

        assert_eq!(response.status(), expected, "{size} bytes");
        if expected == StatusCode::PAYLOAD_TOO_LARGE {
            assert_eq!(problems::read_problem(response).await.code, "payload_too_large");
        }
    }
}
