//! The server-wide middleware applies to every route, whatever registered it.

#[path = "common/problems.rs"]
mod problems;

use axum::body::Body;
use axum::http::{Request, Response, StatusCode};
use axum::routing::{get, post};
use serde_json::json;
use spikard_http::__private::RouterBuilder;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    ApiKeyConfig, AsyncApiConfig, AuthorizationConfig, CorsConfig, Error, Handler, HandlerResult, HttpResponse,
    JsonRpcConfig, JwtConfig, OpenApiConfig, RateLimitConfig, RateLimitKey, RequestData, RequestIdConfig, Route,
    RouteMetadata, ServerConfig, SseContext, SseEvent, SseEventProducer, SseRoute, StaticFilesConfig,
    StaticResponseHandler, WebSocketContext, WebSocketHandler, WebSocketPayload, WebSocketRoute, WebSocketSender,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

const KEY: &str = "coverage-key";
const JWT_SECRET: &str = "a-test-secret-that-has-32-bytes!";

struct OkHandler;

impl Handler for OkHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(HttpResponse::text("ok")) })
    }
}

struct OneEvent;

impl SseEventProducer for OneEvent {
    async fn next_event(&mut self) -> Option<SseEvent> {
        Some(SseEvent::new(json!({"message": "hello"})))
    }
}

struct Echo;

impl WebSocketHandler for Echo {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        socket.send(message).await.map_err(Error::internal)
    }
}

fn route(path: &str) -> Route {
    Route {
        method: "GET".parse().expect("method"),
        path: path.to_string(),
        handler_name: "coverage".to_string(),
        ..Route::default()
    }
}

/// A server with every kind of route that Spikard registers, and an attached router.
fn router(config: ServerConfig, static_dir: &std::path::Path) -> axum::Router {
    let config = ServerConfig {
        openapi: Some(OpenApiConfig {
            enabled: true,
            title: "Coverage".to_string(),
            version: "1.0.0".to_string(),
            ..OpenApiConfig::default()
        }),
        asyncapi: Some(AsyncApiConfig {
            enabled: true,
            spec: Some(json!({"asyncapi": "3.0.0"})),
            enable_dev_endpoints: true,
        }),
        jsonrpc: Some(JsonRpcConfig::default()),
        static_files: vec![StaticFilesConfig {
            directory: static_dir.to_string_lossy().into_owned(),
            route_prefix: "/static".to_string(),
            ..StaticFilesConfig::default()
        }],
        ..config
    };
    let routes: Vec<(Route, Arc<dyn Handler>)> = vec![
        (route("/handler"), Arc::new(OkHandler)),
        (
            route("/precomputed"),
            Arc::new(StaticResponseHandler::from_parts(200, "ok", None, Vec::new())),
        ),
    ];
    let attached = axum::Router::new()
        .route("/attached", get(|| async { "attached" }))
        .route("/attached/echo", post(|body: String| async move { body }))
        .route(
            "/attached/slow",
            get(|| async {
                tokio::time::sleep(Duration::from_secs(30)).await;
                "late"
            }),
        );

    let mut builder = RouterBuilder::new(config);
    for (route, handler) in routes {
        let metadata = RouteMetadata {
            path: route.path.clone(),
            handler_name: route.handler_name.clone(),
            ..RouteMetadata::default()
        };
        builder.route(route, metadata, handler).expect("route path");
    }
    builder
        .sse(SseRoute::new("/events", |_: SseContext| async { Ok(OneEvent) }))
        .websocket(WebSocketRoute::new("/ws", |_: WebSocketContext| async { Ok(Echo) }))
        .attach(attached);
    builder.build().expect("router").into_router()
}

/// One request for every kind of route.
const REQUESTS: [(&str, &str, &str); 14] = [
    ("GET", "/handler", ""),
    ("GET", "/precomputed", ""),
    ("GET", "/static/hello.txt", ""),
    ("GET", "/openapi.json", ""),
    ("GET", "/docs", ""),
    ("GET", "/redoc", ""),
    ("GET", "/asyncapi.json", ""),
    ("POST", "/asyncapi/parse", "{}"),
    ("POST", "/rpc", r#"{"jsonrpc":"2.0","method":"unknown","id":1}"#),
    ("GET", "/openrpc.json", ""),
    ("GET", "/attached", ""),
    ("GET", "/events", ""),
    ("GET", "/ws", ""),
    ("GET", "/unknown", ""),
];

fn request((method, path, body): (&str, &str, &'static str), key: Option<&str>) -> Request<Body> {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json");
    if let Some(key) = key {
        request = request.header("x-api-key", key);
    }
    request.body(Body::from(body)).expect("request")
}

async fn send(router: &axum::Router, request: Request<Body>) -> Response<Body> {
    problems::checked(router.clone())
        .oneshot(request)
        .await
        .expect("response")
}

fn static_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("hello.txt"), "hello").expect("write file");
    dir
}

#[tokio::test]
async fn authentication_applies_to_every_route() {
    let dir = static_dir();
    let config = ServerConfig {
        api_key_auth: Some(ApiKeyConfig::from_keys([KEY])),
        ..ServerConfig::default()
    };
    let router = router(config, dir.path());

    for case in REQUESTS {
        let refused = send(&router, request(case, None)).await;
        assert_eq!(refused.status(), StatusCode::UNAUTHORIZED, "{case:?}");
        problems::read_problem(refused).await;

        let accepted = send(&router, request(case, Some(KEY))).await;
        assert_ne!(accepted.status(), StatusCode::UNAUTHORIZED, "{case:?}");
        assert_eq!(
            accepted.status() == StatusCode::NOT_FOUND,
            case.1 == "/unknown",
            "{case:?}"
        );
    }
}

