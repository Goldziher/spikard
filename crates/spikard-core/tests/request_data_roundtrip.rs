use std::collections::HashMap;

use bytes::Bytes;
use http::{HeaderName, HeaderValue, Method, Uri};
use serde_json::json;
use spikard_core::{RequestData, TraceContext};

const TRACEPARENT: &str = "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01";

fn make_request_data() -> RequestData {
    RequestData::builder(Method::POST, Uri::from_static("/widgets/42"))
        .path_params(HashMap::from([("id".to_string(), "42".to_string())]))
        .query(
            json!({"page": 3, "filter": "active"}),
            HashMap::from([
                ("page".to_string(), vec!["3".to_string()]),
                ("filter".to_string(), vec!["active".to_string()]),
            ]),
        )
        .body(Bytes::from_static(b"{\"name\":\"spikard\",\"active\":true}"))
        .header(
            HeaderName::from_static("content-type"),
            HeaderValue::from_static("application/json"),
        )
        .header(
            HeaderName::from_static("x-request-id"),
            HeaderValue::from_static("req-123"),
        )
        .cookies(HashMap::from([("session".to_string(), "abc123".to_string())]))
        .trace_context(TraceContext::parse(TRACEPARENT, Some("vendor=1")).expect("a valid header"))
        .build()
}

/// The JSON that the generated bindings read for [`make_request_data`].
fn expected_wire() -> serde_json::Value {
    json!({
        "path_params": {"id": "42"},
        "query_params": {"page": 3, "filter": "active"},
        "validated_params": null,
        "raw_query_params": {"page": ["3"], "filter": ["active"]},
        "body": {"name": "spikard", "active": true},
        "raw_body": b"{\"name\":\"spikard\",\"active\":true}".to_vec(),
        "headers": {"content-type": "application/json", "x-request-id": "req-123"},
        "headers_multi": {"content-type": ["application/json"], "x-request-id": ["req-123"]},
        "cookies": {"session": "abc123"},
        "method": "POST",
        "path": "/widgets/42",
        "claims": null,
        "request_id": null,
        "trace_context": {
            "trace_id": "0af7651916cd43dd8448eb211c80319c",
            "span_id": "b7ad6b7169203331",
            "parent_span_id": null,
            "sampled": true,
            "tracestate": "vendor=1",
            "traceparent": TRACEPARENT,
        },
    })
}

#[test]
fn the_wire_json_has_the_documented_keys() {
    let wire = serde_json::to_value(make_request_data()).expect("serialize");

    assert_eq!(wire, expected_wire());
}

#[test]
fn request_data_serialization_roundtrip() {
    let original = make_request_data();

    let json = serde_json::to_string(&original).expect("serialize");
    let decoded: RequestData = serde_json::from_str(&json).expect("deserialize");

    assert_eq!(original.path_params(), decoded.path_params());
    assert_eq!(original.query(), decoded.query());
    assert_eq!(original.raw_query(), decoded.raw_query());
    assert_eq!(original.json(), decoded.json());
    assert_eq!(original.body(), decoded.body());
    assert_eq!(original.headers(), decoded.headers());
    assert_eq!(original.cookies(), decoded.cookies());
    assert_eq!(original.method(), decoded.method());
    assert_eq!(original.path(), decoded.path());
    assert_eq!(original.trace_context(), decoded.trace_context());
}

#[test]
fn request_data_clone_shares_its_backing() {
    let request = make_request_data();
    let clone = request.clone();

    assert!(std::ptr::eq(request.path_params(), clone.path_params()));
    assert!(std::ptr::eq(request.headers(), clone.headers()));
    assert!(std::ptr::eq(request.cookies(), clone.cookies()));
    assert!(std::ptr::eq(request.raw_query(), clone.raw_query()));
    assert!(std::ptr::eq(request.body().as_ptr(), clone.body().as_ptr()));
}
