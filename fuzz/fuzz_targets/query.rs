//! Query strings: the pairs must match the WHATWG URL-encoded parser, and coercion must not fail hard.
//!
//! Input: the query string, without the `?`.

#![no_main]

use axum::body::Body;
use axum::http::{Request, StatusCode, Uri};
use bytes::Bytes;
use libfuzzer_sys::{Corpus, fuzz_target};
use spikard_fuzz::{QUERY, TYPED_QUERY, planted_bug, send};
use std::collections::{BTreeMap, BTreeSet};

fn uri(path: &str, query: &[u8]) -> Option<Uri> {
    let target = [path.as_bytes(), &b"?"[..], query].concat();
    Uri::from_maybe_shared(Bytes::from(target)).ok()
}

fn get(uri: Uri) -> Request<Body> {
    Request::get(uri).body(Body::empty()).expect("the URI is parsed")
}

fuzz_target!(|data: &[u8]| -> Corpus {
    let (Some(plain), Some(typed)) = (uri(QUERY, data), uri(TYPED_QUERY, data)) else {
        return Corpus::Reject;
    };

    let mut expected: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (key, value) in form_urlencoded::parse(plain.query().unwrap_or_default().as_bytes()) {
        expected.entry(key.into_owned()).or_default().push(value.into_owned());
    }

    let received = send(get(plain)).received.expect("the route accepts every query");
    let raw: BTreeMap<_, _> = received
        .raw_query_params
        .iter()
        .map(|(key, values)| (key.clone(), values.clone()))
        .collect();
    assert_eq!(raw, expected);
    let parsed = received
        .query_params
        .as_object()
        .expect("query parameters are an object");
    let parsed_keys: BTreeSet<&String> = parsed.keys().collect();
    let expected_keys: BTreeSet<&String> = expected.keys().collect();
    assert_eq!(parsed_keys, expected_keys);

    let status = send(get(typed)).status;
    assert!(
        matches!(status, StatusCode::OK | StatusCode::UNPROCESSABLE_ENTITY),
        "{status}"
    );

    planted_bug(received.query_params.to_string().as_bytes());
    Corpus::Keep
});
