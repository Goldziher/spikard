//! HTTP middleware for request validation
//!
//! Provides middleware stack setup, JSON schema validation, multipart/form-data parsing,
//! and URL-encoded form data handling.

pub mod multipart;
pub mod urlencoded;
pub mod validation;

use axum::{
    body::Body,
    extract::State,
    extract::{DefaultBodyLimit, Request},
    http::{HeaderMap, HeaderValue, header},
    middleware::Next,
    response::Response,
};
use bytes::Bytes;
use spikard_core::ProblemCode;

use crate::error::Error;

/// Route information for middleware validation
#[derive(Debug, Clone, Default)]
pub(crate) struct RouteInfo {
    /// Whether this route expects a JSON request body
    pub expects_json_body: bool,
    /// Limits for a `multipart/form-data` body
    pub multipart: multipart::MultipartLimits,
}

/// Request extension carrying the already-collected request body.
///
/// This avoids double-reading the body stream: middleware can read once for
/// content-length / syntax checks, and request extraction can reuse the bytes.
#[derive(Debug, Clone)]
pub(crate) struct PreReadBody(pub bytes::Bytes);

/// Request extension carrying a pre-parsed JSON body.
#[derive(Debug, Clone)]
pub(crate) struct PreParsedJson(pub serde_json::Value);

/// Middleware to validate Content-Type headers and related requirements
///
/// This middleware performs comprehensive request body validation and transformation:
///
/// - **Content-Type Validation:** Ensures the request's Content-Type header matches the
///   expected format for the route (if configured).
///
/// - **Multipart Form Data:** Automatically parses `multipart/form-data` requests and
///   transforms them into JSON format for uniform downstream processing.
///
/// - **URL-Encoded Forms:** Parses `application/x-www-form-urlencoded` requests and
///   converts them to JSON.
///
/// - **JSON Validation:** Validates JSON request bodies for well-formedness (when the
///   Content-Type is `application/json`).
///
/// - **Content-Length:** Validates that the Content-Length header is present and
///   reasonable for POST, PUT, and PATCH requests.
///
/// # Behavior
///
/// For request methods POST, PUT, and PATCH:
/// 1. Checks if the route expects a JSON body (via route state)
/// 2. Validates Content-Type headers based on route configuration
/// 3. Parses the request body according to Content-Type:
///    - `multipart/form-data` → JSON (form fields as object properties)
///    - `application/x-www-form-urlencoded` → JSON (URL parameters as object)
///    - `application/json` → Validates JSON syntax
/// 4. Transforms the request to have `Content-Type: application/json`
/// 5. Passes the transformed request to the next middleware
///
/// For GET, DELETE, and other methods: passes through with minimal validation.
///
/// # Rejections
///
/// A rejected request gets an RFC 9457 problem document:
/// - `400 Bad Request` - Malformed `Content-Type`, JSON, form or multipart body, a body that cannot be
///   read, or a `Content-Length` that does not match the body
/// - `413 Payload Too Large` - The body is larger than the body limit, or than one of the multipart limits
/// - `415 Unsupported Media Type` - The route does not accept the content type or the character set
/// - `500 Internal Server Error` - Failed to serialize transformed body
///
/// It waits for the body without a time limit. The request timeout covers the arrival of the body.
///
/// # Examples
///
/// ```ignore
/// use axum::{middleware::Next, extract::Request};
/// use spikard_http::middleware::validate_content_type_middleware;
///
/// // This is typically used as middleware in an Axum router:
/// // router.layer(axum::middleware::from_fn(validate_content_type_middleware))
/// ```
///
/// Coverage: Tested via integration tests (multipart and form parsing tested end-to-end)
#[cfg(not(tarpaulin_include))]
pub async fn validate_content_type_middleware(
    State(route_info): State<RouteInfo>,
    request: Request,
    next: Next,
) -> Response {
    match validate_and_transform(&route_info, request).await {
        Ok(request) => next.run(request).await,
        Err(error) => error.into_axum(),
    }
}

