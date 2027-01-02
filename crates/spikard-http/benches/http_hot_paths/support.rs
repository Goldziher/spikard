//! In-process requests against a router whose handler reports what it was given.

use crate::counting;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use axum::http::response::Parts;
use bytes::Bytes;
use criterion::measurement::WallTime;
use criterion::{BatchSize, BenchmarkGroup, BenchmarkId};
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{Handler, HandlerResult, HttpResponse, RequestData, Route, ServerConfig};
use std::future::Future;
use std::hint::black_box;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use tokio::runtime::{Builder, Runtime};
use tower::ServiceExt;

pub const KB: usize = 1_024;

/// Answers with a fixed body and keeps the first request it sees, which is the one the benchmark
/// checks before timing. Later calls only drop their input.
pub struct RecordingHandler {
    reply: Bytes,
    first: OnceLock<RequestData>,
}

impl RecordingHandler {
    pub fn new(reply: impl Into<Bytes>) -> Self {
        Self {
            reply: reply.into(),
            first: OnceLock::new(),
        }
    }

    pub fn first_request(&self) -> &RequestData {
        self.first.get().expect("no request reached the handler")
    }
}

impl Handler for RecordingHandler {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let request_data = black_box(request_data);
            if self.first.get().is_none() {
                self.first.get_or_init(|| request_data);
            }
            Ok(HttpResponse::bytes(self.reply.clone()))
        })
    }
}

/// One thread, so a thread-local cache in the server sees every request.
pub fn runtime() -> Runtime {
    Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the benchmark runtime starts")
}

pub fn build_router(routes: Vec<(Route, Arc<RecordingHandler>)>) -> Router {
    let routes = routes
        .into_iter()
        .map(|(route, handler)| (route, handler as Arc<dyn Handler>))
        .collect();
    build_router_with_handlers_and_config(routes, ServerConfig::default(), Vec::new())
        .expect("the benchmark routes are valid")
}

/// A router with this route only, and the handler behind it.
pub fn single_route(route: Route) -> (Router, Arc<RecordingHandler>) {
    let handler = Arc::new(RecordingHandler::new("ok"));
    (build_router(vec![(route, Arc::clone(&handler))]), handler)
}

/// Reads the whole response, because the server compresses a body only while it is read.
async fn exchange(router: Router, request: Request<Body>) -> (Parts, Bytes) {
    let response = router.oneshot(request).await.expect("the router is infallible");
    let (parts, body) = response.into_parts();
    let body = to_bytes(body, usize::MAX).await.expect("the response body is buffered");
    (parts, body)
}

pub fn send(runtime: &Runtime, router: &Router, request: Request<Body>) -> (Parts, Bytes) {
    runtime.block_on(exchange(router.clone(), request))
}

/// Times one request. `make_request` gets a number that never repeats within the benchmark; sequence 0
/// is left to the check that runs before it.
pub fn bench_requests(
    group: &mut BenchmarkGroup<'_, WallTime>,
    runtime: &Runtime,
    id: BenchmarkId,
    router: &Router,
    mut make_request: impl FnMut(usize) -> Request<Body>,
) {
    let mut sequence = 0;
    group.bench_function(id, |bencher| {
        let next_request = || {
            sequence += 1;
            (router.clone(), make_request(sequence))
        };
        if counting::enabled() {
            counting::count(bencher, next_request, |inputs| {
                runtime.block_on(async {
                    for (router, request) in inputs {
                        black_box(exchange(router, request).await);
                    }
                });
            });
        } else {
            bencher.to_async(runtime).iter_batched(
                next_request,
                |(router, request)| exchange(router, request),
                BatchSize::SmallInput,
            );
        }
    });
}

/// A JSON object that serializes to at least `min_bytes`, and to little more.
pub fn json_document(seed: usize, min_bytes: usize) -> Value {
    let mut items = Vec::new();
    let mut item_bytes = 0;
    while item_bytes < min_bytes {
        let item = json!({
            "sku": format!("SKU-{seed}-{}", items.len()),
            "quantity": items.len() + 1,
            "price": 19.99,
            "in_stock": true
        });
        item_bytes += item.to_string().len();
        items.push(item);
    }
    json!({ "id": seed, "items": items })
}
