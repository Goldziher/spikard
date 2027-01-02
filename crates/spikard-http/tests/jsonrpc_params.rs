//! JSON-RPC methods receive the `params` of their own call as the request body.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::test_builders::load_fixture;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spikard_core::SchemaValidator;
use spikard_core::router::JsonRpcMethodInfo;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    Handler, HandlerResult, HttpResponse, JsonRpcConfig, Method, ProblemCode, ProblemDetails, RequestData, Route,
    ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tower::ServiceExt;

/// Subtracts the second operand from the first, taking both from the body it receives.
struct SubtractHandler;

impl Handler for SubtractHandler {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let params = request_data.json()?;
            let (minuend, subtrahend) = if params.is_array() {
                (params[0].as_i64(), params[1].as_i64())
            } else {
                (params["minuend"].as_i64(), params["subtrahend"].as_i64())
            };
            match (minuend, subtrahend) {
                (Some(minuend), Some(subtrahend)) => Ok(HttpResponse::json(json!(minuend - subtrahend))),
                _ => Err(spikard_http::Error::BadRequest {
                    detail: format!("no operands in {params}"),
                }),
            }
        })
    }
}

/// Returns the parsed body it receives.
struct EchoHandler;

impl Handler for EchoHandler {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(HttpResponse::json(request_data.json()?.clone())) })
    }
}

/// Returns the parsed body and the raw body it receives.
struct InspectHandler;

impl Handler for InspectHandler {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let raw_body = String::from_utf8_lossy(request_data.body());
            Ok(HttpResponse::json(
                json!({"body": request_data.json()?, "raw_body": raw_body}),
            ))
        })
    }
}

fn rpc_route(method_name: &str, handler: Arc<dyn Handler>) -> (Route, Arc<dyn Handler>) {
    let route = Route {
        method: Method::Post,
        path: format!("/{method_name}"),
        handler_name: method_name.to_string(),
        jsonrpc_method: Some(JsonRpcMethodInfo {
            method_name: method_name.to_string(),
            description: None,
            params_schema: None,
            result_schema: None,
            deprecated: false,
            tags: Vec::new(),
        }),
        ..Default::default()
    };
    (route, handler)
}

/// Returns the dependency `greeting`, or fails when it was not injected.
struct GreetingHandler;

impl Handler for GreetingHandler {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let greeting = request_data
                .dependencies()
                .and_then(|dependencies| dependencies.get::<String>("greeting"))
                .ok_or_else(|| spikard_http::Error::internal("no greeting"))?;
            Ok(HttpResponse::json(json!(*greeting)))
        })
    }
}

/// Fails every call with a problem that it chose.
struct ConflictHandler;

impl Handler for ConflictHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async {
            let problem = ProblemDetails::from_code(ProblemCode::Conflict).with_detail("The order is closed");
            Err(spikard_http::Error::from(problem))
        })
    }
}

/// Answers every call with a 404 response.
struct NotFoundHandler;

impl Handler for NotFoundHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let mut response = HttpResponse::json(json!({"title": "No such order"}));
            *response.status_mut() = StatusCode::NOT_FOUND;
            Ok(response)
        })
    }
}

fn build_router(routes: Vec<(Route, Arc<dyn Handler>)>, config: ServerConfig) -> axum::Router {
    let config = ServerConfig {
        jsonrpc: Some(JsonRpcConfig::default()),
        ..config
    };
    build_router_with_handlers_and_config(routes, config, Vec::new()).expect("router")
}

fn serve(routes: Vec<(Route, Arc<dyn Handler>)>, config: ServerConfig) -> axum_test::TestServer {
    common::problems::server(build_router(routes, config))
}

fn quantity_route() -> (Route, Arc<dyn Handler>) {
    let (mut route, handler) = rpc_route("echo", Arc::new(EchoHandler));
    let schema = json!({
        "type": "object",
        "required": ["quantity"],
        "properties": {"quantity": {"type": "integer", "minimum": 1}}
    });
    route.request_validator = Some(Arc::new(SchemaValidator::new(schema).expect("schema")));
    (route, handler)
}

fn rpc_server() -> axum_test::TestServer {
    let routes = vec![
        rpc_route("subtract", Arc::new(SubtractHandler)),
        rpc_route("echo", Arc::new(EchoHandler)),
        rpc_route("inspect", Arc::new(InspectHandler)),
    ];
    serve(routes, ServerConfig::default())
}

