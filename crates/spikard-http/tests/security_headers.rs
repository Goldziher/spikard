//! `X-Content-Type-Options: nosniff` on every response, and the optional security headers.

#[path = "common/problems.rs"]
mod problems;

use axum::body::Body;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Request, StatusCode, header};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    Error, FrameOptions, Handler, HandlerResult, HstsConfig, HttpResponse, Method, ReferrerPolicy, RequestData, Route,
    SecurityHeadersConfig, Server, ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tower::ServiceExt;

const OPTIONAL_HEADERS: [&str; 4] = [
    "strict-transport-security",
    "x-frame-options",
    "content-security-policy",
    "referrer-policy",
];

/// What the test handler does with a request.
#[derive(Clone, Copy)]
enum Outcome {
    Succeed,
    Fail,
    Panic,
    SetHeaders,
}

impl Handler for Outcome {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let headers: &[(HeaderName, &'static str)] = match self {
                Self::Succeed => &[],
                Self::Fail => return Err(Error::internal("the handler failed")),
                Self::Panic => panic!("the handler panicked"),
                Self::SetHeaders => &[
                    (header::X_CONTENT_TYPE_OPTIONS, "off"),
                    (header::STRICT_TRANSPORT_SECURITY, "max-age=60"),
                    (header::X_FRAME_OPTIONS, "SAMEORIGIN"),
                    (header::CONTENT_SECURITY_POLICY, "frame-ancestors 'self'"),
                    (header::REFERRER_POLICY, "same-origin"),
                ],
            };
            Ok(headers
                .iter()
                .fold(HttpResponse::text("ok"), |response, (name, value)| {
                    response.with_header(name.clone(), HeaderValue::from_static(value))
                }))
        })
    }
}

fn route(method: Method, path: &str, outcome: Outcome) -> (Route, Arc<dyn Handler>) {
    let route = Route {
        expects_json_body: matches!(method, Method::Post),
        method,
        path: path.to_string(),
        handler_name: "outcome".to_string(),
        ..Route::default()
    };
    (route, Arc::new(outcome))
}

fn routes() -> Vec<(Route, Arc<dyn Handler>)> {
    vec![
        route(Method::Get, "/ok", Outcome::Succeed),
        route(Method::Post, "/json", Outcome::Succeed),
        route(Method::Get, "/fail", Outcome::Fail),
        route(Method::Get, "/panic", Outcome::Panic),
        route(Method::Get, "/own-headers", Outcome::SetHeaders),
    ]
}

fn every_optional_header() -> SecurityHeadersConfig {
    SecurityHeadersConfig {
        hsts: Some(HstsConfig {
            max_age_secs: 31_536_000,
            include_subdomains: true,
            preload: false,
        }),
        frame_options: Some(FrameOptions::Deny),
        frame_ancestors: vec!["'none'".to_string()],
        referrer_policy: Some(ReferrerPolicy::NoReferrer),
    }
}

fn router(config: ServerConfig) -> axum::Router {
    build_router_with_handlers_and_config(routes(), config, Vec::new()).expect("router")
}

fn request(method: &str, path: &str, body: &'static str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .body(Body::from(body))
        .expect("request")
}

async fn send(router: &axum::Router, request: Request<Body>) -> (StatusCode, HeaderMap) {
    let response = problems::checked(router.clone())
        .oneshot(request)
        .await
        .expect("response");
    (response.status(), response.headers().clone())
}

fn values<'a>(headers: &'a HeaderMap, name: &str) -> Vec<&'a str> {
    headers
        .get_all(name)
        .iter()
        .map(|value| value.to_str().expect("ASCII header"))
        .collect()
}

#[tokio::test]
async fn default_server_sends_nosniff_on_every_response() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("hello.txt"), "hello").expect("write file");
    let router = router(ServerConfig {
        static_files: vec![
            serde_json::from_value(serde_json::json!({
                "directory": dir.path(),
                "route_prefix": "/static"
            }))
            .expect("static files configuration"),
        ],
        ..ServerConfig::default()
    });

    for (method, path, body, expected) in [
        ("GET", "/ok", "", StatusCode::OK),
        ("POST", "/json", "{}", StatusCode::OK),
        ("POST", "/json", "{", StatusCode::BAD_REQUEST),
        ("GET", "/fail", "", StatusCode::INTERNAL_SERVER_ERROR),
        ("GET", "/panic", "", StatusCode::INTERNAL_SERVER_ERROR),
        ("GET", "/unknown", "", StatusCode::NOT_FOUND),
        ("DELETE", "/ok", "", StatusCode::METHOD_NOT_ALLOWED),
        ("GET", "/static/hello.txt", "", StatusCode::OK),
        ("GET", "/static/unknown.txt", "", StatusCode::NOT_FOUND),
    ] {
        let (status, headers) = send(&router, request(method, path, body)).await;

        assert_eq!(status, expected, "{method} {path}");
        assert_eq!(
            values(&headers, "x-content-type-options"),
            ["nosniff"],
            "{method} {path}"
        );
        for name in OPTIONAL_HEADERS {
            assert!(
                !headers.contains_key(name),
                "{method} {path} has {name}, which is not configured"
            );
        }
    }
}

