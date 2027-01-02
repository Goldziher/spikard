//! The server-wide middleware applies to the routers that an `App` attaches: Axum routers, SSE and WebSocket routes.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::json;
use spikard::{
    ApiKeyConfig, App, HandlerError, ServerConfig, SseContext, SseEvent, SseEventProducer, WebSocketContext,
    WebSocketHandler, WebSocketPayload, WebSocketSender,
};
use tower::ServiceExt;

const KEY: &str = "attached-key";

struct OneEvent;

impl SseEventProducer for OneEvent {
    async fn next_event(&mut self) -> Option<SseEvent> {
        Some(SseEvent::new(json!({"message": "hello"})))
    }
}

struct Echo;

impl WebSocketHandler for Echo {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), HandlerError> {
        socket.send(message).await.map_err(HandlerError::internal)
    }
}

fn app() -> App {
    let mut app = App::new().config(ServerConfig {
        api_key_auth: Some(ApiKeyConfig::from_keys([KEY])),
        ..ServerConfig::default()
    });
    app.sse("/events", |_: SseContext| async { Ok(OneEvent) })
        .and_then(|app| app.websocket("/ws", |_: WebSocketContext| async { Ok(Echo) }))
        .expect("valid routes");
    app.merge_axum_router(axum::Router::new().route("/attached", axum::routing::get(|| async { "attached" })))
}

async fn status(router: &axum::Router, path: &str, key: Option<&str>) -> StatusCode {
    let mut request = Request::get(path);
    if let Some(key) = key {
        request = request.header("x-api-key", key);
    }
    let request = request.body(Body::empty()).expect("request");
    router.clone().oneshot(request).await.expect("response").status()
}

#[tokio::test]
async fn attached_routes_require_the_credentials_of_the_server() {
    let router = app().into_router().expect("router").into_router();
    let (router_with_config, _config) = app().into_router_and_config().expect("router");

    for router in [router, router_with_config] {
        for path in ["/events", "/ws", "/attached"] {
            assert_eq!(status(&router, path, None).await, StatusCode::UNAUTHORIZED, "{path}");
            assert_ne!(
                status(&router, path, Some(KEY)).await,
                StatusCode::UNAUTHORIZED,
                "{path}"
            );
        }
        assert_eq!(status(&router, "/attached", Some(KEY)).await, StatusCode::OK);
    }
}