async fn call_rpc(request: &Value) -> Value {
    call(&rpc_server(), request).await
}

async fn call(server: &axum_test::TestServer, request: &Value) -> Value {
    let response = server.post("/rpc").json(request).await;
    assert_eq!(response.status_code(), StatusCode::OK);
    serde_json::from_str(&response.text()).expect("JSON-RPC response")
}

#[tokio::test]
async fn named_params_reach_handler() {
    let response = call_rpc(&json!({
        "jsonrpc": "2.0",
        "method": "subtract",
        "params": {"minuend": 42, "subtrahend": 23},
        "id": 1
    }))
    .await;

    assert_eq!(response, json!({"jsonrpc": "2.0", "result": 19, "id": 1}));
}

#[tokio::test]
async fn positional_params_reach_handler() {
    let response = call_rpc(&json!({
        "jsonrpc": "2.0",
        "method": "subtract",
        "params": [23, 42],
        "id": 2
    }))
    .await;

    assert_eq!(response, json!({"jsonrpc": "2.0", "result": -19, "id": 2}));
}

#[tokio::test]
async fn each_batch_item_gets_its_own_params() {
    let response = call_rpc(&json!([
        {"jsonrpc": "2.0", "method": "subtract", "params": {"minuend": 42, "subtrahend": 23}, "id": 1},
        {"jsonrpc": "2.0", "method": "subtract", "params": [10, 4], "id": 2},
        {"jsonrpc": "2.0", "method": "inspect", "id": 3}
    ]))
    .await;

    assert_eq!(
        response,
        json!([
            {"jsonrpc": "2.0", "result": 19, "id": 1},
            {"jsonrpc": "2.0", "result": 6, "id": 2},
            {"jsonrpc": "2.0", "result": {"body": null, "raw_body": "null"}, "id": 3}
        ])
    );
}

