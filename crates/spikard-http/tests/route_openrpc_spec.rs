//! A route may supply a literal `OpenRPC` document via `Route.openrpc_spec`; when it does, that
//! document is what `/openrpc.json` serves, instead of the one derived from the registered
//! JSON-RPC methods. The corpus supplies such documents at
//! `fixtures/openrpc.json` -> `http.handler.middleware.openrpc.spec`, and the spec below is the
//! `openrpc_method_handler_basic` payload verbatim.

#[path = "common/problems.rs"]
mod problems;

use axum::http::StatusCode;
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    Handler, HandlerResult, HttpResponse, JsonRpcConfig, JsonRpcMethodInfo, Method, RequestData, Route, ServerConfig,
};
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

struct OkHandler;

impl Handler for OkHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(HttpResponse::text("ok")) })
    }
}

/// `fixtures/openrpc.json`, id `openrpc_method_handler_basic`, `middleware.openrpc.spec`.
fn supplied_spec() -> Value {
    json!({
        "openrpc": "1.3.2",
        "info": {"title": "Math API", "version": "1.0.0"},
        "methods": [
            {
                "name": "add",
                "params": [
                    {"name": "a", "required": true, "schema": {"type": "integer"}},
                    {"name": "b", "required": true, "schema": {"type": "integer"}}
                ],
                "result": {"name": "sum", "schema": {"type": "integer"}}
            }
        ]
    })
}

/// The route has the method `add`, or for another path the method of that name.
fn rpc_route(path: &str, openrpc_spec: Option<Value>) -> Route {
    let name = path.trim_start_matches('/').to_string();
    Route {
        method: Method::Post,
        path: path.to_string(),
        handler_name: name.clone(),
        expects_json_body: true,
        jsonrpc_method: Some(JsonRpcMethodInfo {
            method_name: name,
            description: Some("Adds two integers".to_string()),
            params_schema: None,
            result_schema: None,
            deprecated: false,
            tags: vec![],
        }),
        openrpc_spec,
        ..Default::default()
    }
}

fn build_router(routes: Vec<Route>) -> Result<axum::Router, spikard_http::BuildError> {
    let config = ServerConfig {
        jsonrpc: Some(JsonRpcConfig::default()),
        ..ServerConfig::default()
    };
    let routes = routes
        .into_iter()
        .map(|route| (route, Arc::new(OkHandler) as Arc<dyn Handler>))
        .collect();
    build_router_with_handlers_and_config(routes, config, Vec::new())
}

async fn fetch_openrpc_document(routes: Vec<Route>) -> Value {
    let server = problems::server(build_router(routes).expect("router"));

    let response = server.get("/openrpc.json").await;
    assert_eq!(response.status_code(), StatusCode::OK);

    serde_json::from_str(&response.text()).expect("openrpc.json body is JSON")
}

#[tokio::test]
async fn route_supplied_openrpc_document_is_served_verbatim() {
    let document = fetch_openrpc_document(vec![rpc_route("/add", Some(supplied_spec()))]).await;

    assert_eq!(
        document,
        supplied_spec(),
        "a route that supplies an OpenRPC document must have that exact document published at \
         /openrpc.json, not a spec re-derived from the registered methods"
    );
}

#[tokio::test]
async fn openrpc_document_is_derived_when_no_route_supplies_one() {
    let document = fetch_openrpc_document(vec![rpc_route("/add", None)]).await;

    assert_eq!(
        document.pointer("/info/title").and_then(Value::as_str),
        Some("Spikard JSON-RPC API"),
        "with no supplied document the derived spec must still be published"
    );
    assert_eq!(
        document.pointer("/methods/0/name").and_then(Value::as_str),
        Some("add"),
        "the derived spec describes the methods registered from route metadata"
    );
    assert_ne!(
        document,
        supplied_spec(),
        "deriving must not accidentally reproduce the supplied document, or the test above proves \
         nothing"
    );
}

/// The supplied document replaces the derived one wholesale — including its `servers` block, which
/// derivation always emits and this document does not carry at all. Asserting the absence pins
/// that the supplied document is served as-is rather than merged into a derived skeleton.
#[tokio::test]
async fn route_supplied_document_is_not_merged_with_derived_fields() {
    let supplied = fetch_openrpc_document(vec![rpc_route("/add", Some(supplied_spec()))]).await;
    let derived = fetch_openrpc_document(vec![rpc_route("/add", None)]).await;

    assert!(
        derived.get("servers").is_some(),
        "derivation is expected to emit a servers block"
    );
    assert!(
        supplied.get("servers").is_none(),
        "the supplied document carries no servers block, so the served document must not have one"
    );
}

#[tokio::test]
async fn two_routes_supplying_the_same_document_agree() {
    let document = fetch_openrpc_document(vec![
        rpc_route("/add", Some(supplied_spec())),
        rpc_route("/add-alias", Some(supplied_spec())),
    ])
    .await;

    assert_eq!(document, supplied_spec());
}

#[test]
fn conflicting_route_supplied_documents_fail_the_router_build() {
    let mut other = supplied_spec();
    other["info"]["title"] = json!("Other API");

    let error = build_router(vec![
        rpc_route("/add", Some(supplied_spec())),
        rpc_route("/add-alias", Some(other)),
    ])
    .expect_err("two routes supplying different OpenRPC documents must not build");

    assert!(
        error.to_string().contains("different OpenRPC spec documents"),
        "the build error must name the conflict; got: {error}"
    );
}

#[tokio::test]
async fn the_derived_document_has_exactly_the_methods_of_the_routes() {
    let http_only = Route {
        path: "/http-only".to_string(),
        ..Route::default()
    };
    let routes = vec![
        rpc_route("/subtract", None),
        http_only,
        rpc_route("/add", None),
        rpc_route("/multiply", None),
    ];
    let registered: BTreeSet<String> = routes
        .iter()
        .filter_map(|route| route.jsonrpc_method.as_ref())
        .map(|method| method.method_name.clone())
        .collect();

    let document = fetch_openrpc_document(routes).await;

    let methods = document["methods"].as_array().expect("a list of methods");
    let listed: BTreeSet<String> = methods
        .iter()
        .map(|method| method["name"].as_str().expect("a name").to_string())
        .collect();
    assert_eq!(listed, registered);
    assert_eq!(methods.len(), registered.len());
}

#[test]
fn a_method_on_two_routes_fails_the_router_build() {
    let mut second = rpc_route("/add-alias", None);
    second.jsonrpc_method = rpc_route("/add", None).jsonrpc_method;

    let error = build_router(vec![rpc_route("/add", None), second]).expect_err("the method is not unique");

    assert!(error.to_string().contains("POST /add"), "{error}");
    assert!(error.to_string().contains("POST /add-alias"), "{error}");
}
