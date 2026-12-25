//! JSON-RPC methods receive the `params` of their own call as the request body.

mod common;

use axum::body::Body;
use axum::http::{Request, Response, StatusCode};
use common::test_builders::load_fixture;
use serde_json::{Value, json};
use spikard_core::router::JsonRpcMethodInfo;
use spikard_http::server::build_router_with_handlers_and_config;
use spikard_http::{Handler, HandlerResult, JsonRpcConfig, Method, RequestData, Route, ServerConfig};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

fn json_response(value: &Value) -> Response<Body> {
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/json")
        .body(Body::from(value.to_string()))
        .expect("response builder")
}

/// Subtracts the second operand from the first, taking both from the body it receives.
struct SubtractHandler;

impl Handler for SubtractHandler {
    fn call(
        &self,
        _request: Request<Body>,
        request_data: RequestData,
    ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let params = &request_data.body;
            let (minuend, subtrahend) = if params.is_array() {
                (params[0].as_i64(), params[1].as_i64())
            } else {
                (params["minuend"].as_i64(), params["subtrahend"].as_i64())
            };
            match (minuend, subtrahend) {
                (Some(minuend), Some(subtrahend)) => Ok(json_response(&json!(minuend - subtrahend))),
                _ => Err((StatusCode::BAD_REQUEST, format!("no operands in {params}"))),
            }
        })
    }
}

/// Returns the parsed body and the raw body it receives.
struct EchoParamsHandler;

impl Handler for EchoParamsHandler {
    fn call(
        &self,
        _request: Request<Body>,
        request_data: RequestData,
    ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let raw_body = request_data
                .raw_body
                .as_ref()
                .map(|bytes| String::from_utf8_lossy(bytes).into_owned());
            Ok(json_response(
                &json!({"body": &*request_data.body, "raw_body": raw_body}),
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

fn rpc_server() -> axum_test::TestServer {
    let routes = vec![
        rpc_route("subtract", Arc::new(SubtractHandler)),
        rpc_route("echo", Arc::new(EchoParamsHandler)),
    ];
    let config = ServerConfig {
        jsonrpc: Some(JsonRpcConfig::default()),
        ..Default::default()
    };
    let router = build_router_with_handlers_and_config(routes, config, Vec::new()).expect("router");
    axum_test::TestServer::new(router)
}

async fn call_rpc(request: &Value) -> Value {
    let response = rpc_server().post("/rpc").json(request).await;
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
        {"jsonrpc": "2.0", "method": "echo", "id": 3}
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
        "method": "echo",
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
    let response = call_rpc(&json!({"jsonrpc": "2.0", "method": "echo", "id": 1})).await;

    assert_eq!(response["result"], json!({"body": null, "raw_body": "null"}));
}

/// The generated e2e harnesses answer with the expected body, so this is where the results in
/// `fixtures/jsonrpc.json` are computed from the params.
#[tokio::test]
async fn subtract_fixtures_are_computed_from_params() {
    let fixtures = load_fixture("fixtures/jsonrpc.json").expect("jsonrpc fixtures");
    let fixtures = fixtures.as_array().expect("fixture array");

    for id in [
        "jsonrpc_subtract_named",
        "jsonrpc_subtract_positional",
        "jsonrpc_subtract_batch",
    ] {
        let fixture = fixtures
            .iter()
            .find(|fixture| fixture["id"] == id)
            .unwrap_or_else(|| panic!("fixture {id} is missing"));

        let response = call_rpc(&fixture["http"]["request"]["body"]).await;

        assert_eq!(response, fixture["http"]["expected_response"]["body"], "{id}");
    }
}
