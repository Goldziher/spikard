//! `RequestData` and `Response` as JSON, the form in which they cross into a binding.

use crate::counting;
use crate::support::{KB, json_document, runtime, send, single_route};
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use criterion::{BenchmarkId, Criterion};
use serde::Serialize;
use serde_json::{Value, json};
use spikard_http::{Method, RequestData, Response, Route};
use std::hint::black_box;
use tokio::runtime::Runtime;

const POOL_SIZE: usize = 16;
const PATH: &str = "/serialize";
const SIZES: [(&str, usize); 2] = [("1kb", KB), ("100kb", 100 * KB)];

fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("the benchmark input serializes")
}

fn parse(text: &str) -> Value {
    serde_json::from_str(text).expect("the serialized input is valid JSON")
}

/// The data a handler receives for a JSON request, taken from the server rather than put together
/// here, so its fields are filled the way a real request fills them.
fn request_data(runtime: &Runtime, seed: usize, document: Option<&Value>) -> RequestData {
    let (router, handler) = single_route(Route {
        method: if document.is_some() { Method::Post } else { Method::Get },
        path: PATH.to_string(),
        handler_name: "serialize".to_string(),
        ..Route::default()
    });
    let request = Request::builder()
        .method(if document.is_some() { "POST" } else { "GET" })
        .uri(format!("{PATH}?page={seed}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-request-id", format!("request-{seed}"))
        .body(document.map_or_else(Body::empty, |document| Body::from(document.to_string())))
        .expect("the benchmark request is valid");
    let (parts, _) = send(runtime, &router, request);
    assert_eq!(parts.status, StatusCode::OK);
    handler.first_request().clone()
}

fn response(seed: usize, document: Value) -> Response {
    let mut response = Response::with_status(Some(document), 201);
    response.set_header("location".to_string(), format!("/orders/{seed}"));
    response
}

pub fn benches(criterion: &mut Criterion) {
    let runtime = runtime();
    let mut group = criterion.benchmark_group("serialize");

    let requests: Vec<RequestData> = (0..POOL_SIZE).map(|seed| request_data(&runtime, seed, None)).collect();
    let serialized = parse(&to_json(&requests[1]));
    assert_eq!(serialized["query_params"], json!({ "page": 1 }));
    assert_eq!(serialized["headers"]["x-request-id"], "request-1");
    assert_eq!(serialized["raw_body"], Value::Null);
    let mut request_cycle = requests.iter().cycle();
    group.bench_function(BenchmarkId::new("request_data", "no_body"), |bencher| {
        counting::iter(bencher, || {
            request_cycle.next().map(|request| to_json(black_box(request)))
        });
    });

    for (label, min_bytes) in SIZES {
        let documents: Vec<Value> = (0..POOL_SIZE).map(|seed| json_document(seed, min_bytes)).collect();

        let requests: Vec<RequestData> = documents
            .iter()
            .enumerate()
            .map(|(seed, document)| request_data(&runtime, seed, Some(document)))
            .collect();
        let serialized = parse(&to_json(&requests[1]));
        assert_eq!(serialized["body"], documents[1]);
        assert_eq!(
            serialized["raw_body"].as_array().map(Vec::len),
            Some(documents[1].to_string().len())
        );
        let mut request_cycle = requests.iter().cycle();
        group.bench_function(BenchmarkId::new("request_data", label), |bencher| {
            counting::iter(bencher, || {
                request_cycle.next().map(|request| to_json(black_box(request)))
            });
        });

        let responses: Vec<Response> = documents
            .iter()
            .enumerate()
            .map(|(seed, document)| response(seed, document.clone()))
            .collect();
        assert_eq!(
            parse(&to_json(&responses[1])),
            json!({ "content": documents[1], "status_code": 201, "headers": { "location": "/orders/1" } })
        );
        let mut response_cycle = responses.iter().cycle();
        group.bench_function(BenchmarkId::new("response", label), |bencher| {
            counting::iter(bencher, || {
                response_cycle.next().map(|response| to_json(black_box(response)))
            });
        });
    }

    group.finish();
}
