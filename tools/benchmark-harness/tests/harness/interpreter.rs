//! The routes of the workload file as a spikard server that interprets their handlers.
//!
//! The tests run it in process, and `examples/reference_app.rs` as an app of its own.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use axum::http::HeaderValue;
use axum::http::header::CONTENT_TYPE;
use benchmark_harness::template;
use benchmark_harness::workload::{self, Reply, WorkloadSuite};
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    Handler, HandlerResult, HttpResponse, RequestData, Route, RouteMetadata, SchemaRegistry, ServerConfig,
};

/// Changes what the app does, to show that the harness notices.
pub type Fault = fn(&mut workload::Route);

struct Interpreter(workload::Handler);

impl Handler for Interpreter {
    fn call(&self, data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            if let Some(wait_ms) = self.0.wait_ms {
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            }
            let lookup = |name: &str| part_of(&data, name);
            Ok(match &self.0.respond {
                Reply::Text(text) => HttpResponse::text(template::render_text(text, &lookup).expect("known names"))
                    .with_header(CONTENT_TYPE, HeaderValue::from_static("text/plain")),
                Reply::Json(value) => HttpResponse::json(template::render(value, &lookup).expect("known names")),
            })
        })
    }
}

/// The part of the request a placeholder names, as the schema of the workload file defines it.
fn part_of(data: &RequestData, name: &str) -> Option<Value> {
    let mut path = name.split('.');
    let root = match path.next()? {
        // The server fills `raw_query_params` only for routes with a parameter validator.
        "query" => data.query().clone(),
        "raw_body" if data.body().is_empty() => return None,
        "raw_body" => json!({ "size": data.body().len() }),
        "params" => data.validated_params()?.clone(),
        "body" => data.json().ok()?.clone(),
        _ => return None,
    };
    path.try_fold(root, |value, field| value.get(field).cloned())
}

/// Every field of a route except `id` and `handler` belongs to spikard's `RouteMetadata`, and
/// `jwt_auth` holds the secret in the short form that the workload schema defines.
fn metadata(route: &workload::Route) -> RouteMetadata {
    let mut fields: BTreeMap<String, Value> = route.metadata.clone();
    fields.insert("method".to_string(), json!(route.method));
    fields.insert("path".to_string(), json!(route.path));
    fields.insert("handler_name".to_string(), json!(route.id));
    if let Some(jwt_auth) = &route.jwt_auth {
        fields.insert(
            "jwt_auth".to_string(),
            json!({
                "algorithm": jwt_auth.algorithm,
                "key": { "type": "secret", "secret": jwt_auth.secret },
            }),
        );
    }
    serde_json::from_value(json!(fields)).expect("the route has the fields of RouteMetadata")
}

/// Every route of the suite.
pub fn router(suite: &WorkloadSuite, fault: Fault) -> axum::Router {
    let registry = SchemaRegistry::new();
    let routes = suite
        .routes
        .iter()
        .map(|route| {
            let mut route = route.clone();
            fault(&mut route);
            let handler: Arc<dyn Handler> = Arc::new(Interpreter(route.handler.clone()));
            let route = Route::from_metadata(metadata(&route), &registry).expect("the route is valid");
            (route, handler)
        })
        .collect();
    // The upload of `multipart-1mb` is over the default body limit of 1 MiB. ~keep
    let config = ServerConfig {
        max_body_size: Some(2 * 1024 * 1024),
        ..ServerConfig::default()
    };
    build_router_with_handlers_and_config(routes, config, Vec::new()).expect("the routes are valid")
}
