//! Every route family is behind authentication, the rate limit, the timeout and the body limit (ADR 0028).

use super::route_table::RouteFamily;
#[cfg(feature = "unstable-grpc")]
use crate::grpc::{
    GrpcConfig, GrpcHandler, GrpcHandlerResult, GrpcRequestData, GrpcResponseData, GrpcService, RpcMode,
};
use crate::lifecycle::{HookError, HookOutcome, request_hook, response_hook};
use crate::{
    ApiKeyConfig, Error, Handler, HandlerResult, HttpResponse, JsonRpcConfig, JsonRpcMethodInfo, LifecycleHooks,
    OpenApiConfig, RateLimitConfig, RateLimitKey, RequestData, Route, RouteMetadata, RouterBuilder, ServerConfig,
    SseContext, SseEvent, SseEventProducer, SseRoute, StaticFilesConfig, StaticResponseHandler, WebSocketContext,
    WebSocketHandler, WebSocketPayload, WebSocketRoute, WebSocketSender,
};
use axum::Router as AxumRouter;
use axum::body::Body;
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{HeaderValue, Request, StatusCode};
use axum::response::Response;
use axum::routing::get;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tower::ServiceExt;

const API_KEY: &str = "server-key";
const BODY_LIMIT: usize = 512;

struct UserHandler;

impl Handler for UserHandler {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Ok(HttpResponse::json(json!("from the user handler"))) })
    }
}

/// Sends one event.
struct OneEvent {
    sent: bool,
}

impl SseEventProducer for OneEvent {
    async fn next_event(&mut self) -> Option<SseEvent> {
        let is_first = !std::mem::replace(&mut self.sent, true);
        is_first.then(|| SseEvent::new(json!("from the event stream")))
    }
}

struct SilentSocket;

impl WebSocketHandler for SilentSocket {
    async fn on_message(&mut self, _socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        Ok(())
    }
}

#[cfg(feature = "unstable-grpc")]
struct GrpcEcho;

#[cfg(feature = "unstable-grpc")]
impl GrpcHandler for GrpcEcho {
    fn call(&self, request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send + '_>> {
        Box::pin(async move {
            Ok(GrpcResponseData {
                payload: request.payload,
                metadata: tonic::metadata::MetadataMap::new(),
            })
        })
    }

    fn service_name(&self) -> &str {
        "test.Echo"
    }
}

#[cfg(feature = "unstable-grpc")]
fn echo_service() -> GrpcService {
    GrpcService::new("test.Echo")
        .and_then(|service| service.method("Echo", RpcMode::Unary, Arc::new(GrpcEcho)))
        .expect("valid names")
}

/// Every family that this build can serve.
fn families() -> impl Iterator<Item = RouteFamily> {
    RouteFamily::ALL
        .iter()
        .copied()
        .filter(|family| cfg!(feature = "unstable-grpc") || *family != RouteFamily::Grpc)
}

/// An application with a route of every family. `config` has the setting to test.
fn application(config: ServerConfig, files: &Path) -> AxumRouter {
    let config = ServerConfig {
        openapi: Some(OpenApiConfig {
            enabled: true,
            title: "from the document".to_string(),
            ..OpenApiConfig::default()
        }),
        jsonrpc: Some(JsonRpcConfig::default()),
        static_files: vec![StaticFilesConfig {
            directory: files.to_string_lossy().into_owned(),
            route_prefix: "/static".to_string(),
            ..StaticFilesConfig::default()
        }],
        ..config
    };
    let user = Route {
        path: "/user".to_string(),
        jsonrpc_method: Some(JsonRpcMethodInfo {
            method_name: "user.read".to_string(),
            description: None,
            params_schema: None,
            result_schema: None,
            deprecated: false,
            tags: Vec::new(),
        }),
        ..Route::default()
    };
    let precomputed = Route {
        path: "/precomputed".to_string(),
        ..Route::default()
    };
    let response = StaticResponseHandler::from_parts(200, "from the static response", None, Vec::new());

    let mut builder = RouterBuilder::new(config);
    builder
        .route(user, RouteMetadata::default(), Arc::new(UserHandler))
        .and_then(|builder| builder.route(precomputed, RouteMetadata::default(), Arc::new(response)))
        .expect("valid paths")
        .sse(SseRoute::new("/events", |_: SseContext| async {
            Ok(OneEvent { sent: false })
        }))
        .websocket(WebSocketRoute::new("/socket", |_: WebSocketContext| async {
            Ok(SilentSocket)
        }))
        .attach(AxumRouter::new().route("/attached", get(|| async { "from the attached router" })));
    #[cfg(feature = "unstable-grpc")]
    builder.grpc(echo_service(), GrpcConfig::default());
    builder.build().expect("the application builds").into_router()
}

