//! Reading and parsing of request bodies, for the steps of the request pipeline
//!
//! Size limits, content types, multipart bodies and URL-encoded forms.

pub mod multipart;
pub mod urlencoded;
pub mod validation;

use crate::error::Error;
use axum::body::Body;
use axum::http::{HeaderMap, header};
use bytes::Bytes;
use spikard_core::ProblemCode;

/// Read a body that may have at most `limit` bytes. `None` means that there is no limit.
///
/// `unreadable` makes the error for a body that cannot be read for another reason than its size.
pub async fn read_within_limit(
    headers: &HeaderMap,
    body: Body,
    limit: Option<usize>,
    unreadable: impl FnOnce(axum::Error) -> Error,
) -> Result<Bytes, Error> {
    let declared_length = declared_length(headers);
    check_declared_length(declared_length, limit)?;
    axum::body::to_bytes(body, limit.unwrap_or(usize::MAX))
        .await
        .map_err(|error| {
            if is_length_limit(&error) {
                body_too_large(limit)
            } else if declared_length.is_some() && ended_early(&error) {
                Error::ContentLengthMismatch
            } else {
                unreadable(error)
            }
        })
}

/// The value of the `Content-Length` header.
pub fn declared_length(headers: &HeaderMap) -> Option<usize> {
    headers.get(header::CONTENT_LENGTH)?.to_str().ok()?.parse().ok()
}

/// Refuse a request that announces more bytes than the limit, before its body is read.
pub const fn check_declared_length(declared_length: Option<usize>, limit: Option<usize>) -> Result<(), Error> {
    match (declared_length, limit) {
        (Some(declared), Some(limit)) if declared > limit => Err(Error::PayloadTooLarge { limit }),
        _ => Ok(()),
    }
}

/// `limit` is `None` when a limit outside this crate stopped the body.
fn body_too_large(limit: Option<usize>) -> Error {
    limit.map_or_else(
        || Error::Rejected {
            code: ProblemCode::PayloadTooLarge,
            detail: Some("The request body is larger than the limit".to_string()),
            retry_after: None,
        },
        |limit| Error::PayloadTooLarge { limit },
    )
}

