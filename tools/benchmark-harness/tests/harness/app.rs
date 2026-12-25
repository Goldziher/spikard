//! A benchmark app that serves the routes of the workload file by interpreting their handlers.

use std::collections::BTreeMap;
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, Response, header};
use benchmark_harness::template;
use benchmark_harness::workload::{self, Reply, WorkloadSuite};
use serde_json::{Value, json};
use spikard_http::{Handler, HandlerResult, RequestData, Route, RouteMetadata, SchemaRegistry, Server, ServerConfig};
use tokio::net::TcpListener;

/// Changes what the app does, to show that the harness notices.
pub type Fault = fn(&mut workload::Route);

pub fn no_fault(_route: &mut workload::Route) {}

struct Interpreter(workload::Handler);

impl Handler for Interpreter {
    fn call(
        &self,
        _request: Request<Body>,
        data: RequestData,
    ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            if let Some(wait_ms) = self.0.wait_ms {
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            }
            let lookup = |name: &str| part_of(&data, name);
            let (content_type, body) = match &self.0.respond {
                Reply::Text(text) => ("text/plain", template::render_text(text, &lookup).expect("known names")),
                Reply::Json(value) => {
                    let value = template::render(value, &lookup).expect("known names");
                    ("application/json", value.to_string())
                }
            };
            Ok(Response::builder()
                .header(header::CONTENT_TYPE, content_type)
                .body(Body::from(body))
                .expect("a valid response"))
        })
    }
}

/// The part of the request a placeholder names, as the schema of the workload file defines it.
fn part_of(data: &RequestData, name: &str) -> Option<Value> {
    let mut path = name.split('.');
    let root = match path.next()? {
        "query" => {
            return data
                .raw_query_params
                .get(path.next()?)?
                .first()
                .map(|value| json!(value));
        }
        "raw_body" => json!({ "size": data.raw_body.as_ref()?.len() }),
        "params" => data.validated_params.as_deref()?.clone(),
        "body" => data.body.as_ref().clone(),
        _ => return None,
    };
    path.try_fold(root, |value, field| value.get(field).cloned())
}

/// Every field of a route except `id` and `handler` belongs to spikard's `RouteMetadata`.
fn metadata(route: &workload::Route) -> RouteMetadata {
    let mut fields: BTreeMap<String, Value> = route.metadata.clone();
    fields.insert("method".to_string(), json!(route.method));
    fields.insert("path".to_string(), json!(route.path));
    fields.insert("handler_name".to_string(), json!(route.id));
    if let Some(jwt_auth) = &route.jwt_auth {
        fields.insert("jwt_auth".to_string(), json!(jwt_auth));
    }
    serde_json::from_value(json!(fields)).expect("the route has the fields of RouteMetadata")
}

/// Serve every route of the suite on a free port. The server stops with the test's runtime.
pub async fn start(suite: &WorkloadSuite, fault: Fault) -> SocketAddr {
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
    let router = Server::with_handlers(ServerConfig::default(), routes).expect("the routes are valid");

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let address = listener.local_addr().expect("a bound address");
    tokio::spawn(async move { axum::serve(listener, router).await });
    address
}
