//! The MCP endpoint of an application: discovery, the tool list and tool calls through the pipeline of their routes.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spikard_http::__private::RouterBuilder;
use spikard_http::mcp::PROTOCOL_REVISION;
use spikard_http::{
    ApiKeyConfig, Handler, HandlerResult, HookOutcome, HttpResponse, LifecycleHooks, McpConfig, RequestData,
    ResponseBody, Route, RouteMetadata, SchemaRegistry, ServerConfig, ToolInfo, request_hook, response_hook,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tower::ServiceExt;

const KEY: &str = "route-key";

/// Echoes what it receives and counts its calls.
struct Echo(Arc<AtomicUsize>);

impl Handler for Echo {
    fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            Ok(HttpResponse::json(json!({
                "params": request.validated_params(),
                "body": request.json().ok(),
            })))
        })
    }
}

struct App {
    router: axum::Router,
    calls: Arc<AtomicUsize>,
    hooked: Arc<AtomicUsize>,
}

fn metadata(method: &str, path: &str, tool: Option<&str>) -> RouteMetadata {
    RouteMetadata {
        method: method.to_string(),
        path: path.to_string(),
        handler_name: "handler".to_string(),
        tool: tool.map(|name| ToolInfo::new(name, "A tool.")),
        ..RouteMetadata::default()
    }
}

fn routes() -> Vec<RouteMetadata> {
    let item = json!({"type": "object", "required": ["name"], "properties": {"name": {"type": "string"}}});
    let parameters = json!({
        "type": "object",
        "required": ["id"],
        "properties": {
            "id": {"type": "integer", "source": "path"},
            "q": {"type": "string", "source": "query"}
        }
    });
    vec![
        RouteMetadata {
            request_schema: Some(item),
            ..metadata("POST", "/items", Some("create_item"))
        },
        RouteMetadata {
            parameter_schema: Some(parameters),
            ..metadata("GET", "/items/{id}", Some("get_item"))
        },
        RouteMetadata {
            api_key_auth: Some(ApiKeyConfig::from_keys([KEY])),
            ..metadata("GET", "/secret", Some("read_secret"))
        },
        metadata("GET", "/plain", None),
    ]
}

fn app_of(mcp: Option<McpConfig>, routes: Vec<RouteMetadata>) -> App {
    let calls = Arc::new(AtomicUsize::new(0));
    let hooked = Arc::new(AtomicUsize::new(0));
    let hook = {
        let hooked = Arc::clone(&hooked);
        request_hook("count", move |request| {
            hooked.fetch_add(1, Ordering::SeqCst);
            async move { Ok(HookOutcome::Continue(request)) }
        })
    };
    let config = ServerConfig {
        mcp,
        lifecycle_hooks: Some(Arc::new(LifecycleHooks::builder().pre_handler(hook).build())),
        ..ServerConfig::default()
    };
    build(config, routes, calls, hooked)
}

fn build(config: ServerConfig, routes: Vec<RouteMetadata>, calls: Arc<AtomicUsize>, hooked: Arc<AtomicUsize>) -> App {
    let registry = SchemaRegistry::new();
    let mut builder = RouterBuilder::new(config);
    for metadata in routes {
        let route = Route::from_metadata(metadata.clone(), &registry).expect("a valid route");
        builder
            .route(route, metadata, Arc::new(Echo(Arc::clone(&calls))))
            .expect("a valid path");
    }
    App {
        router: builder.build().expect("the application builds").into_router(),
        calls,
        hooked,
    }
}

fn app() -> App {
    app_of(Some(McpConfig::default()), routes())
}

/// The request of a method, with the headers and the `_meta` of `revision`.
fn rpc(revision: &str, method: &str, mut params: Value) -> Request<Body> {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": revision,
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    let mut request = Request::post("/mcp")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", revision)
        .header("mcp-method", method);
    if let Some(name) = params["name"].as_str() {
        request = request.header("mcp-name", name);
    }
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    request.body(Body::from(body.to_string())).expect("a valid request")
}

