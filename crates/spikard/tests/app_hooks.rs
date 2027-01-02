//! The hooks of an `App` run on every route, whatever the source of the route is.

use axum::body::Body;
use axum::http::{HeaderValue, Request, StatusCode};
use serde_json::json;
use spikard::{
    App, HandlerError, HookError, HookOutcome, HttpResponse, LifecycleHookRef, LifecycleHooks, LifecycleHooksConfig,
    RequestContext, RequestHook, ResponseHook, ServerConfig, SseContext, SseEvent, SseEventProducer, WebSocketContext,
    WebSocketHandler, WebSocketPayload, WebSocketSender, error_hook, get, post, request_hook, response_hook,
};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

/// The names of the hooks that ran, in order.
#[derive(Clone, Default)]
struct Journal(Arc<Mutex<Vec<&'static str>>>);

impl Journal {
    fn add(&self, name: &'static str) {
        self.0.lock().expect("journal").push(name);
    }

    /// The names so far. The journal is empty afterwards.
    fn take(&self) -> Vec<&'static str> {
        std::mem::take(&mut *self.0.lock().expect("journal"))
    }

    fn request_hook(&self, name: &'static str) -> Arc<dyn RequestHook> {
        let journal = self.clone();
        request_hook(name, move |request| {
            journal.add(name);
            async move { Ok(HookOutcome::Continue(request)) }
        })
    }

    fn response_hook(&self, name: &'static str) -> Arc<dyn ResponseHook> {
        let journal = self.clone();
        response_hook(name, move |response| {
            journal.add(name);
            async move { Ok(response) }
        })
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
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), HandlerError> {
        socket.send(message).await.map_err(HandlerError::internal)
    }
}

async fn answer(router: &axum::Router, request: Request<Body>) -> axum::response::Response {
    router.clone().oneshot(request).await.expect("response")
}

async fn status_of(router: &axum::Router, path: &str) -> StatusCode {
    let request = Request::get(path).body(Body::empty()).expect("request");
    answer(router, request).await.status()
}

fn post_json(path: &str, body: &'static str) -> Request<Body> {
    Request::post(path)
        .header("content-type", "application/json")
        .body(Body::from(body))
        .expect("request")
}

/// `POST /orders`, which needs an integer `quantity`.
fn add_orders_route(app: &mut App) {
    let schema = json!({
        "type": "object",
        "properties": {"quantity": {"type": "integer"}},
        "required": ["quantity"]
    });
    app.route(
        post("/orders").request_schema_json(schema),
        |_ctx: RequestContext| async { Ok(HttpResponse::json(json!({"accepted": true}))) },
    )
    .expect("route");
}

fn add_status_route(app: &mut App) {
    app.route(get("/status"), |_ctx: RequestContext| async {
        Ok(HttpResponse::text("up"))
    })
    .expect("route");
}

#[tokio::test]
async fn an_app_hook_runs_on_a_route_that_names_no_hooks() {
    let journal = Journal::default();
    let mut app = App::new();
    app.on_request(journal.request_hook("first"))
        .on_request(journal.request_hook("second"))
        .on_response(journal.response_hook("response"));
    add_status_route(&mut app);
    let router = app.into_router().expect("router").into_router();

    assert_eq!(status_of(&router, "/status").await, StatusCode::OK);
    assert_eq!(journal.take(), ["first", "second", "response"]);
}

#[tokio::test]
async fn a_route_that_names_an_app_hook_runs_it_once() {
    let journal = Journal::default();
    let mut app = App::new();
    app.on_request(journal.request_hook("audit"));
    let named = LifecycleHooksConfig {
        on_request: vec![LifecycleHookRef {
            name: "audit".to_string(),
            handler: "audit".to_string(),
            ..LifecycleHookRef::default()
        }],
        ..LifecycleHooksConfig::default()
    };
    app.route(get("/status").lifecycle_hooks(named), |_ctx: RequestContext| async {
        Ok(HttpResponse::text("up"))
    })
    .expect("route");
    let router = app.into_router().expect("router").into_router();

    assert_eq!(status_of(&router, "/status").await, StatusCode::OK);
    assert_eq!(journal.take(), ["audit"]);
}