/// A request for a route of the family. The `match` has no wildcard, so a new family does not compile without a case.
fn request(family: RouteFamily) -> Request<Body> {
    let get = |path: &str| Request::get(path).body(Body::empty());
    let request = match family {
        RouteFamily::User => get("/user"),
        RouteFamily::StaticResponse => get("/precomputed"),
        RouteFamily::JsonRpc => Request::post("/rpc")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"jsonrpc":"2.0","method":"user.read","id":"call-1"}"#)),
        RouteFamily::Documentation => get("/openapi.json"),
        RouteFamily::StaticFiles => get("/static/hello.txt"),
        RouteFamily::ServerSentEvents => get("/events"),
        RouteFamily::WebSocket => Request::get("/socket")
            .header("connection", "upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            .body(Body::empty()),
        RouteFamily::Attached => get("/attached"),
        RouteFamily::Grpc => {
            // An uncompressed message, after its length of 13 bytes. ~keep
            let message: &[u8] = b"\x00\x00\x00\x00\x0dfrom the call";
            Request::post("/test.Echo/Echo")
                .header(CONTENT_TYPE, "application/grpc")
                .body(Body::from(message))
        }
        RouteFamily::Fallback => get("/no-such-route"),
    };
    request.expect("a valid request")
}

/// The status and a part of the body that only an endpoint of the family answers with.
///
/// The marker of the JSON-RPC endpoint is a part of a success, because a call that fails is a 200 too.
/// A handshake cannot succeed without a connection, so the WebSocket endpoint refuses it with 426.
fn answer(family: RouteFamily) -> (StatusCode, &'static str) {
    match family {
        RouteFamily::User => (StatusCode::OK, "from the user handler"),
        RouteFamily::StaticResponse => (StatusCode::OK, "from the static response"),
        RouteFamily::JsonRpc => (StatusCode::OK, r#""result":"from the user handler""#),
        RouteFamily::Documentation => (StatusCode::OK, "from the document"),
        RouteFamily::StaticFiles => (StatusCode::OK, "from the file"),
        RouteFamily::ServerSentEvents => (StatusCode::OK, "from the event stream"),
        RouteFamily::WebSocket => (StatusCode::UPGRADE_REQUIRED, "Upgrade Required"),
        RouteFamily::Attached => (StatusCode::OK, "from the attached router"),
        RouteFamily::Grpc => (StatusCode::OK, "from the call"),
        RouteFamily::Fallback => (StatusCode::NOT_FOUND, "not_found"),
    }
}

fn with_key(mut request: Request<Body>) -> Request<Body> {
    request
        .headers_mut()
        .insert("x-api-key", HeaderValue::from_static(API_KEY));
    request
}

/// The same request with a body over the limit.
fn oversized(request: Request<Body>) -> Request<Body> {
    let (mut parts, _) = request.into_parts();
    parts.headers.insert(CONTENT_LENGTH, HeaderValue::from(BODY_LIMIT + 1));
    Request::from_parts(parts, Body::from(vec![b' '; BODY_LIMIT + 1]))
}

fn protected() -> ServerConfig {
    ServerConfig {
        api_key_auth: Some(ApiKeyConfig::from_keys([API_KEY])),
        ..ServerConfig::default()
    }
}

fn files() -> TempDir {
    let directory = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(directory.path().join("hello.txt"), "from the file").expect("the file is written");
    directory
}

async fn send(router: &AxumRouter, request: Request<Body>) -> Response {
    let Ok(response) = router.clone().oneshot(request).await;
    response
}

async fn assert_problem(family: RouteFamily, response: Response, status: StatusCode, code: &str) {
    assert_eq!(response.status(), status, "{family:?}");
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body can be read");
    let problem: Value = serde_json::from_slice(&body).unwrap_or_else(|error| panic!("{family:?}: {error}"));
    assert_eq!(problem["code"], code, "{family:?}");
}

/// Assert that the response is the one of the endpoint, and return the marker of the family.
async fn assert_answer(family: RouteFamily, response: Response) -> &'static str {
    let (status, marker) = answer(family);
    assert_eq!(response.status(), status, "{family:?}");
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body can be read");
    let body = String::from_utf8_lossy(&body);
    assert!(body.contains(marker), "{family:?}: {body}");
    marker
}