#[tokio::test]
async fn raw_body_matches_params() {
    let response = call_rpc(&json!({
        "jsonrpc": "2.0",
        "method": "inspect",
        "params": ["a", {"b": [1, null]}],
        "id": 1
    }))
    .await;

    assert_eq!(
        response["result"],
        json!({"body": ["a", {"b": [1, null]}], "raw_body": r#"["a",{"b":[1,null]}]"#})
    );
}

#[tokio::test]
async fn absent_params_are_delivered_as_null() {
    let response = call_rpc(&json!({"jsonrpc": "2.0", "method": "inspect", "id": 1})).await;

    assert_eq!(response["result"], json!({"body": null, "raw_body": "null"}));
}

/// The generated e2e harnesses leave JSON-RPC out, so this is where the echo fixtures in
/// `fixtures/jsonrpc.json` run.
#[tokio::test]
async fn echo_fixtures_return_their_params() {
    let fixtures = load_fixture("fixtures/jsonrpc.json").expect("jsonrpc fixtures");
    let fixtures = fixtures.as_array().expect("fixture array");

    for id in [
        "jsonrpc_echo_named_params",
        "jsonrpc_echo_positional_params",
        "jsonrpc_echo_batch_params",
    ] {
        let fixture = fixtures
            .iter()
            .find(|fixture| fixture["id"] == id)
            .unwrap_or_else(|| panic!("fixture {id} is missing"));

        let response = call_rpc(&fixture["http"]["request"]["body"]).await;

        assert_eq!(response, fixture["http"]["expected_response"]["body"], "{id}");
    }
}

#[tokio::test]
async fn params_are_validated_against_the_request_schema() {
    let server = serve(vec![quantity_route()], ServerConfig::default());

    let accepted = call(
        &server,
        &json!({"jsonrpc": "2.0", "method": "echo", "params": {"quantity": 1}, "id": 1}),
    )
    .await;
    assert_eq!(accepted["result"], json!({"quantity": 1}));

    let rejected = call(
        &server,
        &json!([
            {"jsonrpc": "2.0", "method": "echo", "params": {"quantity": 0}, "id": 2},
            {"jsonrpc": "2.0", "method": "echo", "params": [1], "id": 3},
            {"jsonrpc": "2.0", "method": "echo", "id": 4}
        ]),
    )
    .await;
    let rejected = rejected.as_array().expect("batch response");
    assert_eq!(rejected.len(), 3);
    for (response, id) in rejected.iter().zip([2, 3, 4]) {
        assert_eq!(response["id"], id);
        assert_eq!(response["error"]["code"], -32602, "{response}");
        assert!(response.get("result").is_none(), "{response}");
        let problem = &response["error"]["data"];
        assert_eq!(problem["status"], 422, "{response}");
        assert_eq!(problem["code"], "validation_error", "{response}");
        let errors = problem["errors"].as_array().expect("validation errors");
        assert!(!errors.is_empty(), "{response}");
    }
}

/// Sends a JSON-RPC request with an `application/json` content type followed by `second_type`.
async fn call_with_second_content_type(route: (Route, Arc<dyn Handler>), second_type: &str, body: &Value) -> Value {
    let request = Request::builder()
        .method("POST")
        .uri("/rpc")
        .header("content-type", "application/json")
        .header("content-type", second_type)
        .body(Body::from(body.to_string()))
        .expect("request");
    let response = build_router(vec![route], ServerConfig::default())
        .oneshot(request)
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.expect("body").to_bytes();
    serde_json::from_slice(&bytes).expect("JSON-RPC response")
}

#[tokio::test]
async fn params_are_json_whatever_content_type_the_request_repeats() {
    let rejected = call_with_second_content_type(
        quantity_route(),
        "application/grpc",
        &json!({"jsonrpc": "2.0", "method": "echo", "params": {"quantity": 0}, "id": 1}),
    )
    .await;
    assert_eq!(rejected["error"]["code"], -32602, "{rejected}");

    let absent_params = call_with_second_content_type(
        rpc_route("inspect", Arc::new(InspectHandler)),
        "application/x-www-form-urlencoded",
        &json!({"jsonrpc": "2.0", "method": "inspect", "id": 2}),
    )
    .await;
    assert_eq!(absent_params["result"], json!({"body": null, "raw_body": "null"}));
}

#[tokio::test]
async fn the_text_of_a_handler_error_is_the_detail_of_its_problem() {
    let response = call_rpc(&json!({"jsonrpc": "2.0", "method": "subtract", "params": [], "id": 1})).await;

    assert_eq!(response["error"]["code"], -32602);
    assert_eq!(response["error"]["data"]["status"], 400);
    assert_eq!(response["error"]["data"]["code"], "bad_request");
    assert_eq!(response["error"]["data"]["detail"], "no operands in []");
}

#[tokio::test]
async fn route_dependencies_reach_the_method_handler() {
    let (mut route, handler) = rpc_route("greet", Arc::new(GreetingHandler));
    route.handler_dependencies = vec!["greeting".to_string()];
    let config = ServerConfig::builder()
        .provide_value("greeting", "hello".to_string())
        .build()
        .expect("config should build");
    let server = serve(vec![(route, handler)], config);

    let response = call(&server, &json!({"jsonrpc": "2.0", "method": "greet", "id": 1})).await;

    assert_eq!(response, json!({"jsonrpc": "2.0", "result": "hello", "id": 1}));
}

#[tokio::test]
async fn an_error_response_is_not_a_result() {
    let server = serve(
        vec![rpc_route("find", Arc::new(NotFoundHandler))],
        ServerConfig::default(),
    );

    let response = call(&server, &json!({"jsonrpc": "2.0", "method": "find", "id": 1})).await;

    assert!(response.get("result").is_none(), "{response}");
    assert_eq!(response["error"]["code"], -32004);
    assert_eq!(response["error"]["data"]["code"], "not_found");
    assert_eq!(response["error"]["data"]["body"], json!({"title": "No such order"}));
}

#[tokio::test]
async fn a_problem_that_the_handler_chose_is_the_error_data() {
    let server = serve(
        vec![rpc_route("close", Arc::new(ConflictHandler))],
        ServerConfig::default(),
    );

    let response = call(&server, &json!({"jsonrpc": "2.0", "method": "close", "id": 1})).await;

    let problem = &response["error"]["data"];
    assert_eq!(response["error"]["code"], -32000);
    assert_eq!(problem["status"], 409, "{response}");
    assert_eq!(problem["code"], "conflict", "{response}");
    assert_eq!(problem["detail"], "The order is closed", "{response}");
}
