//! Cookie headers: every name and value the handler sees must come from the header.
//!
//! Input: the value of the `Cookie` header.

#![no_main]

use axum::body::Body;
use axum::http::{HeaderValue, Request, header};
use libfuzzer_sys::{Corpus, fuzz_target};
use spikard_fuzz::{QUERY, planted_bug, send};

fuzz_target!(|data: &[u8]| -> Corpus {
    let Ok(value) = HeaderValue::from_bytes(data) else {
        return Corpus::Reject;
    };
    let request = Request::get(QUERY)
        .header(header::COOKIE, &value)
        .body(Body::empty())
        .expect("the header is valid");
    let received = send(request).received.expect("the route accepts every cookie");

    let text = value.to_str().unwrap_or_default();
    for (name, value) in received.cookies.iter() {
        assert!(!name.is_empty(), "empty cookie name");
        assert!(text.contains(name.as_str()), "invented name {name:?}");
        assert!(text.contains(value.as_str()), "invented value {value:?}");
        planted_bug(value.as_bytes());
    }
    Corpus::Keep
});