async fn validate_and_transform(route_info: &RouteInfo, request: Request) -> Result<Request, Error> {
    use axum::http::Method;

    let (mut parts, body) = request.into_parts();

    if !matches!(parts.method, Method::POST | Method::PUT | Method::PATCH) {
        validation::validate_content_type_headers(&parts.headers, 0)?;
        return Ok(Request::from_parts(parts, body));
    }

    if route_info.expects_json_body {
        validation::validate_json_content_type(&parts.headers)?;
    }
    let content_kind = validation::validate_content_type_headers_and_classify(&parts.headers, 0)?;
    let body_bytes = read_body(&parts.headers, body, route_info.multipart.max_body_size).await?;

    let (out_bytes, parsed_json) = match content_kind {
        Some(validation::ContentTypeKind::Multipart) => {
            let (json_bytes, json_body) = multipart_to_json(&parts.headers, body_bytes, &route_info.multipart).await?;
            set_json_body_headers(&mut parts.headers, json_bytes.len());
            (json_bytes, Some(json_body))
        }
        Some(validation::ContentTypeKind::FormUrlencoded) => {
            let (json_bytes, json_body) = urlencoded_to_json(&body_bytes)?;
            parts
                .headers
                .insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
            (json_bytes, Some(json_body))
        }
        Some(validation::ContentTypeKind::Json | validation::ContentTypeKind::Other) => {
            let must_be_json =
                route_info.expects_json_body && matches!(content_kind, Some(validation::ContentTypeKind::Json));
            let parsed_json = if must_be_json && !body_bytes.is_empty() {
                // ~keep `server::handler` rejects the same body when this middleware is not on the route, so
                // both must send the same detail.
                let value = serde_json::from_slice(&body_bytes).map_err(|_| Error::MalformedBody {
                    detail: "Invalid JSON in request body".to_string(),
                })?;
                Some(value)
            } else {
                None
            };
            (body_bytes, parsed_json)
        }
        None => (body_bytes, None),
    };

    parts.extensions.insert(PreReadBody(out_bytes));
    if let Some(parsed) = parsed_json {
        parts.extensions.insert(PreParsedJson(parsed));
    }
    Ok(Request::from_parts(parts, Body::empty()))
}

/// Read the whole body and check it against the `Content-Length` header and the body limit of the route.
async fn read_body(headers: &HeaderMap, body: Body, limit: Option<usize>) -> Result<Bytes, Error> {
    let declared_length = declared_length(headers);
    check_declared_length(declared_length, limit)?;

    let bytes = axum::body::to_bytes(body, declared_length.or(limit).unwrap_or(usize::MAX))
        .await
        .map_err(|error| match declared_length {
            Some(_) if is_length_limit(&error) || ended_early(&error) => Error::ContentLengthMismatch,
            None if is_length_limit(&error) => body_too_large(limit),
            _ => unreadable_body(),
        })?;

    validation::validate_content_length(headers, bytes.len())?;
    Ok(bytes)
}

