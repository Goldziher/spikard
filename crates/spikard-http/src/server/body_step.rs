//! Step 10: reading the request body.

use super::pipeline::RouteRuntime;
use crate::RequestData;
use crate::error::Error;
use crate::middleware::read_within_limit;
use crate::middleware::urlencoded::{FormValues, parse_urlencoded};
use crate::middleware::validation::{
    ContentTypeKind, validate_content_length, validate_content_type_headers_and_classify, validate_json_content_type,
};
use crate::middleware::{multipart, validation};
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
/// matters only for `POST`, `PUT` and `PATCH`.
///
/// # Errors
///
/// Returns [`Error::MalformedBody`], [`Error::ContentLengthMismatch`], [`Error::PayloadTooLarge`],
/// [`Error::UnsupportedMediaType`], [`Error::BadRequest`] or [`Error::Rejected`].
pub(crate) async fn read(runtime: &RouteRuntime, mut request: RequestData, body: Body) -> Result<RequestData, Error> {
    runtime.probe.record(super::layers::Step::BodyRead);

    let expects_body = matches!(*request.method(), Method::POST | Method::PUT | Method::PATCH);
    if !expects_body && body.is_end_stream() {
        request.mark_body_read(Bytes::new());
        return Ok(request);
    }

    let route = &runtime.route;
    let expects_json = route.expects_json_body || route.request_validator.is_some();
    if expects_json {
        validate_json_content_type(request.headers())?;
    }
    let kind = validate_content_type_headers_and_classify(request.headers(), 0)?;

    let bytes = read_within_limit(request.headers(), body, runtime.policy.body_limit, |_| {
        Error::BadRequest {
            detail: "Failed to read request body".to_string(),
        }
    })
    .await?;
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
        Some(ContentTypeKind::Json) if runtime.parses_json() => parse_json(&request)?,
        None if expects_json => parse_json(&request)?,
        Some(ContentTypeKind::Json | ContentTypeKind::Other) | None => {}
    }
    Ok(request)
}

/// Whether the request is a gRPC call, whose body no JSON schema describes.
pub(super) fn is_grpc(request: &RequestData) -> bool {
    request.content_type().is_some_and(validation::is_grpc_str)
}

/// Parse the body, so that a malformed one ends the request here. The request keeps the result.
fn parse_json(request: &RequestData) -> Result<(), Error> {
    match request.json() {
        Ok(_) => Ok(()),
        Err(_) => Err(Error::MalformedBody {
            detail: "Invalid JSON in request body".to_string(),
        }),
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
        let cases: [(Route, Option<&'static str>, &'static str, ProblemCode); 7] = [
            (plain(), Some(JSON), "{", ProblemCode::BadRequest),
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