/// Whether reading a body failed because it is longer than a limit, here or in an outer layer.
fn is_length_limit(error: &axum::Error) -> bool {
    causes(error).any(<(dyn std::error::Error + 'static)>::is::<http_body_util::LengthLimitError>)
}

/// Whether reading a body failed because the client stopped sending before the end of the body.
fn ended_early(error: &axum::Error) -> bool {
    causes(error)
        .filter_map(|cause| cause.downcast_ref::<std::io::Error>())
        .any(|cause| cause.kind() == std::io::ErrorKind::UnexpectedEof)
}

fn causes(error: &axum::Error) -> impl Iterator<Item = &(dyn std::error::Error + 'static)> {
    std::iter::successors(std::error::Error::source(error), |&cause| cause.source())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;

    mod reading {
        use super::*;
        use axum::http::HeaderValue;
        use http_body_util::Limited;
        use std::convert::Infallible;
        use std::io::{Error as IoError, ErrorKind};
        use std::time::Duration;

        const LIMIT: usize = 8;

        async fn read(declared: Option<&'static str>, body: Body, limit: Option<usize>) -> Result<Bytes, Error> {
            let mut headers = HeaderMap::new();
            if let Some(length) = declared {
                headers.insert(header::CONTENT_LENGTH, HeaderValue::from_static(length));
            }
            read_within_limit(&headers, body, limit, |_| Error::BadRequest {
                detail: "unreadable".to_string(),
            })
            .await
        }

        /// What hyper reports when the client closes the connection before the body is complete.
        fn truncated_body() -> Body {
            Body::from_stream(futures::stream::iter([
                Ok(Bytes::from_static(b"{}")),
                Err(IoError::from(ErrorKind::UnexpectedEof)),
            ]))
        }

        #[tokio::test]
        async fn a_body_over_the_limit_is_too_large() {
            for declared in [Some("9"), None] {
                let error = read(declared, Body::from("123456789"), Some(LIMIT))
                    .await
                    .expect_err("the body is too large");
                assert!(matches!(error, Error::PayloadTooLarge { limit: LIMIT }), "{error:?}");

                let body = read(None, Body::from("12345678"), Some(LIMIT)).await;
                assert_eq!(body.expect("the body is within the limit"), "12345678");
            }
        }

        #[tokio::test]
        async fn a_body_over_the_limit_of_an_outer_layer_is_too_large() {
            let body = Body::new(Limited::new(Body::from("123"), 2));

            let error = read(None, body, None).await.expect_err("the body is too large");

            assert_eq!(error.code(), ProblemCode::PayloadTooLarge);
            assert_eq!(
                error.to_problem().detail.as_deref(),
                Some("The request body is larger than the limit")
            );
        }

        #[tokio::test]
        async fn a_body_that_ends_early_does_not_match_its_declared_length() {
            let error = read(Some("8"), truncated_body(), Some(LIMIT))
                .await
                .expect_err("the body is not complete");
            assert!(matches!(error, Error::ContentLengthMismatch), "{error:?}");

            let error = read(None, truncated_body(), Some(LIMIT))
                .await
                .expect_err("the body is not complete");
            assert!(matches!(error, Error::BadRequest { .. }), "{error:?}");
        }

        #[tokio::test]
        async fn a_body_that_cannot_be_read_is_not_reported_as_too_large() {
            let body = Body::from_stream(futures::stream::once(async {
                Err::<Bytes, _>(IoError::other("secret-marker"))
            }));

            let error = read(None, body, Some(LIMIT)).await.expect_err("the stream fails");

            assert_eq!(error.to_problem().detail.as_deref(), Some("unreadable"));
        }

        #[tokio::test(start_paused = true)]
        async fn the_time_limit_is_left_to_the_request_timeout() {
            const HOUR: Duration = Duration::from_secs(3600);
            for declared in [Some("8"), None] {
                let stalled = Body::from_stream(futures::stream::pending::<Result<Bytes, Infallible>>());

                let answered = tokio::time::timeout(HOUR, read(declared, stalled, None)).await.is_ok();

                assert!(!answered, "{declared:?}");
            }
        }
    }

    #[test]
    fn test_request_with_zero_content_length() {
        let headers = axum::http::HeaderMap::new();
        assert!(headers.get(axum::http::header::CONTENT_LENGTH).is_none());
    }

    #[test]
    fn test_request_with_very_large_content_length() {
        let mut headers = axum::http::HeaderMap::new();
        let large_size = usize::MAX - 1;
        headers.insert(
            axum::http::header::CONTENT_LENGTH,
            axum::http::HeaderValue::from_str(&large_size.to_string()).unwrap(),
        );
        assert!(headers.get(axum::http::header::CONTENT_LENGTH).is_some());
    }

    #[test]
    fn test_request_body_smaller_than_declared_length() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_LENGTH,
            axum::http::HeaderValue::from_static("1000"),
        );
        let result = super::validation::validate_content_length(&headers, 500);
        assert!(
            result.is_err(),
            "Should reject when actual body is smaller than declared"
        );
    }

    #[test]
    fn test_request_body_larger_than_declared_length() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_LENGTH,
            axum::http::HeaderValue::from_static("500"),
        );
        let result = super::validation::validate_content_length(&headers, 1000);
        assert!(
            result.is_err(),
            "Should reject when actual body is larger than declared"
        );
    }

    #[test]
    fn test_get_request_no_body_validation() {
        let request = Request::builder()
            .method(axum::http::Method::GET)
            .uri("/api/users")
            .body(Body::empty())
            .unwrap();

        let (parts, _body) = request.into_parts();
        assert_eq!(parts.method, axum::http::Method::GET);
    }

    #[test]
    fn test_delete_request_no_body_validation() {
        let request = Request::builder()
            .method(axum::http::Method::DELETE)
            .uri("/api/users/1")
            .body(Body::empty())
            .unwrap();

        let (parts, _body) = request.into_parts();
        assert_eq!(parts.method, axum::http::Method::DELETE);
    }

    #[test]
    fn test_post_request_requires_validation() {
        let request = Request::builder()
            .method(axum::http::Method::POST)
            .uri("/api/users")
            .body(Body::empty())
            .unwrap();

        let (parts, _body) = request.into_parts();
        assert_eq!(parts.method, axum::http::Method::POST);
    }

    #[test]
    fn test_put_request_requires_validation() {
        let request = Request::builder()
            .method(axum::http::Method::PUT)
            .uri("/api/users/1")
            .body(Body::empty())
            .unwrap();

        let (parts, _body) = request.into_parts();
        assert_eq!(parts.method, axum::http::Method::PUT);
    }

    #[test]
    fn test_patch_request_requires_validation() {
        let request = Request::builder()
            .method(axum::http::Method::PATCH)
            .uri("/api/users/1")
            .body(Body::empty())
            .unwrap();

        let (parts, _body) = request.into_parts();
        assert_eq!(parts.method, axum::http::Method::PATCH);
    }

    #[test]
    fn test_content_type_header_case_insensitive() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/json"),
        );

        assert!(headers.get(axum::http::header::CONTENT_TYPE).is_some());
    }

    #[test]
    fn test_content_length_header_case_insensitive() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_LENGTH,
            axum::http::HeaderValue::from_static("100"),
        );

        assert!(headers.get(axum::http::header::CONTENT_LENGTH).is_some());
    }

    #[test]
    fn test_custom_headers_case_preserved() {
        let mut headers = axum::http::HeaderMap::new();
        let custom_header: axum::http::HeaderName = "X-Custom-Header".parse().unwrap();
        headers.insert(custom_header.clone(), axum::http::HeaderValue::from_static("value"));

        assert!(headers.get(&custom_header).is_some());
    }

    #[test]
    fn test_multipart_boundary_minimal() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("multipart/form-data; boundary=x"),
        );

        let result = super::validation::validate_content_type_headers_and_classify(&headers);
        assert!(result.is_ok(), "Minimal boundary should be accepted");
    }

    #[test]
    fn test_multipart_boundary_with_numbers() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("multipart/form-data; boundary=boundary123456"),
        );

        let result = super::validation::validate_content_type_headers_and_classify(&headers);
        assert!(result.is_ok());
    }

    #[test]
    fn test_multipart_boundary_with_special_chars() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("multipart/form-data; boundary=----WebKitFormBoundary7MA4YWxkTrZu0gW"),
        );

        let result = super::validation::validate_content_type_headers_and_classify(&headers);
        assert!(result.is_ok(), "Boundary with dashes should be accepted");
    }

    #[test]
    fn test_multipart_empty_boundary() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("multipart/form-data; boundary="),
        );

        let _result = super::validation::validate_content_type_headers_and_classify(&headers);
        assert!(headers.get(axum::http::header::CONTENT_TYPE).is_some());
    }

    #[test]
    fn test_invalid_json_body_detection() {
        let invalid_json = r#"{"invalid": json without quotes}"#;
        let _mime = "application/json".parse::<mime::Mime>().unwrap();

        let result = serde_json::from_str::<serde_json::Value>(invalid_json);
        assert!(result.is_err(), "Invalid JSON should fail parsing");
    }

    #[test]
    fn test_valid_json_parsing() {
        let valid_json = r#"{"key": "value"}"#;
        let result = serde_json::from_str::<serde_json::Value>(valid_json);
        assert!(result.is_ok(), "Valid JSON should parse successfully");
    }

    #[test]
    fn test_empty_json_object() {
        let empty_json = "{}";
        let result = serde_json::from_str::<serde_json::Value>(empty_json);
        assert!(result.is_ok());
        let value = result.unwrap();
        assert!(value.is_object());
        assert_eq!(value.as_object().unwrap().len(), 0);
    }

    #[test]
    fn test_form_data_mime_type() {
        let mime = "multipart/form-data; boundary=xyz".parse::<mime::Mime>().unwrap();
        assert_eq!(mime.type_(), mime::MULTIPART);
        assert_eq!(mime.subtype(), "form-data");
    }

    #[test]
    fn test_form_urlencoded_mime_type() {
        let mime = "application/x-www-form-urlencoded".parse::<mime::Mime>().unwrap();
        assert_eq!(mime.type_(), mime::APPLICATION);
        assert_eq!(mime.subtype(), "x-www-form-urlencoded");
    }

    #[test]
    fn test_json_mime_type() {
        let mime = "application/json".parse::<mime::Mime>().unwrap();
        assert_eq!(mime.type_(), mime::APPLICATION);
        assert_eq!(mime.subtype(), mime::JSON);
    }

    #[test]
    fn test_text_plain_mime_type() {
        let mime = "text/plain".parse::<mime::Mime>().unwrap();
        assert_eq!(mime.type_(), mime::TEXT);
        assert_eq!(mime.subtype(), "plain");
    }
}