/// Assert that the number of families that a test covered is the number of families there are.
fn assert_complete(covered: &HashSet<RouteFamily>) {
    assert!(!covered.is_empty());
    assert_eq!(covered.len(), families().count());
}

/// Without this, a request that reaches no endpoint would pass the tests of the limits.
#[tokio::test]
async fn an_accepted_request_reaches_the_endpoint_of_its_family() {
    let files = files();
    let mut covered = HashSet::new();
    let mut markers = HashSet::new();
    for family in families() {
        let response = send(&application(protected(), files.path()), with_key(request(family))).await;

        markers.insert(assert_answer(family, response).await);
        covered.insert(family);
    }
    assert_complete(&covered);
    assert_eq!(markers.len(), covered.len());
}

#[tokio::test]
async fn every_family_needs_the_credentials_of_the_server() {
    let files = files();
    let router = application(protected(), files.path());
    let mut covered = HashSet::new();
    for family in families() {
        let response = send(&router, request(family)).await;

        assert_problem(family, response, StatusCode::UNAUTHORIZED, "unauthorized").await;
        covered.insert(family);
    }
    assert_complete(&covered);
}

#[tokio::test]
async fn every_family_takes_a_token_of_the_rate_limit() {
    let files = files();
    let config = ServerConfig {
        rate_limit: Some(RateLimitConfig::per_period(1, Duration::from_secs(3600)).with_key(RateLimitKey::Global)),
        ..ServerConfig::default()
    };
    let mut covered = HashSet::new();
    for family in families() {
        let router = application(config.clone(), files.path());

        let first = send(&router, request(family)).await;
        assert_answer(family, first).await;
        let second = send(&router, request(family)).await;

        assert_problem(family, second, StatusCode::TOO_MANY_REQUESTS, "rate_limited").await;
        covered.insert(family);
    }
    assert_complete(&covered);
}

#[tokio::test]
async fn each_call_of_a_batch_takes_one_token() {
    let files = files();
    let config = ServerConfig {
        rate_limit: Some(RateLimitConfig::per_period(2, Duration::from_secs(3600)).with_key(RateLimitKey::Global)),
        ..ServerConfig::default()
    };
    let calls: Vec<_> = (1..=3)
        .map(|id| json!({"jsonrpc": "2.0", "method": "user.read", "id": id}))
        .collect();
    let batch = Request::post("/rpc")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(json!(calls).to_string()))
        .expect("a valid request");

    let response = send(&application(config, files.path()), batch).await;

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body can be read");
    let answers: Value = serde_json::from_slice(&body).expect("a JSON body");
    assert_eq!(answers[0]["result"], "from the user handler");
    assert_eq!(answers[1]["result"], "from the user handler");
    assert_eq!(answers[2]["error"]["code"], -32029);
}

#[tokio::test]
async fn every_family_has_the_response_hooks_once() {
    let files = files();
    let sign = response_hook("sign", |mut response| async move {
        response
            .headers_mut()
            .append("x-signed", HeaderValue::from_static("yes"));
        Ok(response)
    });
    let config = ServerConfig {
        lifecycle_hooks: Some(Arc::new(LifecycleHooks::builder().on_response(sign).build())),
        ..ServerConfig::default()
    };
    let router = application(config, files.path());
    let mut covered = HashSet::new();
    for family in families() {
        let response = send(&router, request(family)).await;

        assert_eq!(response.headers().get_all("x-signed").iter().count(), 1, "{family:?}");
        assert_answer(family, response).await;
        covered.insert(family);
    }
    assert_complete(&covered);
}