async fn send(app: &App, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.router.clone().oneshot(request).await.expect("the router answers");
    let status = response.status();
    let body = response.into_body().collect().await.expect("the body reads").to_bytes();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn result(app: &App, method: &str, params: Value) -> Value {
    let (status, answer) = send(app, rpc(PROTOCOL_REVISION, method, params)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["result"]["resultType"], "complete", "{answer}");
    answer["result"].clone()
}

async fn call(app: &App, name: &str, arguments: Value) -> Value {
    result(app, "tools/call", json!({"name": name, "arguments": arguments})).await
}

#[tokio::test]
async fn without_the_setting_there_is_no_endpoint() {
    let mut disabled = McpConfig::default();
    disabled.enabled = false;
    for mcp in [None, Some(disabled)] {
        let app = app_of(mcp, routes());

        let (status, _) = send(&app, rpc(PROTOCOL_REVISION, "server/discover", json!({}))).await;

        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}

#[tokio::test]
async fn discovery_names_the_server_and_the_revision() {
    let discovered = result(&app(), "server/discover", json!({})).await;

    assert_eq!(discovered["supportedVersions"], json!([PROTOCOL_REVISION]));
    assert_eq!(discovered["capabilities"], json!({"tools": {}}));
    assert_eq!(
        discovered["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "spikard"
    );
}

#[tokio::test]
async fn the_list_has_the_routes_with_tool_metadata() {
    let listed = result(&app(), "tools/list", json!({})).await;

    let names: Vec<_> = listed["tools"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|tool| tool["name"].clone())
        .collect();
    assert_eq!(names, [json!("create_item"), json!("get_item"), json!("read_secret")]);
    assert_eq!(listed["tools"][0]["inputSchema"]["type"], "object");
    assert!(listed.get("nextCursor").is_none());
}

#[tokio::test]
async fn a_long_list_has_pages() {
    let routes = (0..120)
        .map(|index| metadata("GET", &format!("/tool/{index}"), Some(&format!("tool_{index:03}"))))
        .collect();
    let app = app_of(Some(McpConfig::default()), routes);

    let mut names = Vec::new();
    let mut params = json!({});
    let mut pages = 0;
    loop {
        let page = result(&app, "tools/list", params).await;
        pages += 1;
        names.extend(
            page["tools"]
                .as_array()
                .expect("a list")
                .iter()
                .map(|tool| tool["name"].clone()),
        );
        let Some(cursor) = page["nextCursor"].as_str() else {
            break;
        };
        params = json!({"cursor": cursor});
    }

    assert_eq!(pages, 3);
    assert_eq!(names.len(), 120);
    assert_eq!(names[119], "tool_119");
    let (_, answer) = send(&app, rpc(PROTOCOL_REVISION, "tools/list", json!({"cursor": "x"}))).await;
    assert_eq!(answer["error"]["code"], -32602, "{answer}");
}

#[tokio::test]
async fn a_call_runs_the_validator_and_the_hooks_of_the_route() {
    let app = app();

    let called = call(&app, "create_item", json!({"body": {"name": "Ada"}})).await;
    assert_eq!(called["isError"], false, "{called}");
    assert_eq!(called["structuredContent"]["body"], json!({"name": "Ada"}));
    assert_eq!(app.hooked.load(Ordering::SeqCst), 1);

    let refused = call(&app, "create_item", json!({"body": {}})).await;
    assert_eq!(refused["isError"], true, "{refused}");
    assert_eq!(refused["structuredContent"]["code"], "validation_error");
    assert_eq!(app.calls.load(Ordering::SeqCst), 1);
    assert_eq!(app.hooked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_arguments_become_the_path_and_the_query() {
    let app = app();

    let called = call(
        &app,
        "get_item",
        json!({"path": {"id": 7}, "query": {"q": "a b&c=d/%"}}),
    )
    .await;

    assert_eq!(
        called["structuredContent"]["params"],
        json!({"id": 7, "q": "a b&c=d/%"}),
        "{called}"
    );

    let refused = call(&app, "get_item", json!({})).await;
    assert_eq!(refused["structuredContent"]["code"], "validation_error", "{refused}");
}

#[tokio::test]
async fn a_call_needs_the_credentials_of_its_route() {
    let app = app();

    let refused = call(&app, "read_secret", json!({})).await;
    assert_eq!(refused["isError"], true, "{refused}");
    assert_eq!(refused["structuredContent"]["code"], "unauthorized");
    assert_eq!(app.calls.load(Ordering::SeqCst), 0);

    let mut request = rpc(PROTOCOL_REVISION, "tools/call", json!({"name": "read_secret"}));
    request
        .headers_mut()
        .insert("x-api-key", KEY.parse().expect("a header value"));
    let (_, answer) = send(&app, request).await;
    assert_eq!(answer["result"]["isError"], false, "{answer}");
}

#[tokio::test]
async fn a_route_without_tool_metadata_is_an_unknown_tool() {
    let app = app();

    let (status, answer) = send(&app, rpc(PROTOCOL_REVISION, "tools/call", json!({"name": "plain"}))).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(answer["error"]["code"], -32602, "{answer}");
    assert_eq!(app.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn only_the_pinned_revision_is_served() {
    let app = app();
    for revision in ["2025-06-18", "2025-11-25", "2099-01-01"] {
        let (status, answer) = send(&app, rpc(revision, "tools/list", json!({}))).await;

        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        assert_eq!(answer["error"]["code"], -32022, "{answer}");
        assert_eq!(answer["error"]["data"]["requested"], revision);
        assert_eq!(answer["error"]["data"]["supported"], json!([PROTOCOL_REVISION]));
    }

    let post = |body: Value| {
        Request::post("/mcp")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("a valid request")
    };
    let handshake = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": "2025-06-18", "capabilities": {}}});
    let (_, answer) = send(&app, post(handshake)).await;
    assert_eq!(answer["error"]["code"], -32022, "{answer}");

    let bare = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    let (status, answer) = send(&app, post(bare)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(answer["error"]["code"], -32020, "{answer}");
}

#[tokio::test]
async fn a_batch_is_refused_and_runs_no_tool() {
    let app = app();
    // A call that runs when it is sent alone, so only the batch can stop it. ~keep
    let valid = || {
        let mut request = rpc(PROTOCOL_REVISION, "tools/call", json!({"name": "read_secret"}));
        request
            .headers_mut()
            .insert("x-api-key", KEY.parse().expect("a header value"));
        request
    };
    let (_, answer) = send(&app, valid()).await;
    assert_eq!(answer["result"]["isError"], false, "{answer}");
    assert_eq!(app.calls.load(Ordering::SeqCst), 1);

    let (head, body) = valid().into_parts();
    let bytes = body.collect().await.expect("the body reads").to_bytes();
    let one: Value = serde_json::from_slice(&bytes).expect("a JSON message");
    let batch = Request::from_parts(head, Body::from(json!([one]).to_string()));

    let (status, answer) = send(&app, batch).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(answer["error"]["code"], -32600, "{answer}");
    assert_eq!(app.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_page_of_another_origin_is_refused() {
    let mut request = rpc(PROTOCOL_REVISION, "server/discover", json!({}));
    let headers = request.headers_mut();
    headers.insert("host", "localhost".parse().expect("a header value"));
    headers.insert("origin", "https://elsewhere.example".parse().expect("a header value"));

    let (status, _) = send(&app(), request).await;

    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// A tool whose route has `response_schema`. `replacement` is what an `on_response` hook puts in the place of the answer
/// of the handler.
fn app_with_output(response_schema: Value, replacement: Option<fn() -> HttpResponse>) -> App {
    let mut hooks = LifecycleHooks::builder();
    if let Some(replacement) = replacement {
        hooks = hooks.on_response(response_hook("replace", move |response| {
            // The answer of the endpoint passes the hooks too, as a stream. ~keep
            let of_handler = matches!(response.body(), ResponseBody::Json(_));
            let answer = if of_handler { replacement() } else { response };
            async move { Ok(answer) }
        }));
    }
    let config = ServerConfig {
        mcp: Some(McpConfig::default()),
        lifecycle_hooks: Some(Arc::new(hooks.build())),
        ..ServerConfig::default()
    };
    let route = RouteMetadata {
        response_schema: Some(response_schema),
        ..metadata("GET", "/report", Some("report"))
    };
    build(config, vec![route], Arc::default(), Arc::default())
}

fn assert_refused_output(result: &Value) {
    assert_eq!(result["isError"], true, "{result}");
    assert_eq!(
        result["structuredContent"]["code"], "response_validation_failed",
        "{result}"
    );
}

type Replacement = fn() -> HttpResponse;

#[tokio::test]
async fn a_result_has_to_match_the_output_schema() {
    let object = json!({"type": "object", "required": ["name"], "properties": {"name": {"type": "string"}}});
    let array = json!({"type": "array", "items": {"type": "integer"}});

    // The handler answers with `params` and `body`, so it has no `name` and it is not an array. ~keep
    for schema in [object.clone(), array.clone()] {
        let refused = call(&app_with_output(schema, None), "report", json!({})).await;
        assert_refused_output(&refused);
    }

    let cases: [(Value, Replacement, Value); 2] = [
        (
            object.clone(),
            || HttpResponse::json(json!({"name": "Ada"})),
            json!({"name": "Ada"}),
        ),
        (array, || HttpResponse::json(json!([1])), json!({"result": [1]})),
    ];
    for (schema, replacement, expected) in cases {
        let app = app_with_output(schema, Some(replacement));
        let called = call(&app, "report", json!({})).await;
        assert_eq!(called["isError"], false, "{called}");
        assert_eq!(called["structuredContent"], expected, "{called}");
    }

    let replacements: [Replacement; 3] = [
        || HttpResponse::json(json!({"name": 7})),
        || HttpResponse::new(StatusCode::NO_CONTENT),
        || HttpResponse::text("Ada"),
    ];
    for replacement in replacements {
        let app = app_with_output(object.clone(), Some(replacement));
        let refused = call(&app, "report", json!({})).await;
        assert_refused_output(&refused);
    }
}

#[tokio::test]
async fn only_a_valid_notification_is_accepted_without_an_answer() {
    let app = app();
    let post = |body: Value| {
        Request::post("/mcp")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("a valid request")
    };

    let notification = json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {}});
    let (status, _) = send(&app, post(notification)).await;
    assert_eq!(status, StatusCode::ACCEPTED);

    for malformed in [
        json!({"jsonrpc": "2.0"}),
        json!({"jsonrpc": "2.0", "method": 17}),
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": 17}),
    ] {
        let (status, answer) = send(&app, post(malformed)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        assert_eq!(answer["error"]["code"], -32600, "{answer}");
        assert_eq!(answer["id"], Value::Null, "{answer}");
    }
}

/// The key set is never sent, so the authentication of the route does not end before its timeout.
#[cfg(feature = "jwks")]
#[tokio::test]
async fn the_timeout_of_a_route_covers_the_authentication_of_wrong_arguments() {
    use spikard_http::{JwtAlgorithm, JwtConfig, JwtKeySource};

    // `{"alg":"ES256","kid":"key-1"}` with empty claims: enough to make the server ask for the key. ~keep
    const TOKEN: &str = "eyJhbGciOiJFUzI1NiIsImtpZCI6ImtleS0xIn0.e30.c2ln";

    let keys = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let url = format!("http://{}/keys", keys.local_addr().expect("the address"));
    let route = RouteMetadata {
        jwt_auth: Some(JwtConfig {
            key: Some(JwtKeySource::Jwks {
                url,
                cache_ttl_ms: None,
                min_refresh_interval_ms: None,
            }),
            algorithm: JwtAlgorithm::Es256,
            ..JwtConfig::default()
        }),
        request_timeout_secs: Some(1),
        ..metadata("GET", "/slow", Some("slow"))
    };
    let app = app_of(Some(McpConfig::default()), vec![route]);
    let mut request = rpc(
        PROTOCOL_REVISION,
        "tools/call",
        json!({"name": "slow", "arguments": {"unknown": 1}}),
    );
    let token = format!("Bearer {TOKEN}").parse().expect("a header value");
    request.headers_mut().insert("authorization", token);

    let (_, answer) = send(&app, request).await;
    drop(keys);

    assert_eq!(
        answer["result"]["structuredContent"]["code"], "request_timeout",
        "{answer}"
    );
}
