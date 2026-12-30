//! URL-encoded bodies, through both parsers the server has for them.
//!
//! Input: the body.

#![no_main]

use axum::http::{HeaderValue, StatusCode};
use libfuzzer_sys::fuzz_target;
use spikard_fuzz::{FORM, PLAIN, planted_bug, post};

const CONTENT_TYPE: HeaderValue = HeaderValue::from_static("application/x-www-form-urlencoded");

/// Send the body to the form route. A body that it accepts reaches the handler as a JSON object.
fn check_form(body: &[u8]) {
    let exchange = post(FORM, Some(&CONTENT_TYPE), body);
    assert!(
        matches!(exchange.status, StatusCode::OK | StatusCode::BAD_REQUEST),
        "{}",
        exchange.status
    );
    if let Some(received) = exchange.received {
        let form = received.json().expect("a parsed form is JSON");
        assert!(form.is_object(), "a form is an object");
        planted_bug(form.to_string().as_bytes());
    }
}

fuzz_target!(|body: &[u8]| {
    check_form(body);

    let status = post(PLAIN, Some(&CONTENT_TYPE), body).status;
    assert!(matches!(status, StatusCode::OK | StatusCode::BAD_REQUEST), "{status}");
});