#[tokio::test]
async fn the_rate_limit_applies_to_every_route() {
    let dir = static_dir();
    for case in REQUESTS {
        let config = ServerConfig {
            rate_limit: Some(RateLimitConfig {
                requests: 1,
                period_ms: 60_000,
                key: RateLimitKey::Global,
                ..RateLimitConfig::default()
            }),
            ..ServerConfig::default()
        };
        let router = router(config, dir.path());

        let first = send(&router, request(case, None)).await;
        assert_ne!(first.status(), StatusCode::TOO_MANY_REQUESTS, "{case:?}");
        let second = send(&router, request(case, None)).await;
        assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS, "{case:?}");
    }
}

#[tokio::test]
async fn request_ids_and_security_headers_apply_to_every_route() {
    let dir = static_dir();
    let config = ServerConfig {
        enable_request_id: true,
        ..ServerConfig::default()
    };
    let router = router(config, dir.path());

    for case in REQUESTS {
        let response = send(&router, request(case, None)).await;
        assert!(response.headers().contains_key("x-request-id"), "{case:?}");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff", "{case:?}");
    }
}

#[tokio::test]
async fn the_timeout_and_the_body_limit_apply_to_an_attached_router() {
    let dir = static_dir();
    let config = ServerConfig {
        response_headers_timeout_ms: Some(1_000),
        max_body_size: Some(4),
        ..ServerConfig::default()
    };
    let router = router(config, dir.path());

    let slow = send(&router, request(("GET", "/attached/slow", ""), None)).await;
    assert_eq!(slow.status(), StatusCode::REQUEST_TIMEOUT);

    let small = send(&router, request(("POST", "/attached/echo", "1234"), None)).await;
    assert_eq!(small.status(), StatusCode::OK);
    let mut declared = request(("POST", "/attached/echo", "12345"), None);
    declared
        .headers_mut()
        .insert(axum::http::header::CONTENT_LENGTH, 5.into());
    let refused = send(&router, declared).await;
    assert_eq!(refused.status(), StatusCode::PAYLOAD_TOO_LARGE);
    // Without a declared length, the extractor of the attached router finds the limit and writes the response itself,
    // so the contract of Spikard's problem responses does not apply to it. ~keep
    let streamed = router
        .clone()
        .oneshot(request(("POST", "/attached/echo", "12345"), None))
        .await
        .expect("response");
    assert_eq!(streamed.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

fn precomputed(route: Route) -> axum::Router {
    let handler = StaticResponseHandler::from_parts(200, "ok", None, Vec::new());
    build_router_with_handlers_and_config(vec![(route, Arc::new(handler))], ServerConfig::default(), Vec::new())
        .expect("router")
}

/// A static response is a shortcut for the handler only, so the settings of its route still apply.
#[tokio::test]
async fn the_settings_of_a_route_apply_to_its_static_response() {
    let get_precomputed = ("GET", "/precomputed", "");

    let authenticated = precomputed(Route {
        api_key_auth: Some(ApiKeyConfig::from_keys([KEY])),
        ..route("/precomputed")
    });
    let refused = send(&authenticated, request(get_precomputed, None)).await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    let accepted = send(&authenticated, request(get_precomputed, Some(KEY))).await;
    assert_eq!(accepted.status(), StatusCode::OK);
    let body = axum::body::to_bytes(accepted.into_body(), usize::MAX)
        .await
        .expect("body");
    assert_eq!(body.as_ref(), b"ok");

    let authorized = precomputed(Route {
        jwt_auth: Some(JwtConfig::from_secret(JWT_SECRET)),
        authorization: Some(AuthorizationConfig {
            required_roles: vec!["admin".to_string()],
            ..AuthorizationConfig::default()
        }),
        ..route("/precomputed")
    });
    let claims = json!({"sub": "user-1", "exp": jsonwebtoken::get_current_timestamp() + 60});
    let key = jsonwebtoken::EncodingKey::from_secret(JWT_SECRET.as_bytes()).expect("a usable secret");
    let token = jsonwebtoken::encode(&jsonwebtoken::Header::default(), &claims, &key).expect("the token encodes");
    let mut without_role = request(get_precomputed, None);
    without_role.headers_mut().insert(
        "authorization",
        format!("Bearer {token}").parse().expect("header value"),
    );
    let refused = send(&authorized, without_role).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let limited = precomputed(Route {
        rate_limit: Some(RateLimitConfig::per_second(1).with_key(RateLimitKey::Global)),
        ..route("/precomputed")
    });
    assert_eq!(
        send(&limited, request(get_precomputed, None)).await.status(),
        StatusCode::OK
    );
    let second = send(&limited, request(get_precomputed, None)).await;
    assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);

    let with_headers = precomputed(Route {
        request_id: Some(RequestIdConfig { enabled: true }),
        cors: Some(CorsConfig {
            allowed_origins: vec!["https://app.example.com".to_string()],
            allowed_methods: vec!["GET".to_string()],
            ..CorsConfig::default()
        }),
        ..route("/precomputed")
    });
    let mut from_page = request(get_precomputed, None);
    from_page
        .headers_mut()
        .insert("origin", "https://app.example.com".parse().expect("header value"));
    let response = send(&with_headers, from_page).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers().contains_key("x-request-id"));
    assert_eq!(
        response.headers()["access-control-allow-origin"],
        "https://app.example.com"
    );
}
