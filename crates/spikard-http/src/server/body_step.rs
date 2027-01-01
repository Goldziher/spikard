//! Step 10: reading the request body.

use super::pipeline::RouteRuntime;
use crate::RequestData;
use crate::error::Error;
use crate::middleware::urlencoded::{FormValues, parse_urlencoded};
use crate::middleware::validation::{
    ContentTypeKind, validate_content_length, validate_content_type_headers_and_classify, validate_json_content_type,
};
use crate::middleware::{multipart, read_within_limit};
use axum::body::Body;
use axum::http::Method;
use bytes::Bytes;
use http_body::Body as _;

/// Read the body once and parse it as its declared content type says.
///
/// Records [`Step::BodyRead`](super::layers::Step::BodyRead). JSON, url-encoded and multipart bodies are parsed only
/// when the `Content-Type` header names them; the content is never inspected to guess its type. The limits of
/// `runtime.multipart` apply to a multipart body. A JSON body is parsed here only when the route has a request
/// schema or the capabilities of the handler ask for it.
///
/// A route with a request schema accepts JSON and forms, and reads a body without a content type as JSON. A form keeps
/// its bytes as they arrived; its fields are in [`RequestData::json`]. The content type of a request without a body
/// matters only for `POST`, `PUT` and `PATCH`. For the other methods, the validation refuses the empty body of a route
/// with a request schema, because a `pre_validation` hook can still set one.
///
/// An `on_request` hook can set a body. It takes the place of the one that the client sent, which is not read.
///
/// # Errors
///
/// Returns [`Error::MalformedBody`], [`Error::ContentLengthMismatch`], [`Error::PayloadTooLarge`],
/// [`Error::UnsupportedMediaType`], [`Error::BadRequest`] or [`Error::Rejected`].
pub async fn read(runtime: &RouteRuntime, mut request: RequestData, body: Body) -> Result<RequestData, Error> {
    runtime.probe.record(super::layers::Step::BodyRead);

    let expects_body = matches!(*request.method(), Method::POST | Method::PUT | Method::PATCH);
    let replaced = request.is_body_read();
    let is_empty = if replaced {
        request.body().is_empty()
    } else {
        body.is_end_stream()
    };
    if !expects_body && is_empty {
        request.mark_body_read(Bytes::new());
        return Ok(request);
    }

    let route = &runtime.route;
    let expects_json = route.expects_json_body || route.request_validator.is_some();
    if expects_json {
        validate_json_content_type(request.headers())?;
    }
    let kind = validate_content_type_headers_and_classify(request.headers())?;

    let bytes = if replaced {
        request.body().clone()
    } else {
        read_within_limit(request.headers(), body, runtime.policy.body_limit, |_| {
            Error::BadRequest {
                detail: "Failed to read request body".to_string(),
            }
        })
        .await?
    };
    validate_content_length(request.headers(), bytes.len())?;
    request.mark_body_read(bytes);

    let values = if expects_json || route.file_params.is_some() {
        FormValues::Typed
    } else {
        FormValues::Text
    };
    match kind {
        Some(ContentTypeKind::Multipart) => {
            let content_type = request.content_type().unwrap_or_default();
            let fields =
                multipart::parse_multipart(request.body().clone(), content_type, &runtime.multipart, values).await?;
            request.set_parsed_body(fields);
        }
        Some(ContentTypeKind::FormUrlencoded) => {
            let fields = parse_urlencoded(request.body(), values).map_err(|error| Error::MalformedBody {
                detail: format!("Invalid form body: {error}"),
            })?;
            request.set_parsed_body(fields);
        }
        Some(ContentTypeKind::Json) if runtime.parses_json() => {
            parse_json(&request, route.request_validator.is_some())?;
        }
        None if expects_json => parse_json(&request, route.request_validator.is_some())?,
        Some(ContentTypeKind::Json | ContentTypeKind::Other) | None => {}
    }
    Ok(request)
}

/// Parse the body, so that a malformed one ends the request here. The request keeps the result.
///
/// An empty body is `null` for a handler, but it is not the JSON that a schema (`required`) describes.
fn parse_json(request: &RequestData, required: bool) -> Result<(), Error> {
    if request.json().is_err() || (required && request.body().is_empty()) {
        return Err(invalid_json());
    }
    Ok(())
}

