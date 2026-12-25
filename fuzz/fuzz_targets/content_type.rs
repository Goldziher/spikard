//! Content-Type parsing: any header picks a body parser or is answered with a client error.
//!
//! Input: the value of the `Content-Type` header, a line feed, then the body.

#![no_main]

use axum::http::{HeaderValue, StatusCode};
use libfuzzer_sys::{Corpus, fuzz_target};
use spikard_fuzz::{FORM, JSON, PLAIN, planted_bug, post, split_line};

fuzz_target!(|data: &[u8]| -> Corpus {
    let (content_type, body) = split_line(data);
    let Ok(content_type) = HeaderValue::from_bytes(content_type) else {
        return Corpus::Reject;
    };
    for path in [PLAIN, FORM, JSON] {
        let exchange = post(path, Some(&content_type), body);
        let is_expected = matches!(
            exchange.status,
            StatusCode::OK
                | StatusCode::BAD_REQUEST
                | StatusCode::PAYLOAD_TOO_LARGE
                | StatusCode::UNSUPPORTED_MEDIA_TYPE
                | StatusCode::UNPROCESSABLE_ENTITY
        );
        assert!(is_expected, "{path}: {}", exchange.status);
        assert_eq!(exchange.status == StatusCode::OK, exchange.received.is_some());
        if let Some(header) = exchange.received.and_then(|data| data.header("content-type").cloned()) {
            planted_bug(header.as_bytes());
        }
    }
    Corpus::Keep
});
