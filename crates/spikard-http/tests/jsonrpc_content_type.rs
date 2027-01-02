//! The JSON-RPC endpoint takes a request with a JSON content type only.
//!
//! The case with a `probe` in `fixtures/jsonrpc.json` runs here.

use axum::body::{Body, to_bytes};
use axum::http::header::CONTENT_TYPE;
use axum::http::{Request, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use spikard_core::router::JsonRpcMethodInfo;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    CONTENT_TYPE_PROBLEM_JSON, Handler, HandlerResult, HttpResponse, JsonRpcConfig, Method, RequestData, Route,
    ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tower::ServiceExt;

const FIXTURES: &str = include_str!("../../../fixtures/jsonrpc.json");

#[derive(Deserialize)]
struct Case {
    id: String,
    probe: Option<Probe>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Probe {
    ContentType { requests: Vec<Exchange> },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Exchange {
    /// `None` sends no `Content-Type` header
    content_type: Option<String>,
    status: u16,
}

/// Counts its calls.
struct Counting(Arc<AtomicUsize>);

impl Handler for Counting {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(HttpResponse::json(json!("pong"))) })
    }
}

fn router(calls: Arc<AtomicUsize>) -> axum::Router {
    let route = Route {
        method: Method::Post,
        path: "/ping".to_string(),
        handler_name: "ping".to_string(),
        jsonrpc_method: Some(JsonRpcMethodInfo {
            method_name: "ping".to_string(),
            description: None,
            params_schema: None,
            result_schema: None,
            deprecated: false,
            tags: Vec::new(),
        }),
        ..Default::default()
    };
    let config = ServerConfig {
        jsonrpc: Some(JsonRpcConfig::default()),
        ..ServerConfig::default()
    };
    build_router_with_handlers_and_config(
        vec![(route, Arc::new(Counting(calls)) as Arc<dyn Handler>)],
        config,
        Vec::new(),
    )
    .expect("router")
}

#[tokio::test]
async fn the_content_type_of_a_call_has_to_be_json() {
    let cases: Vec<Case> = serde_json::from_str(FIXTURES).expect("valid fixtures");
    let probes: Vec<(String, Probe)> = cases
        .into_iter()
        .filter_map(|case| Some((case.id, case.probe?)))
        .collect();
    assert!(!probes.is_empty(), "the fixtures have a case with a probe");

    for (id, Probe::ContentType { requests }) in probes {
        for exchange in requests {
            let calls = Arc::new(AtomicUsize::new(0));
            let mut request = Request::post("/rpc");
            if let Some(content_type) = &exchange.content_type {
                request = request.header(CONTENT_TYPE, content_type.as_str());
            }
            let request = request
                .body(Body::from(r#"{"jsonrpc":"2.0","method":"ping","id":1}"#))
                .expect("request");

            let response = router(Arc::clone(&calls)).oneshot(request).await.expect("infallible");

            let label = format!("{id}: {:?}", exchange.content_type);
            assert_eq!(response.status().as_u16(), exchange.status, "{label}");
            let accepted = response.status() == StatusCode::OK;
            assert_eq!(calls.load(Ordering::SeqCst), usize::from(accepted), "{label}");
            if !accepted {
                assert_eq!(response.headers()[CONTENT_TYPE], CONTENT_TYPE_PROBLEM_JSON, "{label}");
                let body = to_bytes(response.into_body(), usize::MAX).await.expect("body");
                let problem: Value = serde_json::from_slice(&body).expect("a problem document");
                assert_eq!(problem["code"], "unsupported_media_type", "{label}");
            }
        }
    }
}