pub(super) fn invalid_json() -> Error {
    Error::MalformedBody {
        detail: "Invalid JSON in request body".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::pipeline::testing::{Echo, runtime};
    use super::*;
    use crate::{HandlerCapabilities, MultipartConfig, ProblemCode, Route, SchemaValidator};
    use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
    use axum::http::{HeaderValue, Uri};
    use serde_json::{Value, json};
    use spikard_core::BodyError;
    use std::sync::Arc;

    const JSON: &str = "application/json";
    const FORM: &str = "application/x-www-form-urlencoded";
    const MULTIPART: &str = "multipart/form-data; boundary=x";

    fn plain() -> Route {
        Route::default()
    }

    fn with_schema() -> Route {
        Route {
            request_validator: Some(Arc::new(
                SchemaValidator::new(json!({"type": "object"})).expect("a valid schema"),
            )),
            ..Route::default()
        }
    }

    fn request(method: Method, content_type: Option<&'static str>) -> RequestData {
        let builder = RequestData::builder(method, Uri::from_static("/"));
        match content_type {
            Some(content_type) => builder.header(CONTENT_TYPE, HeaderValue::from_static(content_type)),
            None => builder,
        }
        .build()
    }

    async fn post(route: Route, content_type: Option<&'static str>, body: &'static str) -> Result<RequestData, Error> {
        read(
            &runtime(route, Arc::new(Echo::default())),
            request(Method::POST, content_type),
            Body::from(body),
        )
        .await
    }

    #[tokio::test]
    async fn the_declared_content_type_decides_how_a_body_is_parsed() {
        let part = "--x\r\nContent-Disposition: form-data; name=\"zip\"\r\n\r\n007\r\n--x--\r\n";
        let cases: [(Option<&'static str>, &'static str, Value); 4] = [
            (Some(JSON), r#"{"zip":"007"}"#, json!({"zip": "007"})),
            (Some("application/vnd.api+json"), "[1]", json!([1])),
            (Some(FORM), "zip=007", json!({"zip": "007"})),
            (Some(MULTIPART), part, json!({"zip": "007"})),
        ];
        for (content_type, body, expected) in cases {
            let request = post(plain(), content_type, body).await.expect("a valid body");

            assert_eq!(request.json(), Ok(&expected), "{content_type:?}");
            assert_eq!(request.body(), body, "{content_type:?}");
            assert_eq!(request.content_type(), content_type);
        }
    }

    #[tokio::test]
    async fn a_body_that_only_looks_like_json_or_a_form_is_not_parsed() {
        for body in [r#"{"id":1}"#, "--x\r\n\r\n--x--\r\n", "a=1"] {
            let request = post(plain(), Some("text/plain"), body).await.expect("a text body");

            assert_eq!(request.body(), body);
            assert!(matches!(request.json(), Err(BodyError::NotJson { .. })), "{body}");
        }
    }

    #[tokio::test]
    async fn form_values_get_types_only_on_a_route_with_a_schema() {
        let typed = post(with_schema(), Some(FORM), "age=30").await.expect("a valid form");
        let text = post(plain(), Some(FORM), "age=30").await.expect("a valid form");

        assert_eq!(typed.json(), Ok(&json!({"age": 30})));
        assert_eq!(text.json(), Ok(&json!({"age": "30"})));
    }

    #[tokio::test]
    async fn a_body_that_the_route_cannot_read_is_refused() {
        let cases: [(Route, Option<&'static str>, &'static str, ProblemCode); 10] = [
            (plain(), Some(JSON), "{", ProblemCode::BadRequest),
            (with_schema(), Some(JSON), "", ProblemCode::BadRequest),
            (with_schema(), None, "", ProblemCode::BadRequest),
            (with_schema(), None, "{", ProblemCode::BadRequest),
            (plain(), Some("json"), "{}", ProblemCode::BadRequest),
            (plain(), Some("multipart/form-data"), "", ProblemCode::BadRequest),
            (
                with_schema(),
                Some("text/plain"),
                "{}",
                ProblemCode::UnsupportedMediaType,
            ),
            (with_schema(), Some("text/plain"), "", ProblemCode::UnsupportedMediaType),
            (
                with_schema(),
                Some("application/grpc"),
                "{}",
                ProblemCode::UnsupportedMediaType,
            ),
            (
                plain(),
                Some("application/json; charset=utf-16"),
                "{}",
                ProblemCode::UnsupportedCharset,
            ),
        ];
        for (route, content_type, body, code) in cases {
            let error = post(route, content_type, body).await.expect_err("the body is refused");

            assert_eq!(error.code(), code, "{content_type:?} {body:?}");
        }
    }

    #[tokio::test]
    async fn a_handler_that_does_not_ask_for_json_gets_the_body_unparsed() {
        let handler = Echo {
            capabilities: HandlerCapabilities::builder().parsed_body(false).build(),
        };

        let request = read(
            &runtime(plain(), Arc::new(handler)),
            request(Method::POST, Some(JSON)),
            Body::from("{"),
        )
        .await
        .expect("nothing parses the body");

        assert_eq!(request.body(), "{");
        assert!(matches!(request.json(), Err(BodyError::InvalidJson { .. })));
    }

    #[tokio::test]
    async fn the_body_and_the_part_limits_apply() {
        let mut limited = runtime(plain(), Arc::new(Echo::default()));
        limited.policy = Arc::new(crate::server::policy::RoutePolicy {
            body_limit: Some(4),
            ..super::super::pipeline::testing::policy()
        });
        let error = read(&limited, request(Method::POST, None), Body::from("12345"))
            .await
            .expect_err("the body is too large");
        assert!(matches!(error, Error::PayloadTooLarge { limit: 4 }), "{error:?}");

        let route = Route {
            multipart: Some(MultipartConfig {
                max_field_size: Some(2),
                ..MultipartConfig::default()
            }),
            ..plain()
        };
        let part = "--x\r\nContent-Disposition: form-data; name=\"zip\"\r\n\r\n007\r\n--x--\r\n";
        let error = post(route, Some(MULTIPART), part)
            .await
            .expect_err("the field is too large");
        assert_eq!(error.code(), ProblemCode::MultipartFieldTooLarge);
    }

    #[tokio::test]
    async fn a_content_length_that_does_not_match_is_refused() {
        let mut head = request(Method::POST, None);
        head.headers_mut().insert(CONTENT_LENGTH, HeaderValue::from_static("9"));

        let error = read(&runtime(plain(), Arc::new(Echo::default())), head, Body::from("1234"))
            .await
            .expect_err("the length is wrong");

        assert!(matches!(error, Error::ContentLengthMismatch), "{error:?}");
    }

    #[tokio::test]
    async fn the_body_of_a_hook_replaces_the_one_of_the_client() {
        for method in [Method::POST, Method::GET] {
            let mut head = request(method, Some("text/plain"));
            head.set_json(json!({"id": 7}));

            let request = read(
                &runtime(with_schema(), Arc::new(Echo::default())),
                head,
                Body::from("abc"),
            )
            .await
            .expect("a JSON body");

            assert_eq!(request.json(), Ok(&json!({"id": 7})));
            assert_eq!(request.body(), r#"{"id":7}"#);
        }
    }

    #[tokio::test]
    #[allow(clippy::type_complexity, reason = "a table of test cases")]
    async fn a_refused_body_is_a_problem_with_a_detail() {
        const LENGTH_MISMATCH: &str = "Content-Length header does not match actual body size";
        const PART_WITHOUT_NAME: &str = "--x\r\nContent-Disposition: form-data\r\n\r\nvalue\r\n--x--\r\n";
        const OPEN_PART: &str = "--x\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\nvalue";

        let cases: [(&'static str, Option<usize>, &'static [u8], ProblemCode, &str); 10] = [
            (
                JSON,
                None,
                b"{\"price\": }",
                ProblemCode::BadRequest,
                "Invalid JSON in request body",
            ),
            (
                JSON,
                None,
                OPEN_PART.as_bytes(),
                ProblemCode::BadRequest,
                "Invalid JSON in request body",
            ),
            (
                "not-a-media-type",
                None,
                b"{}",
                ProblemCode::UnsupportedMediaType,
                "Unsupported media type",
            ),
            (
                "application/json; charset=utf-16",
                None,
                b"{}",
                ProblemCode::UnsupportedCharset,
                "Unsupported charset 'utf-16' for JSON. Only UTF-8 is supported.",
            ),
            (
                "multipart/form-data",
                None,
                b"",
                ProblemCode::BadRequest,
                "multipart/form-data requires 'boundary' parameter",
            ),
            (
                JSON,
                Some(100),
                b"{}",
                ProblemCode::ContentLengthMismatch,
                LENGTH_MISMATCH,
            ),
            (
                JSON,
                Some(1),
                b"{}",
                ProblemCode::ContentLengthMismatch,
                LENGTH_MISMATCH,
            ),
            (
                MULTIPART,
                None,
                PART_WITHOUT_NAME.as_bytes(),
                ProblemCode::BadRequest,
                "Invalid multipart body: a part has no name",
            ),
            (
                MULTIPART,
                None,
                OPEN_PART.as_bytes(),
                ProblemCode::BadRequest,
                "Invalid multipart body: ",
            ),
            (
                FORM,
                None,
                b"tags[]=\xff",
                ProblemCode::BadRequest,
                "Invalid form body: ",
            ),
        ];
        for (content_type, length, body, code, expected) in cases {
            let mut head = request(Method::POST, Some(content_type));
            if let Some(length) = length {
                head.headers_mut().insert(CONTENT_LENGTH, HeaderValue::from(length));
            }

            let error = read(
                &runtime(with_schema(), Arc::new(Echo::default())),
                head,
                Body::from(body),
            )
            .await
            .expect_err("the body is refused");

            assert_eq!(error.code(), code, "{content_type}");
            let detail = error.to_problem().detail.expect("the problem has a detail");
            if expected.ends_with(": ") {
                assert!(
                    detail.starts_with(expected) && detail.len() > expected.len(),
                    "{detail}"
                );
            } else {
                assert_eq!(detail, expected, "{content_type}");
            }
        }
    }

    #[tokio::test]
    async fn every_content_type_is_held_to_the_body_limit() {
        let mut limited = runtime(plain(), Arc::new(Echo::default()));
        limited.policy = Arc::new(crate::server::policy::RoutePolicy {
            body_limit: Some(8),
            ..super::super::pipeline::testing::policy()
        });
        for content_type in [FORM, "text/plain", "application/octet-stream"] {
            for declared in [None, Some("9")] {
                let mut head = request(Method::POST, Some(content_type));
                if let Some(length) = declared {
                    head.headers_mut()
                        .insert(CONTENT_LENGTH, HeaderValue::from_static(length));
                }
                let error = read(&limited, head, Body::from("123456789"))
                    .await
                    .expect_err("the body is too large");
                assert_eq!(
                    error.to_problem().detail.as_deref(),
                    Some("The request body exceeds the limit of 8 bytes"),
                    "{content_type}"
                );
            }

            let accepted = read(
                &limited,
                request(Method::POST, Some(content_type)),
                Body::from("12345678"),
            )
            .await;
            assert!(accepted.is_ok(), "{content_type}");
        }
    }

    #[tokio::test]
    #[allow(clippy::type_complexity, reason = "a table of test cases")]
    async fn a_malformed_content_type_is_a_bad_request() {
        let malformed = HeaderValue::from_static("not-a-media-type");
        let non_ascii = HeaderValue::from_bytes(b"application/js\xffon").expect("a valid header value");
        let cases: [(Method, fn() -> Route, &HeaderValue); 5] = [
            (Method::GET, plain, &malformed),
            (Method::POST, plain, &malformed),
            (Method::GET, plain, &non_ascii),
            (Method::POST, plain, &non_ascii),
            (Method::POST, with_schema, &non_ascii),
        ];
        for (method, route, content_type) in cases {
            let mut head = request(method, None);
            head.headers_mut().insert(CONTENT_TYPE, content_type.clone());

            let error = read(&runtime(route(), Arc::new(Echo::default())), head, Body::from("{}"))
                .await
                .expect_err("the header is malformed");

            assert_eq!(error.code(), ProblemCode::BadRequest, "{content_type:?}");
            assert_eq!(
                error.to_problem().detail.as_deref(),
                Some("Invalid Content-Type header")
            );
        }
    }

    /// The limits here are on both sides of the 2 MB that axum applies to its own extractors.
    #[tokio::test]
    async fn a_multipart_body_is_held_to_the_configured_limit() {
        const KIB: usize = 1024;
        const MIB: usize = 1024 * KIB;

        async fn upload(limit: usize, size: usize) -> Result<RequestData, Error> {
            let mut body = b"--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\n\r\n".to_vec();
            body.resize(body.len() + size, b'a');
            body.extend_from_slice(b"\r\n--x--\r\n");
            let mut runtime = runtime(with_schema(), Arc::new(Echo::default()));
            runtime.multipart = multipart::MultipartLimits::resolve(&MultipartConfig::default(), None, Some(limit));
            read(&runtime, request(Method::POST, Some(MULTIPART)), Body::from(body)).await
        }

        let accepted = upload(4 * MIB, 3 * MIB).await.expect("the body is within the limit");
        assert_eq!(accepted.json().expect("the parsed parts")["file"]["size"], 3 * MIB);

        let error = upload(KIB, 2 * KIB).await.expect_err("the body is too large");
        assert_eq!(error.code(), ProblemCode::PayloadTooLarge);
        assert_eq!(
            error.to_problem().detail.as_deref(),
            Some("The request body exceeds the limit of 1024 bytes")
        );
    }

    #[tokio::test]
    async fn a_get_request_needs_no_body_and_can_have_one() {
        let runtime = runtime(with_schema(), Arc::new(Echo::default()));

        let empty = read(&runtime, request(Method::GET, Some("text/plain")), Body::empty())
            .await
            .expect("there is no body to refuse");
        let full = read(&runtime, request(Method::GET, Some(JSON)), Body::from(r#"{"id":1}"#))
            .await
            .expect("a JSON body");

        assert!(empty.is_body_read());
        assert_eq!(empty.json(), Ok(&Value::Null));
        assert_eq!(full.json(), Ok(&json!({"id": 1})));
    }
}
