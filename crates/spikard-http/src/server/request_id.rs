//! The `x-request-id` header: keep a valid ID from the client, replace any other.

use super::MakeRequestUuid;
use axum::extract::Request;
use axum::http::HeaderName;
use axum::response::Response;
use tower::util::MapRequestLayer;
use tower_http::request_id::{PropagateRequestIdLayer, RequestId, SetRequestIdLayer};

const X_REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

/// Longest request ID that is accepted from a client.
const MAX_REQUEST_ID_LEN: usize = 128;

/// Validates, assigns and returns the request ID, in that order. The first layer is the outermost.
pub(super) type RequestIdLayer = (
    MapRequestLayer<fn(Request) -> Request>,
    SetRequestIdLayer<MakeRequestUuid>,
    PropagateRequestIdLayer,
);

/// The request ID layer, for the whole server or for one route.
pub(super) fn request_id_layer() -> RequestIdLayer {
    (
        MapRequestLayer::new(discard_invalid_request_id as fn(Request) -> Request),
        SetRequestIdLayer::x_request_id(MakeRequestUuid),
        PropagateRequestIdLayer::x_request_id(),
    )
}

/// Put an ID on a response. It replaces the one that the response has.
pub(super) fn set_request_id(response: &mut Response, id: &str) {
    if let Ok(value) = id.parse() {
        response.headers_mut().insert(X_REQUEST_ID, value);
    }
}

/// Whether `value` matches `^[A-Za-z0-9._-]{1,128}$`.
fn is_valid_request_id(value: &[u8]) -> bool {
    (1..=MAX_REQUEST_ID_LEN).contains(&value.len())
        && value
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

/// Remove the request ID unless the request carries exactly one and it is valid.
///
/// `SetRequestIdLayer` keeps an ID that is present and generates one that is not, so it has to run
/// after this.
fn discard_invalid_request_id(mut request: Request) -> Request {
    let mut values = request.headers().get_all(X_REQUEST_ID).iter();
    let keep = match (values.next(), values.next()) {
        (None, _) => true,
        (Some(value), None) => is_valid_request_id(value.as_bytes()),
        (Some(_), Some(_)) => false,
    };

    if !keep {
        request.headers_mut().remove(X_REQUEST_ID);
        request.extensions_mut().remove::<RequestId>();
        tracing::debug!("Replaced an invalid x-request-id header");
    }
    request
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::HeaderValue;

    fn request_with_ids(ids: &[&[u8]]) -> Request {
        let mut request = Request::new(Body::empty());
        for id in ids {
            request
                .headers_mut()
                .append(X_REQUEST_ID, HeaderValue::from_bytes(id).expect("header value"));
        }
        request
    }

    #[test]
    fn accepts_the_allowed_characters_up_to_the_length_limit() {
        assert!(is_valid_request_id(b"a"));
        assert!(is_valid_request_id(b"Trace-123_4.5"));
        assert!(is_valid_request_id(b"550e8400-e29b-41d4-a716-446655440000"));
        assert!(is_valid_request_id(&[b'a'; MAX_REQUEST_ID_LEN]));
    }

    #[test]
    fn rejects_empty_too_long_and_other_characters() {
        assert!(!is_valid_request_id(b""));
        assert!(!is_valid_request_id(&[b'a'; MAX_REQUEST_ID_LEN + 1]));
        for id in [
            &b"a b"[..],
            b"a\tb",
            b"a\nb",
            b"a\0b",
            b"a\x7fb",
            b"a\x1b[31m",
            b"a/b",
            b"a;b",
            b"a\"b",
            b"caf\xc3\xa9",
        ] {
            assert!(!is_valid_request_id(id), "{id:?}");
        }
    }

    #[test]
    fn keeps_a_single_valid_id() {
        let request = discard_invalid_request_id(request_with_ids(&[b"req-123"]));
        assert_eq!(request.headers().get(X_REQUEST_ID).expect("request id"), "req-123");
    }

    #[test]
    fn removes_an_invalid_id_and_repeated_ids() {
        let cases: [&[&[u8]]; 3] = [&[b"a b"], &[b"", b"req-1"], &[b"req-1", b"req-2"]];
        for ids in cases {
            let mut request = request_with_ids(ids);
            request
                .extensions_mut()
                .insert(RequestId::new(HeaderValue::from_static("stale")));

            let request = discard_invalid_request_id(request);

            assert!(!request.headers().contains_key(X_REQUEST_ID), "{ids:?}");
            assert!(request.extensions().get::<RequestId>().is_none(), "{ids:?}");
        }
    }
}
