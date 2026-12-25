//! Building `RequestData` from headers, cookies and the query string.
//!
//! Subtract `extract/none/0`, the same request with nothing to extract, to get the cost of each.

use crate::support::{bench_requests, runtime, send, single_route};
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use criterion::{BenchmarkId, Criterion};
use serde_json::json;
use spikard_http::{RequestData, Route};

const PATH: &str = "/extract";

struct Case {
    label: &'static str,
    count: usize,
    request: fn(count: usize, sequence: usize) -> Request<Body>,
    /// Checks the data extracted from the request with sequence number 0.
    check: fn(&RequestData, count: usize),
}

const CASES: [Case; 8] = [
    Case::new("none", 0, headers_request, check_headers),
    Case::new("headers", 5, headers_request, check_headers),
    Case::new("headers", 20, headers_request, check_headers),
    Case::new("headers", 50, headers_request, check_headers),
    Case::new("cookies", 5, cookies_request, check_cookies),
    Case::new("cookies", 20, cookies_request, check_cookies),
    Case::new("query", 3, query_request, check_query),
    Case::new("query", 15, query_request, check_query),
];

impl Case {
    const fn new(
        label: &'static str,
        count: usize,
        request: fn(usize, usize) -> Request<Body>,
        check: fn(&RequestData, usize),
    ) -> Self {
        Self {
            label,
            count,
            request,
            check,
        }
    }
}

fn headers_request(count: usize, sequence: usize) -> Request<Body> {
    (0..count)
        .fold(Request::builder().uri(PATH), |builder, index| {
            builder.header(format!("x-bench-{index}"), format!("value-{sequence}-{index}"))
        })
        .body(Body::empty())
        .expect("the benchmark request is valid")
}

fn check_headers(data: &RequestData, count: usize) {
    assert_eq!(data.headers.len(), count);
    for index in 0..count {
        assert_eq!(data.headers[&format!("x-bench-{index}")], format!("value-0-{index}"));
    }
}

fn cookies_request(count: usize, sequence: usize) -> Request<Body> {
    let cookies: Vec<String> = (0..count)
        .map(|index| format!("cookie-{index}=value-{sequence}-{index}"))
        .collect();
    Request::builder()
        .uri(PATH)
        .header(header::COOKIE, cookies.join("; "))
        .body(Body::empty())
        .expect("the benchmark request is valid")
}

fn check_cookies(data: &RequestData, count: usize) {
    assert_eq!(data.cookies.len(), count);
    for index in 0..count {
        assert_eq!(data.cookies[&format!("cookie-{index}")], format!("value-0-{index}"));
    }
}

/// Alternates numbers, which are converted, with text that needs percent-decoding.
fn query_request(count: usize, sequence: usize) -> Request<Body> {
    let pairs: Vec<String> = (0..count)
        .map(|index| {
            if index % 2 == 0 {
                format!("p{index}={}", sequence + index)
            } else {
                format!("p{index}=value%20{sequence}+{index}")
            }
        })
        .collect();
    Request::builder()
        .uri(format!("{PATH}?{}", pairs.join("&")))
        .body(Body::empty())
        .expect("the benchmark request is valid")
}

fn check_query(data: &RequestData, count: usize) {
    assert_eq!(data.query_params.as_object().map(serde_json::Map::len), Some(count));
    for index in 0..count {
        let expected = if index % 2 == 0 {
            json!(index)
        } else {
            json!(format!("value 0 {index}"))
        };
        assert_eq!(data.query_params[format!("p{index}")], expected);
    }
}

pub fn benches(criterion: &mut Criterion) {
    let runtime = runtime();
    let mut group = criterion.benchmark_group("extract");

    for case in CASES {
        let (router, handler) = single_route(Route {
            path: PATH.to_string(),
            handler_name: "extract".to_string(),
            ..Route::default()
        });
        let make_request = |sequence| (case.request)(case.count, sequence);

        let (parts, _) = send(&runtime, &router, make_request(0));
        assert_eq!(parts.status, StatusCode::OK);
        (case.check)(handler.first_request(), case.count);

        let id = BenchmarkId::new(case.label, case.count);
        bench_requests(&mut group, &runtime, id, &router, make_request);
    }

    group.finish();
}
