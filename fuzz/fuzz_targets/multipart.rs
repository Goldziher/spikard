//! Multipart bodies, with the boundary in the header and without a `Content-Type`.
//!
//! Input: the boundary, a line feed, then the body.

#![no_main]

use axum::http::{HeaderValue, StatusCode};
use libfuzzer_sys::{Corpus, fuzz_target};
use serde_json::Value;
use spikard_fuzz::{FORM, PLAIN, planted_bug, post, split_line};

fuzz_target!(|data: &[u8]| -> Corpus {
    let (boundary, body) = split_line(data);
    let Ok(content_type) = HeaderValue::from_bytes(&[&b"multipart/form-data; boundary="[..], boundary].concat()) else {
        return Corpus::Reject;
    };
    // Quotes, separators and spaces end a boundary early, so only a plain token must be recognised.
    let is_token = !boundary.is_empty() && boundary.iter().all(u8::is_ascii_alphanumeric);

    for path in [PLAIN, FORM] {
        let exchange = post(path, Some(&content_type), body);
        assert!(
            // Short parts reach the default limit of 100 parts within one input.
            matches!(
                exchange.status,
                StatusCode::OK | StatusCode::BAD_REQUEST | StatusCode::PAYLOAD_TOO_LARGE
            ),
            "{}",
            exchange.status
        );
        if let Some(received) = exchange.received {
            let parsed = received.json();
            // An empty body never reaches the parser on the plain route.
            assert!(
                !is_token || body.is_empty() || parsed.is_ok_and(Value::is_object),
                "{parsed:?}"
            );
            if let Ok(parsed) = parsed {
                planted_bug(parsed.to_string().as_bytes());
            }
        }
        post(path, None, body);
    }
    Corpus::Keep
});