#[tokio::test]
async fn nosniff_covers_a_request_that_a_middleware_rejects() {
    let (mut limited, handler) = route(Method::Post, "/limited", Outcome::Succeed);
    limited.body_limit = Some(8);
    let router = build_router_with_handlers_and_config(vec![(limited, handler)], ServerConfig::default(), Vec::new())
        .expect("router");

    let (status, headers) = send(&router, request("POST", "/limited", r#"{"a":"0123456789"}"#)).await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(values(&headers, "x-content-type-options"), ["nosniff"]);
}

#[tokio::test]
async fn the_default_configuration_sends_nosniff() {
    let router = router(ServerConfig::default());

    for path in ["/ok", "/unknown"] {
        let (_, headers) = send(&router, request("GET", path, "")).await;
        assert_eq!(values(&headers, "x-content-type-options"), ["nosniff"], "{path}");
    }
}

#[tokio::test]
async fn configured_headers_are_sent_on_success_and_on_error() {
    let router = router(
        ServerConfig::builder()
            .security_headers(every_optional_header())
            .build()
            .expect("configuration"),
    );

    for path in ["/ok", "/fail", "/unknown"] {
        let (_, headers) = send(&router, request("GET", path, "")).await;

        for (name, expected) in [
            ("x-content-type-options", "nosniff"),
            ("strict-transport-security", "max-age=31536000; includeSubDomains"),
            ("x-frame-options", "DENY"),
            ("content-security-policy", "frame-ancestors 'none'"),
            ("referrer-policy", "no-referrer"),
        ] {
            assert_eq!(values(&headers, name), [expected], "{path}: {name}");
        }
    }
}

#[tokio::test]
async fn headers_of_the_handler_are_kept_except_nosniff() {
    let router = router(ServerConfig {
        security_headers: every_optional_header(),
        ..ServerConfig::default()
    });

    let (_, headers) = send(&router, request("GET", "/own-headers", "")).await;

    for (name, expected) in [
        ("x-content-type-options", "nosniff"),
        ("strict-transport-security", "max-age=60"),
        ("x-frame-options", "SAMEORIGIN"),
        ("content-security-policy", "frame-ancestors 'self'"),
        ("referrer-policy", "same-origin"),
    ] {
        assert_eq!(values(&headers, name), [expected], "{name}");
    }
}

#[test]
fn invalid_security_headers_stop_the_router_from_being_built() {
    let config = ServerConfig {
        security_headers: SecurityHeadersConfig {
            frame_ancestors: vec!["https://example.com; script-src *".to_string()],
            ..SecurityHeadersConfig::default()
        },
        ..ServerConfig::default()
    };

    let error = build_router_with_handlers_and_config(routes(), config, Vec::new()).expect_err("invalid source");

    assert!(
        error.to_string().contains("security_headers.frame_ancestors"),
        "{error}"
    );
}

#[tokio::test]
async fn running_server_covers_routes_that_were_merged_into_the_router() {
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|listener| listener.local_addr())
        .expect("free port")
        .port();
    let config = ServerConfig {
        port,
        handle_signals: false,
        security_headers: every_optional_header(),
        ..ServerConfig::default()
    };
    let merged = axum::Router::new().route("/merged", axum::routing::get(|| async { "merged" }));
    let app = router(config.clone()).merge(merged);
    let server = tokio::spawn(async move { Server::run_with_config(app, config).await.map_err(|e| e.to_string()) });

    let mut stream = connect(port).await;
    for path in ["/merged", "/ok"] {
        let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await.expect("write request");
        let mut response = String::new();
        stream.read_to_string(&mut response).await.expect("read response");

        assert!(response.starts_with("HTTP/1.1 200"), "{path}: {response}");
        for header in [
            "x-content-type-options: nosniff\r\n",
            "x-frame-options: deny\r\n",
            "content-security-policy: frame-ancestors 'none'\r\n",
        ] {
            let count = response.to_ascii_lowercase().matches(header).count();
            assert_eq!(count, 1, "{path}: {header:?} in {response}");
        }
        stream = connect(port).await;
    }
    server.abort();
}

/// Connect to the server, which may still be starting.
async fn connect(port: u16) -> TcpStream {
    for _ in 0..100 {
        if let Ok(stream) = TcpStream::connect(("127.0.0.1", port)).await {
            return stream;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the server did not accept a connection on port {port}");
}
