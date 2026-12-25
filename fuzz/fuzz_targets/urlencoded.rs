//! URL-encoded bodies, through both parsers the server has for them.
//!
//! Input: the body.

#![no_main]

use axum::http::{HeaderValue, StatusCode};
use libfuzzer_sys::fuzz_target;
use spikard_fuzz::{FORM, PLAIN, planted_bug, post};
use std::collections::BTreeSet;

const CONTENT_TYPE: HeaderValue = HeaderValue::from_static("application/x-www-form-urlencoded");

/// The field names the handler receives from the form route, or `None` when the body is rejected.
fn form_fields(body: &[u8]) -> Option<BTreeSet<String>> {
    let exchange = post(FORM, Some(&CONTENT_TYPE), body);
    assert!(
        matches!(exchange.status, StatusCode::OK | StatusCode::BAD_REQUEST),
        "{}",
        exchange.status
    );
    let received = exchange.received?;
    let form = received.json().expect("a parsed form is JSON");
    planted_bug(form.to_string().as_bytes());
    let fields = form.as_object().expect("a form is an object");
    Some(fields.keys().cloned().collect())
}

fuzz_target!(|body: &[u8]| {
    // The second request is answered from the middleware's cache, which must not change the result.
    assert_eq!(form_fields(body), form_fields(body));

    let status = post(PLAIN, Some(&CONTENT_TYPE), body).status;
    assert!(matches!(status, StatusCode::OK | StatusCode::BAD_REQUEST), "{status}");
});