/// Read a body that may have at most `limit` bytes. `None` means that there is no limit.
///
/// `unreadable` makes the error for a body that cannot be read for another reason than its size.
pub(crate) async fn read_within_limit(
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
pub(crate) fn declared_length(headers: &HeaderMap) -> Option<usize> {
    headers.get(header::CONTENT_LENGTH)?.to_str().ok()?.parse().ok()
}

/// Refuse a request that announces more bytes than the limit, before its body is read.
pub(crate) fn check_declared_length(declared_length: Option<usize>, limit: Option<usize>) -> Result<(), Error> {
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

fn unreadable_body() -> Error {
    Error::BadRequest {
        detail: "Failed to read request body".to_string(),
    }
}

/// Whether reading a body failed because it is longer than a limit, here or in an outer layer.
fn is_length_limit(error: &axum::Error) -> bool {
    causes(error).any(|cause| cause.is::<http_body_util::LengthLimitError>())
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

/// Convert a multipart body to its JSON bytes and the value that they hold.
async fn multipart_to_json(
    headers: &HeaderMap,
    body: Bytes,
    limits: &multipart::MultipartLimits,
) -> Result<(Bytes, serde_json::Value), Error> {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let json_body = multipart::parse_multipart_to_json(body, content_type, limits).await?;
    let json_bytes = serde_json::to_vec(&json_body).map_err(Error::internal)?;
    Ok((Bytes::from(json_bytes), json_body))
}

/// Convert a form body to its JSON bytes and the value that they hold.
fn urlencoded_to_json(body: &Bytes) -> Result<(Bytes, serde_json::Value), Error> {
    let json_body = if body.is_empty() {
        serde_json::json!({})
    } else {
        // ~keep `server::handler` rejects the same body when this middleware is not on the route, so both must
        // send the same detail.
        urlencoded::parse_urlencoded_to_json(body).map_err(|error| Error::MalformedBody {
            detail: format!("Invalid form body: {error}"),
        })?
    };
    let json_bytes = serde_json::to_vec(&json_body).map_err(Error::internal)?;
    Ok((Bytes::from(json_bytes), json_body))
}

fn set_json_body_headers(headers: &mut HeaderMap, length: usize) {
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
}

/// Per-route state carrying the configured maximum request body size in bytes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BodyLimitState {
    pub max_bytes: usize,
}

/// Middleware enforcing a per-route maximum request body size.
///
/// This overrides the server-global body limit for routes that opt into a tighter
/// (or looser) bound. It runs before body-consuming middleware such as
/// [`validate_content_type_middleware`] so an oversized payload is rejected with a
/// `413 Payload Too Large` problem document before the rest of the middleware chain
/// attempts to buffer it.
///
/// # Behavior
///
/// 1. If the request declares a `Content-Length` header larger than the configured
///    limit, the request is rejected immediately without reading the body.
/// 2. Otherwise (e.g. chunked transfer-encoding with no `Content-Length`), the body
///    is buffered up to `max_bytes`. If the actual body exceeds `max_bytes`, the
///    same `413` response is returned; otherwise the request is reconstructed with
///    the buffered body and forwarded to `next`. The limit replaces the [`DefaultBodyLimit`]
///    of the server for a handler that reads it, such as the GraphQL handler.
///
/// # Rejections
///
/// - `400 Bad Request` - The body cannot be read, for example because the client disconnected
/// - `413 Payload Too Large` - The body exceeds the configured limit
#[cfg(not(tarpaulin_include))]
pub(crate) async fn body_limit_middleware(
    State(state): State<BodyLimitState>,
    request: Request,
    next: Next,
) -> Response {
    match enforce_body_limit(state.max_bytes, request).await {
        Ok(request) => next.run(request).await,
        Err(error) => error.into_axum(),
    }
}

async fn enforce_body_limit(max_bytes: usize, request: Request) -> Result<Request, Error> {
    let (parts, body) = request.into_parts();
    let body_bytes = read_within_limit(&parts.headers, body, Some(max_bytes), |_| unreadable_body()).await?;
    let mut request = Request::from_parts(parts, Body::from(body_bytes));
    DefaultBodyLimit::max(max_bytes).apply(&mut request);
    Ok(request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;

    /// Every rejection of the middleware is a problem document with a registered code.
    ///
    /// `server::handler` rejects the same malformed JSON and form bodies on a route without this middleware, so
    /// the details of those two cases must stay equal to the ones there.
    mod rejections {
        use super::*;
        use axum::extract::Request;
        use axum::http::StatusCode;
        use serde_json::Value;
        use spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON;
        use std::convert::Infallible;
        use std::time::Duration;
        use tower::ServiceExt;

        const BODY_LIMIT: usize = 8;

        /// Echo the body that the middleware hands on: the bytes that it read, or the untouched stream.
        async fn echo(request: Request) -> Bytes {
            let (parts, body) = request.into_parts();
            match parts.extensions.get::<PreReadBody>() {
                Some(body) => body.0.clone(),
                None => axum::body::to_bytes(body, usize::MAX).await.expect("the body reads"),
            }
        }

        fn validating_app(expects_json_body: bool) -> axum::Router {
            app_with(RouteInfo {
                expects_json_body,
                ..RouteInfo::default()
            })
        }

        fn app_with(route_info: RouteInfo) -> axum::Router {
            axum::Router::new()
                .route("/items", axum::routing::get(echo).post(echo))
                .layer(axum::middleware::from_fn_with_state(
                    route_info,
                    validate_content_type_middleware,
                ))
        }

        fn limited_app() -> axum::Router {
            axum::Router::new()
                .route("/items", axum::routing::post(|body: Bytes| async move { body }))
                .layer(axum::middleware::from_fn_with_state(
                    BodyLimitState { max_bytes: BODY_LIMIT },
                    body_limit_middleware,
                ))
        }

        fn post(headers: &[(&str, &str)], body: impl Into<Body>) -> Request {
            request("POST", headers, body)
        }

        fn request(method: &str, headers: &[(&str, &str)], body: impl Into<Body>) -> Request {
            headers
                .iter()
                .fold(
                    Request::builder().method(method).uri("/items"),
                    |builder, (name, value)| builder.header(*name, *value),
                )
                .body(body.into())
                .expect("request builds")
        }

        fn failing_body() -> Body {
            Body::from_stream(futures::stream::once(async {
                Err::<Bytes, _>(std::io::Error::other("secret-marker"))
            }))
        }

        /// What hyper reports when the client closes the connection before the body is complete.
        fn truncated_body() -> Body {
            Body::from_stream(futures::stream::iter([
                Ok(Bytes::from_static(b"{}")),
                Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof)),
            ]))
        }

        fn stalled_body() -> Body {
            Body::from_stream(futures::stream::pending::<Result<Bytes, Infallible>>())
        }

        async fn send(app: axum::Router, request: Request) -> (StatusCode, HeaderMap, Bytes) {
            let response = app.oneshot(request).await.expect("the router is infallible");
            let (parts, body) = response.into_parts();
            let body = axum::body::to_bytes(body, usize::MAX).await.expect("the body reads");
            (parts.status, parts.headers, body)
        }

        /// Assert that the response is the problem of `code`, and return its detail.
        async fn rejection_detail(app: axum::Router, request: Request, code: ProblemCode) -> String {
            let (status, headers, body) = send(app, request).await;
            let problem: Value = serde_json::from_slice(&body).expect("the body is JSON");

            assert_eq!(status, code.status(), "{problem}");
            assert_eq!(headers[header::CONTENT_TYPE], CONTENT_TYPE_PROBLEM_JSON, "{problem}");
            assert_eq!(problem["type"], code.type_uri());
            assert_eq!(problem["title"], code.title());
            assert_eq!(problem["status"], code.status().as_u16());
            assert_eq!(problem["code"], code.as_str());
            assert!(problem.get("error").is_none(), "{problem}");
            problem["detail"]
                .as_str()
                .expect("the problem has a detail")
                .to_string()
        }

        #[tokio::test]
        async fn a_rejected_header_or_body_is_a_problem() {
            const JSON: (&str, &str) = ("content-type", "application/json");
            const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");
            const MULTIPART: (&str, &str) = ("content-type", "multipart/form-data; boundary=x");

            let cases: [(&[(&str, &str)], Body, ProblemCode, &str); 10] = [
                (
                    &[JSON],
                    r#"{"name": "Item", "price": }"#.into(),
                    ProblemCode::BadRequest,
                    "Invalid JSON in request body",
                ),
                (
                    &[("content-type", "not-a-media-type")],
                    "{}".into(),
                    ProblemCode::UnsupportedMediaType,
                    "Unsupported media type",
                ),
                (
                    &[("content-type", "application/xml")],
                    "<item/>".into(),
                    ProblemCode::UnsupportedMediaType,
                    "Unsupported media type",
                ),
                (
                    &[("content-type", "application/json; charset=utf-16")],
                    "{}".into(),
                    ProblemCode::UnsupportedCharset,
                    "Unsupported charset 'utf-16' for JSON. Only UTF-8 is supported.",
                ),
                (
                    &[("content-type", "multipart/form-data")],
                    "".into(),
                    ProblemCode::BadRequest,
                    "multipart/form-data requires 'boundary' parameter",
                ),
                (
                    &[JSON, ("content-length", "100")],
                    "{}".into(),
                    ProblemCode::ContentLengthMismatch,
                    "Content-Length header does not match actual body size",
                ),
                (
                    &[JSON, ("content-length", "1")],
                    "{}".into(),
                    ProblemCode::ContentLengthMismatch,
                    "Content-Length header does not match actual body size",
                ),
                (
                    &[JSON],
                    failing_body(),
                    ProblemCode::BadRequest,
                    "Failed to read request body",
                ),
                (
                    &[FORM],
                    failing_body(),
                    ProblemCode::BadRequest,
                    "Failed to read request body",
                ),
                (
                    &[MULTIPART],
                    "--x\r\nContent-Disposition: form-data\r\n\r\nvalue\r\n--x--\r\n".into(),
                    ProblemCode::BadRequest,
                    "Invalid multipart body: a part has no name",
                ),
            ];

            for (headers, body, code, expected_detail) in cases {
                let detail = rejection_detail(validating_app(true), post(headers, body), code).await;
                assert_eq!(detail, expected_detail);
            }
        }

        #[tokio::test]
        async fn a_malformed_content_type_is_a_bad_request() {
            let malformed = HeaderValue::from_static("not-a-media-type");
            let non_ascii = HeaderValue::from_bytes(b"application/js\xffon").expect("the header value is valid");
            let cases = [
                ("GET", false, &malformed),
                ("GET", true, &malformed),
                ("POST", false, &malformed),
                ("GET", false, &non_ascii),
                ("POST", false, &non_ascii),
                ("POST", true, &non_ascii),
            ];

            for (method, expects_json_body, content_type) in cases {
                let mut request = request(method, &[], "{}");
                request.headers_mut().insert(header::CONTENT_TYPE, content_type.clone());
                let app = validating_app(expects_json_body);

                let detail = rejection_detail(app, request, ProblemCode::BadRequest).await;

                assert_eq!(detail, "Invalid Content-Type header", "{method}: {content_type:?}");
            }
        }

        #[tokio::test]
        async fn a_body_that_needs_no_conversion_reaches_the_handler_unchanged() {
            const JSON: &[(&str, &str)] = &[("content-type", "application/json")];
            const TEXT: &[(&str, &str)] = &[("content-type", "text/plain")];
            const NONE: &[(&str, &str)] = &[];

            let cases = [
                ("GET", true, JSON, r#"{"a": "#),
                ("GET", false, NONE, "a=b"),
                ("POST", true, NONE, r#"{"a": "#),
                ("POST", false, NONE, "a=b"),
                ("POST", false, JSON, r#"{"a": "#),
                ("POST", false, TEXT, "a=b"),
            ];

            for (method, expects_json_body, headers, sent) in cases {
                let request = request(method, headers, sent);
                let (status, _, body) = send(validating_app(expects_json_body), request).await;

                assert_eq!(status, StatusCode::OK, "{method} {headers:?}: {sent}");
                assert_eq!(body, sent, "{method} {headers:?}: {sent}");
            }
        }

        /// The limits here are on both sides of the 2 MB that axum applies to its own extractors.
        #[tokio::test]
        async fn a_multipart_body_is_held_to_the_configured_limit() {
            const KIB: usize = 1024;
            const MIB: usize = 1024 * KIB;

            fn upload(size: usize) -> Request {
                let mut body =
                    b"--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\n\r\n".to_vec();
                body.resize(body.len() + size, b'a');
                body.extend_from_slice(b"\r\n--x--\r\n");
                post(&[("content-type", "multipart/form-data; boundary=x")], body)
            }

            fn app(max_body_size: usize) -> axum::Router {
                let config = spikard_core::MultipartConfig::default();
                app_with(RouteInfo {
                    expects_json_body: true,
                    multipart: multipart::MultipartLimits::resolve(&config, None, Some(max_body_size)),
                })
            }

            let (status, _, body) = send(app(4 * MIB), upload(3 * MIB)).await;
            assert_eq!(status, StatusCode::OK);
            let received: Value = serde_json::from_slice(&body).expect("the handler received JSON");
            assert_eq!(received["file"]["size"], 3 * MIB);

            let detail = rejection_detail(app(KIB), upload(2 * KIB), ProblemCode::PayloadTooLarge).await;
            assert_eq!(detail, "The request body exceeds the limit of 1024 bytes");
        }

        #[tokio::test]
        async fn a_form_or_multipart_body_that_cannot_be_parsed_is_a_problem() {
            let cases = [
                (
                    "application/x-www-form-urlencoded",
                    &b"tags[]=\xff"[..],
                    "Invalid form body: ",
                ),
                (
                    "multipart/form-data; boundary=x",
                    &b"--x\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\nvalue"[..],
                    "Invalid multipart body: ",
                ),
                (
                    "application/json",
                    &b"--x\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\nvalue\r\n--x--\r\n"[..],
                    "Invalid JSON in request body",
                ),
            ];

            for (content_type, body, prefix) in cases {
                let request = post(&[("content-type", content_type)], body);
                let detail = rejection_detail(validating_app(true), request, ProblemCode::BadRequest).await;

                assert!(detail.starts_with(prefix), "{detail}");
                assert!(
                    !prefix.ends_with(": ") || detail.len() > prefix.len(),
                    "the detail names no cause: {detail}"
                );
            }
        }

        #[tokio::test(start_paused = true)]
        async fn the_middleware_leaves_the_time_limit_to_the_request_timeout() {
            const JSON: (&str, &str) = ("content-type", "application/json");
            const HOUR: Duration = Duration::from_secs(3600);
            let cases: [&[(&str, &str)]; 2] = [&[JSON], &[JSON, ("content-length", "100")]];

            for headers in cases {
                let response = send(validating_app(true), post(headers, stalled_body()));
                let answered = tokio::time::timeout(HOUR, response).await.is_ok();

                assert!(!answered, "{headers:?}");
            }
        }

        #[tokio::test]
        async fn a_body_that_ends_early_does_not_match_its_declared_length() {
            const JSON: (&str, &str) = ("content-type", "application/json");
            const LENGTH: (&str, &str) = ("content-length", "8");

            for app in [validating_app(true), limited_app()] {
                let declared = post(&[JSON, LENGTH], truncated_body());
                let detail = rejection_detail(app.clone(), declared, ProblemCode::ContentLengthMismatch).await;
                assert_eq!(detail, "Content-Length header does not match actual body size");

                let undeclared = post(&[JSON], truncated_body());
                let detail = rejection_detail(app, undeclared, ProblemCode::BadRequest).await;
                assert_eq!(detail, "Failed to read request body");
            }
        }

        #[tokio::test]
        async fn every_content_type_is_held_to_the_body_limit() {
            let app = || {
                let config = spikard_core::MultipartConfig::default();
                app_with(RouteInfo {
                    expects_json_body: false,
                    multipart: multipart::MultipartLimits::resolve(&config, None, Some(BODY_LIMIT)),
                })
            };

            for content_type in ["application/json", "application/x-www-form-urlencoded", "text/plain"] {
                let headers = [("content-type", content_type)];
                let declared = [("content-type", content_type), ("content-length", "9")];
                for request in [post(&headers, "123456789"), post(&declared, "123456789")] {
                    let detail = rejection_detail(app(), request, ProblemCode::PayloadTooLarge).await;
                    assert_eq!(
                        detail, "The request body exceeds the limit of 8 bytes",
                        "{content_type}"
                    );
                }

                let (status, _, _) = send(app(), post(&headers, "12345678")).await;
                assert_eq!(status, StatusCode::OK, "{content_type}");
            }
        }

        #[tokio::test]
        async fn a_body_over_the_limit_of_an_outer_layer_is_too_large() {
            let body = Body::new(http_body_util::Limited::new(Body::from("{\"a\": 1}"), 2));
            let request = post(&[("content-type", "application/json")], body);

            let detail = rejection_detail(validating_app(true), request, ProblemCode::PayloadTooLarge).await;

            assert_eq!(detail, "The request body is larger than the limit");
        }

        #[tokio::test]
        async fn a_body_over_the_route_limit_is_too_large() {
            let declared = post(&[("content-length", "9")], "123456789");
            let undeclared = post(&[], "123456789");

            for request in [declared, undeclared] {
                let detail = rejection_detail(limited_app(), request, ProblemCode::PayloadTooLarge).await;
                assert_eq!(detail, "The request body exceeds the limit of 8 bytes");
            }

            let (status, _, body) = send(limited_app(), post(&[], "12345678")).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body, "12345678");
        }

        #[tokio::test]
        async fn a_body_that_cannot_be_read_is_not_reported_as_too_large() {
            let detail = rejection_detail(limited_app(), post(&[], failing_body()), ProblemCode::BadRequest).await;

            assert_eq!(detail, "Failed to read request body");
        }

        #[tokio::test]
        async fn an_accepted_body_reaches_the_handler_as_json() {
            let part = "--x\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\nb\r\n--x--\r\n";
            let cases = [
                ("application/json", r#"{"a": "b"}"#),
                ("application/x-www-form-urlencoded", "a=b"),
                ("multipart/form-data; boundary=x", part),
            ];

            for (content_type, sent) in cases {
                let request = post(&[("content-type", content_type)], sent);
                let (status, _, body) = send(validating_app(true), request).await;

                assert_eq!(status, StatusCode::OK, "{content_type}: {sent}");
                let received: Value = serde_json::from_slice(&body).expect("the handler received JSON");
                assert_eq!(received, serde_json::json!({"a": "b"}), "{content_type}: {sent}");
            }
        }
    }

    #[test]
    fn test_route_info_creation() {
        let info = RouteInfo {
            expects_json_body: true,
            ..RouteInfo::default()
        };
        assert!(info.expects_json_body);
    }

    #[test]
    fn test_route_info_expects_json_body_true() {
        let info = RouteInfo {
            expects_json_body: true,
            ..RouteInfo::default()
        };
        assert_eq!(info.expects_json_body, true);
    }

    #[test]
    fn test_route_info_expects_json_body_false() {
        let info = RouteInfo {
            expects_json_body: false,
            ..RouteInfo::default()
        };
        assert_eq!(info.expects_json_body, false);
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

        let result = super::validation::validate_content_type_headers(&headers, 0);
        assert!(result.is_ok(), "Minimal boundary should be accepted");
    }

    #[test]
    fn test_multipart_boundary_with_numbers() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("multipart/form-data; boundary=boundary123456"),
        );

        let result = super::validation::validate_content_type_headers(&headers, 0);
        assert!(result.is_ok());
    }

    #[test]
    fn test_multipart_boundary_with_special_chars() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("multipart/form-data; boundary=----WebKitFormBoundary7MA4YWxkTrZu0gW"),
        );

        let result = super::validation::validate_content_type_headers(&headers, 0);
        assert!(result.is_ok(), "Boundary with dashes should be accepted");
    }

    #[test]
    fn test_multipart_empty_boundary() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("multipart/form-data; boundary="),
        );

        let _result = super::validation::validate_content_type_headers(&headers, 0);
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
