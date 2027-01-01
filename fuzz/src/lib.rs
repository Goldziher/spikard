//! Shared harness for the fuzz targets.
//!
//! The HTTP parsers are private to `spikard-http`, so the targets drive them the way a client does:
//! through a router built by `build_router_with_handlers_and_config`. The handler keeps the `RequestData` it gets.

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderValue, Request, StatusCode, header};
use bytes::Bytes;
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    Handler, HandlerResult, HttpResponse, JsonRpcConfig, JsonRpcMethodInfo, Method, ParameterValidator, RequestData,
    Route, SchemaValidator, ServerConfig,
};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex};
use tokio::runtime::Runtime;
use tower::ServiceExt;

/// Collects query pairs, cookies and headers, and accepts any of them.
pub const QUERY: &str = "/query";
/// Coerces one query parameter of each type and format.
pub const TYPED_QUERY: &str = "/typed";
/// Leaves the body to the validating handler, with no body middleware in front.
pub const PLAIN: &str = "/plain";
/// Runs the body middleware, which turns forms and uploads into JSON.
pub const FORM: &str = "/form";
/// Expects a JSON object as the body.
pub const JSON: &str = "/json";
/// The JSON-RPC endpoint; its one method is `echo`.
pub const JSON_RPC: &str = "/rpc";

/// What one request led to.
pub struct Exchange {
    pub status: StatusCode,
    pub body: Bytes,
    /// What the handler received; `None` when the request was rejected before it.
    pub received: Option<RequestData>,
}

/// Panic when `parsed` has a `~` and the `planted-bug` feature is on.
///
/// Every target passes what its main parser produced, so `run.py --planted-bug` shows that the target
/// reaches that parser and that a panic there is reported.
pub fn planted_bug(parsed: &[u8]) {
    if cfg!(feature = "planted-bug") && parsed.contains(&b'~') {
        panic!("planted bug: the parser returned a tilde");
    }
}

/// Split an input into its first line, without the line feed, and the rest.
pub fn split_line(data: &[u8]) -> (&[u8], &[u8]) {
    match data.iter().position(|&byte| byte == b'\n') {
        Some(end) => (&data[..end], &data[end + 1..]),
        None => (data, &[]),
    }
}

/// Write `data` to a file, pass its path to `load`, and delete the file.
///
/// The document loaders of the CLI read from a path. The process ID keeps parallel runs apart.
pub fn with_file<T>(name: &str, data: &[u8], load: impl FnOnce(&Path) -> T) -> T {
    let path = std::env::temp_dir().join(format!("spikard-fuzz-{}-{name}", std::process::id()));
    std::fs::write(&path, data).expect("the temporary directory is writable");
    let loaded = load(&path);
    std::fs::remove_file(&path).expect("the file exists");
    loaded
}

/// `POST` a body and return the exchange.
pub fn post(path: &str, content_type: Option<&HeaderValue>, body: &[u8]) -> Exchange {
    let mut request = Request::post(path);
    if let Some(content_type) = content_type {
        request = request.header(header::CONTENT_TYPE, content_type);
    }
    let body = Body::from(Bytes::copy_from_slice(body));
    send(request.body(body).expect("the path and header are valid"))
}

/// Run a request through the router. A server error is a finding, whatever the input.
pub fn send(request: Request<Body>) -> Exchange {
    static APP: LazyLock<App> = LazyLock::new(App::new);
    let app = &*APP;
    let (status, body) = app.runtime.block_on(async {
        let response = app
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("the router is infallible");
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("the response body is in memory");
        (status, body)
    });
    let received = app.capture.0.lock().expect("capture lock").take();
    assert!(!status.is_server_error(), "server error {status}: {body:?}");
    Exchange { status, body, received }
}

/// Keeps the request data it is given and answers with an empty JSON object.
#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Option<RequestData>>>);

impl Handler for Capture {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        *self.0.lock().expect("capture lock") = Some(request_data);
        Box::pin(async { Ok(HttpResponse::json(json!({}))) })
    }
}

struct App {
    router: Router,
    runtime: Runtime,
    capture: Capture,
}

impl App {
    fn new() -> Self {
        let capture = Capture::default();
        let handlers = routes()
            .into_iter()
            .map(|route| (route, Arc::new(capture.clone()) as Arc<dyn Handler>))
            .collect();
        let config = ServerConfig {
            jsonrpc: Some(JsonRpcConfig {
                endpoint_path: JSON_RPC.to_string(),
                ..Default::default()
            }),
            ..Default::default()
        };
        Self {
            router: build_router_with_handlers_and_config(handlers, config, Vec::new()).expect("the router builds"),
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("the runtime starts"),
            capture,
        }
    }
}

fn routes() -> Vec<Route> {
    let route = |method, path: &str| Route {
        method,
        path: path.to_string(),
        handler_name: "capture".to_string(),
        ..Default::default()
    };
    let parameters = |properties: Value| {
        ParameterValidator::new(json!({"type": "object", "properties": properties})).expect("the schema compiles")
    };

    // The raw query pairs are collected only for a route with a parameter validator.
    let mut query = route(Method::Get, QUERY);
    query.parameter_validator = Some(parameters(json!({})));

    let mut typed = route(Method::Get, TYPED_QUERY);
    typed.parameter_validator = Some(parameters(json!({
        "int": {"type": "integer", "source": "query"},
        "num": {"type": "number", "source": "query", "minimum": 0},
        "bool": {"type": "boolean", "source": "query"},
        "date": {"type": "string", "format": "date", "source": "query"},
        "time": {"type": "string", "format": "time", "source": "query"},
        "datetime": {"type": "string", "format": "date-time", "source": "query"},
        "duration": {"type": "string", "format": "duration", "source": "query"},
        "uuid": {"type": "string", "format": "uuid", "source": "query"},
        "ids": {"type": "array", "items": {"type": "integer"}, "source": "query"}
    })));

    let mut form = route(Method::Post, FORM);
    form.file_params = Some(json!({}));

    let mut json = route(Method::Post, JSON);
    json.expects_json_body = true;
    json.request_validator = Some(Arc::new(
        SchemaValidator::new(json!({"type": "object"})).expect("the schema compiles"),
    ));

    let mut echo = route(Method::Post, "/echo");
    echo.jsonrpc_method = Some(JsonRpcMethodInfo {
        method_name: "echo".to_string(),
        description: None,
        params_schema: None,
        result_schema: None,
        deprecated: false,
        tags: Vec::new(),
    });

    vec![query, typed, route(Method::Post, PLAIN), form, json, echo]
}