#[tokio::test]
async fn an_invalid_body_stops_between_pre_validation_and_pre_handler() {
    let journal = Journal::default();
    let mut app = App::new();
    app.pre_handler(journal.request_hook("pre_handler"))
        .pre_validation(journal.request_hook("pre_validation"))
        .on_request(journal.request_hook("on_request"));
    add_orders_route(&mut app);
    let router = app.into_router().expect("router").into_router();

    let valid = answer(&router, post_json("/orders", r#"{"quantity": 1}"#)).await;
    assert_eq!(valid.status(), StatusCode::OK);
    assert_eq!(journal.take(), ["on_request", "pre_validation", "pre_handler"]);

    let invalid = answer(&router, post_json("/orders", r#"{"quantity": "one"}"#)).await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(journal.take(), ["on_request", "pre_validation"]);
}

#[tokio::test]
async fn an_app_hook_changes_what_the_handler_and_the_client_receive() {
    let mut app = App::new();
    app.on_request(request_hook("tenant", |mut request| async move {
        request
            .headers_mut()
            .insert("x-tenant", HeaderValue::from_static("north"));
        Ok(HookOutcome::Continue(request))
    }));
    app.on_response(response_hook("region", |mut response| async move {
        response
            .headers_mut()
            .insert("x-region", HeaderValue::from_static("eu-north"));
        Ok(response)
    }));
    app.route(get("/tenant"), |ctx: RequestContext| async move {
        Ok(HttpResponse::text(ctx.header("x-tenant").unwrap_or("none")))
    })
    .expect("route");
    let router = app.into_router().expect("router").into_router();

    let request = Request::get("/tenant")
        .header("x-tenant", "sent by the client")
        .body(Body::empty())
        .expect("request");
    let response = answer(&router, request).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["x-region"], "eu-north");
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    assert_eq!(body.as_ref(), b"north");
}

#[tokio::test]
async fn an_app_error_hook_runs_when_a_hook_fails() {
    let journal = Journal::default();
    let on_error = journal.clone();
    let mut app = App::new();
    app.pre_handler(request_hook("broken", |_request| async {
        Err(HookError::new("the audit log is full"))
    }));
    app.on_error(error_hook("report", move |_code, response| {
        on_error.add("report");
        async move { Ok(response) }
    }));
    add_status_route(&mut app);
    let router = app.into_router().expect("router").into_router();

    assert_eq!(status_of(&router, "/status").await, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(journal.take(), ["report"]);
}

#[tokio::test]
async fn setting_the_config_keeps_the_hooks_and_runs_its_own_first() {
    let journal = Journal::default();
    let config = ServerConfig {
        lifecycle_hooks: Some(Arc::new(
            LifecycleHooks::builder()
                .on_request(journal.request_hook("config"))
                .build(),
        )),
        ..ServerConfig::default()
    };
    let mut app = App::new();
    app.on_request(journal.request_hook("before config"));
    let mut app = app.config(config.clone());
    app.on_request(journal.request_hook("after config"));
    add_status_route(&mut app);
    let (router, returned) = app.into_router_and_config().expect("router");

    assert_eq!(status_of(&router, "/status").await, StatusCode::OK);
    assert_eq!(journal.take(), ["config", "before config", "after config"]);

    let hooks = returned.lifecycle_hooks.expect("the hooks of the application");
    assert_eq!(hooks.on_request_hooks().len(), 3);
    let shared = config.lifecycle_hooks.expect("the hooks of the configuration");
    assert_eq!(shared.on_request_hooks().len(), 1, "the caller's hooks do not change");
}

/// The paths of the SSE and WebSocket routes have no leading slash, which the application adds.
#[tokio::test]
async fn an_app_hook_runs_on_connections_and_attached_routers() {
    let journal = Journal::default();
    let mut app = App::new();
    app.on_request(journal.request_hook("audit"));
    app.on_response(response_hook("region", |mut response| async move {
        response
            .headers_mut()
            .append("x-region", HeaderValue::from_static("eu-north"));
        Ok(response)
    }));
    app.sse("events", |_: SseContext| async { Ok(OneEvent) })
        .and_then(|app| app.websocket("socket", |_: WebSocketContext| async { Ok(Echo) }))
        .expect("valid routes");
    app.attach_axum_router(axum::Router::new().route("/attached", axum::routing::get(|| async { "attached" })));
    let router = app.into_router().expect("router").into_router();

    for path in ["/events", "/attached"] {
        let request = Request::get(path).body(Body::empty()).expect("request");
        let response = answer(&router, request).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(response.headers().get_all("x-region").iter().count(), 1, "{path}");
        assert_eq!(journal.take(), ["audit"], "{path}");
    }
    // A request that is no handshake reaches the WebSocket route and is refused there. ~keep
    assert_eq!(status_of(&router, "/socket").await, StatusCode::BAD_REQUEST);
    assert_eq!(journal.take(), ["audit"], "/socket");
}
