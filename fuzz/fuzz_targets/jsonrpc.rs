//! JSON-RPC envelopes: any body gets a JSON answer or a client error.
//!
//! Input: the request body.

#![no_main]

use axum::http::{HeaderValue, StatusCode};
use libfuzzer_sys::fuzz_target;
use serde_json::Value;
use spikard_fuzz::{JSON_RPC, planted_bug, post};

const CONTENT_TYPE: HeaderValue = HeaderValue::from_static("application/json");

fuzz_target!(|body: &[u8]| {
    let exchange = post(JSON_RPC, Some(&CONTENT_TYPE), body);
    match exchange.status {
        StatusCode::OK => {
            serde_json::from_slice::<Value>(&exchange.body).expect("the answer is JSON");
            planted_bug(&exchange.body);
        }
        // The body is not UTF-8.
        StatusCode::BAD_REQUEST => assert!(std::str::from_utf8(body).is_err()),
        status => panic!("unexpected status {status}"),
    }
});
