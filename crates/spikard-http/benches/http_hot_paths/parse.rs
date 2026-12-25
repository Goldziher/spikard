//! Form bodies, through each of the two parsers the server has.
//!
//! A `form_route` declares file parameters, so the content-type middleware parses its body. A
//! `plain_route` declares nothing, and the validating handler parses the body with different code.

use crate::support::{KB, bench_requests, runtime, send, single_route};
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use criterion::{BenchmarkId, Criterion};
use serde_json::{Value, json};
use spikard_http::{Method, Route};

const PATH: &str = "/parse";
const BOUNDARY: &str = "spikard-bench-boundary";
const URLENCODED: &str = "application/x-www-form-urlencoded";
const FIELD_COUNT: usize = 10;

struct Case {
    label: &'static str,
    form_route: bool,
    request: fn(sequence: usize) -> Request<Body>,
    /// Checks the body parsed from the request with sequence number 0.
    check: fn(&Value),
}

const CASES: [Case; 7] = [
    Case::new("urlencoded_10_fields", true, fields_request, check_fields),
    Case::new("urlencoded_10_fields", false, fields_request, check_fields),
    Case::new("urlencoded_nested", true, nested_request, check_nested),
    Case::new("multipart_1kb", true, small_upload, check_small_upload),
    Case::new("multipart_1kb", false, small_upload, check_small_upload),
    Case::new("multipart_100kb", true, large_upload, check_large_upload),
    Case::new("multipart_100kb", false, large_upload, check_large_upload),
];

impl Case {
    const fn new(
        label: &'static str,
        form_route: bool,
        request: fn(usize) -> Request<Body>,
        check: fn(&Value),
    ) -> Self {
        Self {
            label,
            form_route,
            request,
            check,
        }
    }

    fn route(&self) -> Route {
        Route {
            method: Method::Post,
            path: PATH.to_string(),
            handler_name: "parse".to_string(),
            file_params: self.form_route.then(|| json!({})),
            ..Route::default()
        }
    }

    fn id(&self) -> BenchmarkId {
        BenchmarkId::new(self.label, if self.form_route { "form_route" } else { "plain_route" })
    }
}

fn post(content_type: &str, body: String) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(PATH)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .expect("the benchmark request is valid")
}

fn fields_request(sequence: usize) -> Request<Body> {
    let pairs: Vec<String> = (0..FIELD_COUNT)
        .map(|index| format!("field_{index}=value+{sequence}%2F{index}"))
        .collect();
    post(URLENCODED, pairs.join("&"))
}

fn check_fields(body: &Value) {
    assert_eq!(body.as_object().map(serde_json::Map::len), Some(FIELD_COUNT));
    for index in 0..FIELD_COUNT {
        assert_eq!(body[format!("field_{index}")], format!("value 0/{index}"));
    }
}

fn nested_request(sequence: usize) -> Request<Body> {
    let body =
        format!("profile[name]=name-{sequence}&profile[city]=city-{sequence}&tags[]=tag-{sequence}&tags[]=sale&age=30");
    post(URLENCODED, body)
}

fn check_nested(body: &Value) {
    assert_eq!(
        *body,
        json!({
            "profile": { "name": "name-0", "city": "city-0" },
            "tags": ["tag-0", "sale"],
            "age": 30
        })
    );
}

fn upload_request(sequence: usize, file_bytes: usize) -> Request<Body> {
    let body = format!(
        "--{BOUNDARY}\r\n\
         Content-Disposition: form-data; name=\"title\"\r\n\r\n\
         title-{sequence}\r\n\
         --{BOUNDARY}\r\n\
         Content-Disposition: form-data; name=\"upload\"; filename=\"upload-{sequence}.txt\"\r\n\
         Content-Type: text/plain\r\n\r\n\
         {}\r\n\
         --{BOUNDARY}--\r\n",
        "x".repeat(file_bytes)
    );
    post(&format!("multipart/form-data; boundary={BOUNDARY}"), body)
}

fn check_upload(body: &Value, file_bytes: usize) {
    assert_eq!(body["title"], "title-0");
    assert_eq!(body["upload"]["filename"], "upload-0.txt");
    assert_eq!(body["upload"]["size"], file_bytes);
    assert_eq!(body["upload"]["content"].as_str().map(str::len), Some(file_bytes));
}

fn small_upload(sequence: usize) -> Request<Body> {
    upload_request(sequence, KB)
}

fn check_small_upload(body: &Value) {
    check_upload(body, KB);
}

fn large_upload(sequence: usize) -> Request<Body> {
    upload_request(sequence, 100 * KB)
}

fn check_large_upload(body: &Value) {
    check_upload(body, 100 * KB);
}

pub fn benches(criterion: &mut Criterion) {
    let runtime = runtime();
    let mut group = criterion.benchmark_group("parse");

    for case in CASES {
        let (router, handler) = single_route(case.route());

        let (parts, reply) = send(&runtime, &router, (case.request)(0));
        assert_eq!(parts.status, StatusCode::OK, "the server answered {reply:?}");
        (case.check)(handler.first_request().json().expect("the body is parsed"));

        bench_requests(&mut group, &runtime, case.id(), &router, case.request);
    }

    group.finish();
}