#[tokio::test]
async fn a_body_of_an_on_request_hook_reaches_the_jsonrpc_endpoint() {
    let files = files();
    let hook = request_hook("call", |mut request| async move {
        request.set_json(json!({"jsonrpc": "2.0", "method": "user.read", "id": 1}));
        Ok(HookOutcome::Continue(request))
    });
    let config = ServerConfig {
        lifecycle_hooks: Some(Arc::new(LifecycleHooks::builder().on_request(hook).build())),
        ..ServerConfig::default()
    };
    let request = Request::post("/rpc")
        .header(CONTENT_TYPE, "text/plain")
        .body(Body::from("not a call"))
        .expect("a valid request");

    let response = send(&application(config, files.path()), request).await;

    assert_answer(RouteFamily::JsonRpc, response).await;
}

/// A hook of step 7 that never returns makes every endpoint slow, also one that answers at once.
#[tokio::test(start_paused = true)]
async fn every_family_has_the_timeout() {
    let files = files();
    let mut hooks = LifecycleHooks::new();
    hooks.add_on_request(request_hook("stuck", |_request| {
        std::future::pending::<Result<HookOutcome, HookError>>()
    }));
    let config = ServerConfig {
        response_headers_timeout_ms: Some(1_000),
        lifecycle_hooks: Some(Arc::new(hooks)),
        ..ServerConfig::default()
    };
    let router = application(config, files.path());
    let mut covered = HashSet::new();
    for family in families() {
        let response = send(&router, request(family)).await;

        assert_problem(family, response, StatusCode::REQUEST_TIMEOUT, "request_timeout").await;
        covered.insert(family);
    }
    assert_complete(&covered);
}

#[tokio::test]
async fn every_family_has_the_body_limit() {
    let files = files();
    let config = ServerConfig {
        max_body_size: Some(BODY_LIMIT),
        ..ServerConfig::default()
    };
    let router = application(config, files.path());
    let mut covered = HashSet::new();
    for family in families() {
        let response = send(&router, oversized(request(family))).await;

        assert_problem(family, response, StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large").await;
        covered.insert(family);
    }
    assert_complete(&covered);
}

/// The path of a call can match a route of the application that is public.
#[cfg(feature = "unstable-grpc")]
#[tokio::test]
async fn a_grpc_call_does_not_get_the_policy_of_a_route_with_its_path() {
    let config = ServerConfig {
        public_routes: vec!["/{service}/{method}".to_string()],
        ..protected()
    };
    let route = Route {
        path: "/{service}/{method}".to_string(),
        ..Route::default()
    };
    let mut builder = RouterBuilder::new(config);
    builder
        .route(route, RouteMetadata::default(), Arc::new(UserHandler))
        .expect("a valid path")
        .grpc(echo_service(), GrpcConfig::default());
    let router = builder.build().expect("the application builds").into_router();

    let public = Request::get("/test.Echo/Echo").body(Body::empty()).expect("a request");
    assert_eq!(send(&router, public).await.status(), StatusCode::OK);

    let call = send(&router, request(RouteFamily::Grpc)).await;
    assert_problem(RouteFamily::Grpc, call, StatusCode::UNAUTHORIZED, "unauthorized").await;
    let call = send(&router, with_key(request(RouteFamily::Grpc))).await;
    assert_eq!(call.status(), StatusCode::OK);
}

/// The code of a source file, without its comments and its module of tests.
fn code(path: &Path) -> String {
    let source = std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let code = source.split("\n#[cfg(test)]\nmod tests {").next().unwrap_or_default();
    code.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn rust_files(directory: &Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(directory).expect("a source directory") {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn only_the_stack_adds_layers() {
    // ~keep In two parts, so that this file does not match.
    let add_layer = concat!(".lay", "er(");
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&sources, &mut files);

    let with_layers: Vec<_> = files
        .iter()
        .filter(|path| code(path).contains(add_layer))
        .map(|path| path.strip_prefix(&sources).expect("a path below src").to_path_buf())
        .collect();

    assert_eq!(with_layers, [Path::new("server").join("stack.rs")]);
}
