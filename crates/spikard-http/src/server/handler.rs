//! ValidatingHandler wrapper that executes request/parameter validation before handler

use crate::error::Error;
use crate::handler_trait::{Handler, HandlerCapabilities, HandlerResult, RequestData};
use crate::middleware::validation::{is_form_urlencoded_str, is_grpc_str, is_json_like_str, is_multipart_str};
use crate::server::request_extraction::extract_headers;
use futures::FutureExt;
use serde_json::{Map, Value};
use spikard_core::{BodyError, ParameterValidator, SchemaValidator};
use std::collections::HashMap;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::pin::Pin;
use std::sync::Arc;

/// Default content type for file parts that declare none.
const DEFAULT_FILE_CONTENT_TYPE: &str = "application/octet-stream";

/// Extract the `boundary` parameter value from a `multipart/form-data` Content-Type string.
///
/// Returns `None` when the header is absent or malformed.
fn extract_boundary(content_type: &str) -> Option<String> {
    let bytes = content_type.as_bytes();
    let needle = b"boundary=";
    let mut i = 0usize;
    while i + needle.len() <= bytes.len() {
        if bytes[i..i + needle.len()].eq_ignore_ascii_case(needle) {
            let rest = &bytes[i + needle.len()..];
            let (start, end_fn): (usize, fn(&u8) -> bool) = if rest.first() == Some(&b'"') {
                (1, |b: &u8| *b == b'"')
            } else {
                (0, |b: &u8| *b == b';' || *b == b' ' || *b == b'\t')
            };
            let end = rest[start..].iter().position(end_fn).unwrap_or(rest.len() - start) + start;
            let boundary = std::str::from_utf8(&rest[start..end]).ok()?.trim().to_string();
            if boundary.is_empty() {
                return None;
            }
            return Some(boundary);
        }
        i += 1;
    }
    None
}

/// Detect a multipart body by sniffing for the leading `--<boundary>` marker.
///
/// Returns `true` when the first non-empty line of the body begins with `--`
/// followed by at least one boundary-token character. RFC 7578 multipart
/// payloads always start this way, so the check has no false negatives for
/// well-formed bodies; it has rare false positives (a body that legitimately
/// begins with `--…`), but the downstream parser will return a structured
/// 400 in that case rather than misrouting the request.
///
/// This is a fallback used when the `Content-Type` header is missing or does
/// not contain the boundary — notably the Ruby Net::HTTP `multipart-post`
/// client wraps its boundary in an unusual format that some test wrappers
/// strip during fixture replay. Header-driven dispatch is preferred.
fn looks_like_multipart(raw_bytes: &bytes::Bytes) -> bool {
    let mut iter = raw_bytes.iter();
    while let Some(&b) = iter.next() {
        if b == b'\r' || b == b'\n' {
            continue;
        }
        if b != b'-' {
            return false;
        }
        return matches!(iter.next(), Some(b'-'))
            && iter
                .next()
                .is_some_and(|&c| c != b'\r' && c != b'\n' && c != b' ' && c != b'\t');
    }
    false
}

/// Extract the boundary token from the leading `--<boundary>` line of a
/// multipart body, suitable for synthesising a Content-Type when the header
/// did not carry the boundary parameter.
///
/// Returns `None` when the body does not begin with a CRLF-terminated
/// `--<boundary>` line. The returned token excludes the leading `--` and
/// trailing CRLF.
fn extract_boundary_from_body(raw_bytes: &bytes::Bytes) -> Option<String> {
    let bytes = raw_bytes.as_ref();
    let mut start = 0usize;
    while start < bytes.len() && (bytes[start] == b'\r' || bytes[start] == b'\n') {
        start += 1;
    }
    if bytes.get(start)? != &b'-' || bytes.get(start + 1)? != &b'-' {
        return None;
    }
    let token_start = start + 2;
    let mut end = token_start;
    while end < bytes.len() {
        let c = bytes[end];
        if c == b'\r' || c == b'\n' || c == b' ' || c == b'\t' {
            break;
        }
        end += 1;
    }
    if end == token_start {
        return None;
    }
    let token = std::str::from_utf8(&bytes[token_start..end]).ok()?.to_string();
    if token.is_empty() { None } else { Some(token) }
}

/// Parse a `multipart/form-data` body into a `serde_json::Value::Object`.
///
/// Field mapping:
/// - Text fields (no `filename` in Content-Disposition): `Value::String(text)`
/// - File fields: the object built by
///   [`file_part_to_json`](crate::middleware::multipart::file_part_to_json)
///
/// # Errors
/// Returns [`Error::MalformedBody`] when the multipart stream is malformed or
/// the boundary is missing.
async fn parse_multipart_body(raw_bytes: &bytes::Bytes, content_type: &str) -> Result<Value, Error> {
    let boundary = extract_boundary(content_type).ok_or_else(|| Error::MalformedBody {
        detail: "multipart/form-data missing boundary parameter".to_string(),
    })?;

    let stream = futures::stream::once(async { Ok::<_, std::convert::Infallible>(raw_bytes.clone()) });
    let mut multipart = multer::Multipart::new(stream, boundary);

    let mut object: Map<String, Value> = Map::new();

    loop {
        match multipart.next_field().await {
            Ok(Some(field)) => {
                let name = field.name().unwrap_or("").to_string();
                let filename = field.file_name().map(str::to_string);
                let part_content_type = field
                    .content_type()
                    .map(|m| m.as_ref().to_string())
                    .unwrap_or_else(|| DEFAULT_FILE_CONTENT_TYPE.to_string());

                let data = field.bytes().await.map_err(|e| invalid_multipart_body(&e))?;

                let value = if let Some(fname) = filename {
                    crate::middleware::multipart::file_part_to_json(&fname, &part_content_type, &data)
                } else {
                    let text = String::from_utf8_lossy(&data).into_owned();
                    Value::String(text)
                };

                object.insert(name, value);
            }
            Ok(None) => break,
            Err(e) => return Err(invalid_multipart_body(&e)),
        }
    }

    Ok(Value::Object(object))
}

fn invalid_multipart_body(error: &multer::Error) -> Error {
    Error::MalformedBody {
        detail: format!("Invalid multipart body: {error}"),
    }
}

/// Parse a multipart or url-encoded body.
///
/// Returns `None` for any other body.
async fn parse_form(request: &RequestData) -> Result<Option<Value>, Error> {
    let raw_bytes = request.body();
    let content_type = request.content_type();

    if let Some(content_type) = content_type
        && is_multipart_str(content_type)
        && extract_boundary(content_type).is_some()
    {
        return parse_multipart_body(raw_bytes, content_type).await.map(Some);
    }
    if looks_like_multipart(raw_bytes)
        && let Some(boundary) = extract_boundary_from_body(raw_bytes)
    {
        let content_type = format!("multipart/form-data; boundary={boundary}");
        return parse_multipart_body(raw_bytes, &content_type).await.map(Some);
    }
    if content_type.is_some_and(is_form_urlencoded_str) {
        return serde_qs::from_bytes::<Value>(raw_bytes)
            .map(Some)
            .map_err(|e| Error::MalformedBody {
                detail: format!("Invalid form body: {e}"),
            });
    }
    Ok(None)
}

/// Parse a JSON body, so that [`RequestData::json`] returns it.
fn parse_json(request: &mut RequestData) -> Result<(), Error> {
    let invalid = || Error::MalformedBody {
        detail: "Invalid JSON in request body".to_string(),
    };
    match request.json() {
        Ok(_) => return Ok(()),
        // ~keep A request schema applies to the body whatever content type the client declares.
        Err(BodyError::NotJson { .. }) => {}
        Err(_) => return Err(invalid()),
    }
    let value = serde_json::from_slice(request.body()).map_err(|_| invalid())?;
    request.set_parsed_body(value);
    Ok(())
}

/// Wrapper that runs request/parameter validation before calling the user handler.
pub(crate) struct ValidatingHandler {
    inner: Arc<dyn Handler>,
    capabilities: HandlerCapabilities,
    route: Arc<str>,
    injects_dependencies: bool,
    request_validator: Option<Arc<SchemaValidator>>,
    parameter_validator: Option<ParameterValidator>,
}

impl ValidatingHandler {
    /// Create a new validating handler wrapping the inner handler with schema validators
    pub fn new(inner: Arc<dyn Handler>, route: &crate::Route) -> Self {
        Self {
            capabilities: inner.capabilities(),
            route: route.path.as_str().into(),
            injects_dependencies: !route.handler_dependencies.is_empty(),
            inner,
            request_validator: route.request_validator.clone(),
            parameter_validator: route.parameter_validator.clone(),
        }
    }
}

impl Handler for ValidatingHandler {
    fn capabilities(&self) -> HandlerCapabilities {
        self.capabilities.clone()
    }

    fn call(&self, mut request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            request.set_route(Arc::clone(&self.route));
            let is_grpc = request.content_type().is_some_and(is_grpc_str);

            if !is_grpc && !request.body().is_empty() {
                let form = parse_form(&request).await?;
                if let Some(form) = form {
                    request.set_parsed_body(form);
                } else if self.request_validator.is_some()
                    || (self.capabilities.parsed_body && request.content_type().is_some_and(is_json_like_str))
                {
                    parse_json(&mut request)?;
                }
            }

            if let Some(validator) = &self.request_validator
                && !is_grpc
            {
                validator.validate(request.json()?)?;
            }

            if let Some(validator) = &self.parameter_validator
                && self.capabilities.parameters_validated
            {
                let headers = if validator.requires_headers() {
                    extract_headers(request.headers())
                } else {
                    HashMap::new()
                };
                let validated = validator.validate_and_extract(
                    request.query(),
                    request.raw_query(),
                    request.path_params(),
                    &headers,
                    request.cookies(),
                )?;
                request.set_validated_params(validated);
            }

            // ~keep A dependency factory reads the full request, so `DependencyInjectingHandler` does this after it.
            if !self.injects_dependencies {
                self.capabilities.restrict(&mut request);
            }

            match AssertUnwindSafe(async { self.inner.call(request).await })
                .catch_unwind()
                .await
            {
                Ok(result) => result,
                Err(payload) => Err(Error::from_panic(payload.as_ref())),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::CONTENT_TYPE;
    use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
    use bytes::Bytes;
    use serde_json::json;
    use spikard_core::{HttpResponse, ResponseBody};
    use std::collections::HashMap;
    use std::sync::Arc;

    /// The status and the body that the client receives for an error
    fn rendered(error: Error) -> (StatusCode, String) {
        let body = error.to_problem().to_json().expect("a problem serializes");
        (error.status(), body)
    }

    fn json_body(response: &HttpResponse) -> Value {
        match response.body() {
            ResponseBody::Json(value) => value.clone(),
            other => panic!("expected a JSON body, got {other:?}"),
        }
    }

    fn multipart_content_type(boundary: &str) -> HeaderValue {
        HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}")).expect("a header value")
    }

    /// Create a minimal RequestData for testing
    fn create_request_data(body: Value) -> RequestData {
        RequestData::builder(Method::POST, Uri::from_static("/test"))
            .json(body)
            .build()
    }

    /// Create RequestData with raw body bytes
    fn create_request_data_with_raw_body(raw_body: Vec<u8>) -> RequestData {
        RequestData::builder(Method::POST, Uri::from_static("/test"))
            .body(Bytes::from(raw_body))
            .build()
    }

    /// Success handler that echoes request body
    struct SuccessEchoHandler;

    impl Handler for SuccessEchoHandler {
        fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async move {
                let response = HttpResponse::json(request_data.json().cloned().unwrap_or_default());
                Ok(response)
            })
        }
    }

    /// Panic handler for testing panic recovery
    struct PanicHandlerImpl;

    impl Handler for PanicHandlerImpl {
        fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async move {
                panic!("Intentional panic for testing");
            })
        }
    }

    /// Test 1: Handler with no validators passes through to inner handler
    #[tokio::test]
    async fn test_no_validation_passes_through() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({"name": "Alice"}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_ok(), "Handler should succeed without validators");
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    /// Test 1b: JSON body is parsed even without request schema validation.
    #[tokio::test]
    async fn test_json_body_parsed_without_request_validator() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let request_data = RequestData::builder(Method::POST, Uri::from_static("/test"))
            .headers(headers)
            .body(Bytes::from(br#"{"name":"Alice"}"#.to_vec()))
            .build();

        let response = validator_handler
            .call(request_data)
            .await
            .expect("handler should succeed");
        let echoed = json_body(&response);
        assert_eq!(echoed["name"], "Alice");
    }

    /// Test 2: Request body validation - Valid input passes
    #[tokio::test]
    async fn test_request_body_validation_valid() {
        let schema = json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"},
                "age": {"type": "integer"}
            },
            "required": ["name"]
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({"name": "Alice", "age": 30}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_ok(), "Valid request should pass validation");
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    /// Test 3: Request body validation - Invalid input returns 422
    #[tokio::test]
    async fn test_request_body_validation_invalid() {
        let schema = json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"}
            },
            "required": ["name"]
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({"age": 30}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err(), "Invalid request should fail validation");
        let (status, body) = rendered(result.unwrap_err());
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "Should return 422 for validation error"
        );

        let problem: serde_json::Value = serde_json::from_str(&body).expect("Should parse as JSON");
        assert_eq!(
            problem["type"],
            "https://goldziher.github.io/spikard/errors/validation-error"
        );
        assert_eq!(problem["title"], "Request Validation Failed");
        assert_eq!(problem["status"], 422);
        assert!(problem["errors"].is_array(), "Should contain errors array extension");
        assert!(
            problem["errors"][0]["loc"][0] == "body",
            "Error location should start with 'body'"
        );
    }

    /// Test 4: JSON parsing error returns 400
    #[tokio::test]
    async fn test_json_parsing_error() {
        let schema = json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"}
            }
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data_with_raw_body(b"{invalid json}".to_vec());

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err(), "Invalid JSON should fail");
        let (status, body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            body.contains("Invalid JSON"),
            "Error message should mention invalid JSON"
        );
    }

    /// Test 5: Panic handling - Inner handler panic is caught and returns 500
    #[tokio::test]
    async fn test_panic_handling() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            ..Default::default()
        };

        let inner = Arc::new(PanicHandlerImpl);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err(), "Panicking handler should return error");
        let (status, body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "Panic should return 500");

        let error: serde_json::Value = serde_json::from_str(&body).expect("Should parse as JSON");
        assert_eq!(error["code"], "internal_server_error");
        assert_eq!(error["detail"], "The server failed to process the request");
    }

    /// Test 6: Raw body parsing - Body is parsed on-demand from raw_body
    #[tokio::test]
    async fn test_raw_body_parsing() {
        let schema = json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"}
            },
            "required": ["name"]
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let raw_body_json = br#"{"name":"Bob"}"#;
        let request_data = create_request_data_with_raw_body(raw_body_json.to_vec());

        let result = validator_handler.call(request_data).await;

        assert!(result.is_ok(), "Raw body should be parsed successfully");
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    /// Test 7: Multiple validation error details in response
    #[tokio::test]
    async fn test_multiple_validation_errors() {
        let schema = json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"},
                "email": {"type": "string", "format": "email"},
                "age": {"type": "integer", "minimum": 0}
            },
            "required": ["name", "email", "age"]
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({"age": -5}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err());
        let (status, body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

        let problem: serde_json::Value = serde_json::from_str(&body).expect("Should parse as JSON");
        let errors = problem["errors"].as_array().expect("Should have errors array");
        assert!(
            errors.len() >= 2,
            "Should have multiple validation errors: got {}",
            errors.len()
        );
    }

    /// Test 8: Type mismatch in request body
    #[tokio::test]
    async fn test_type_mismatch_validation() {
        let schema = json!({
            "type": "object",
            "properties": {
                "age": {"type": "integer"}
            },
            "required": ["age"]
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({"age": "thirty"}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err());
        let (status, body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

        let problem: serde_json::Value = serde_json::from_str(&body).expect("Should parse as JSON");
        let errors = problem["errors"].as_array().expect("Should have errors array");
        assert!(!errors.is_empty());
        assert_eq!(errors[0]["loc"][1], "age");
    }

    /// Test 9: Successfully validates empty body when not required
    #[tokio::test]
    async fn test_empty_body_validation_optional() {
        let schema = json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"}
            }
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_ok(), "Empty body should be valid when no fields are required");
    }

    /// Test 10: Parameter validation with empty validators passes through
    #[tokio::test]
    async fn test_parameter_validation_empty() {
        let param_validator = spikard_core::ParameterValidator::new(json!({})).expect("Valid empty schema");

        let route = spikard_core::Route {
            path: "/search".to_string(),
            handler_name: "search_handler".to_string(),
            parameter_validator: Some(param_validator),
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_ok());
    }

    /// Test 11: Request body is null when raw_body is None
    #[tokio::test]
    async fn test_null_body_with_no_raw_body() {
        let schema = json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"}
            }
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = RequestData::builder(Method::POST, Uri::from_static("/test"))
            .body(Bytes::new())
            .build();

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err(), "Null body with no raw_body should fail");
    }

    /// Test 12: Panic error serialization has correct JSON structure
    #[tokio::test]
    async fn test_panic_error_json_structure() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            ..Default::default()
        };

        let inner = Arc::new(PanicHandlerImpl);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err());
        let (status, body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);

        let error: serde_json::Value = serde_json::from_str(&body).expect("Should parse as JSON");
        assert_eq!(error["code"], "internal_server_error");
        assert_eq!(error["title"], "Internal Server Error");
        assert_eq!(error["status"], 500);
    }

    /// Test 13: Handler receives request and request_data unchanged
    #[tokio::test]
    async fn test_handler_receives_correct_data() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let original_body = json!({"test": "data"});
        let request_data = create_request_data(original_body.clone());

        let result = validator_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    /// Test 14: Raw body parsing when body is null and raw_body exists
    #[tokio::test]
    async fn test_raw_body_parsing_when_body_null() {
        let schema = json!({
            "type": "object",
            "properties": {
                "id": {"type": "integer"}
            },
            "required": ["id"]
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = RequestData::builder(Method::POST, Uri::from_static("/test"))
            .body(Bytes::from(br#"{"id":42}"#.to_vec()))
            .build();

        let result = validator_handler.call(request_data).await;

        assert!(result.is_ok(), "Should parse raw_body and validate successfully");
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    /// Test 15: Validation error returns correct status code (422)
    #[tokio::test]
    async fn test_validation_error_status_code() {
        let schema = json!({
            "type": "object",
            "properties": {
                "count": {"type": "integer", "minimum": 1}
            },
            "required": ["count"]
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({"count": 0}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err());
        let (status, _body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    /// Test 16: Invalid JSON parsing returns 400 status
    #[tokio::test]
    async fn test_invalid_json_parsing_status() {
        let schema = json!({"type": "object"});
        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data_with_raw_body(b"[invalid]".to_vec());

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err());
        let (status, _body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    /// Test 17: Handler clones inner handler Arc correctly
    #[tokio::test]
    async fn test_inner_handler_arc_cloning() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let original_arc_ptr = Arc::as_ptr(&inner);

        let validator_handler = ValidatingHandler::new(inner.clone(), &route);

        let request_data = create_request_data(json!({"data": "test"}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_ok());
        assert_eq!(Arc::as_ptr(&inner), original_arc_ptr);
    }

    /// Test 18: Panic during panic error serialization falls back to hardcoded JSON
    #[tokio::test]
    async fn test_panic_error_serialization_fallback() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            ..Default::default()
        };

        let inner = Arc::new(PanicHandlerImpl);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(
            matches!(&error, Error::Panic { message } if message == "Intentional panic for testing"),
            "the error should keep the panic message: {error:?}"
        );

        let (_status, body) = rendered(error);
        assert!(!body.contains("Intentional panic"), "the body must not show it: {body}");
    }

    /// Test 19: Validation error body is valid JSON
    #[tokio::test]
    async fn test_validation_error_body_is_json() {
        let schema = json!({
            "type": "object",
            "properties": {
                "email": {"type": "string", "format": "email"}
            },
            "required": ["email"]
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err());
        let (_status, body) = rendered(result.unwrap_err());

        let parsed: serde_json::Value = serde_json::from_str(&body).expect("Validation error body must be valid JSON");
        assert!(parsed.is_object(), "Validation error body should be a JSON object");
    }

    /// Test 20: No validators means handler executes without validation
    #[tokio::test]
    async fn test_no_validators_executes_handler_directly() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({"any": "data", "is": "ok"}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_ok(), "Without validators, any data should pass through");
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    /// Test 21: Handler correctly uses path params, headers, and cookies from request data
    #[tokio::test]
    async fn test_handler_with_path_headers_cookies() {
        let route = spikard_core::Route {
            path: "/api/{id}".to_string(),
            handler_name: "handler".to_string(),
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let mut request_data = create_request_data(json!({}));
        request_data.set_path_params(HashMap::from([("id".to_string(), "123".to_string())]));
        request_data
            .headers_mut()
            .insert("x-custom", HeaderValue::from_static("header-value"));
        request_data.set_cookies(HashMap::from([("session".to_string(), "abc123".to_string())]));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_ok());
    }

    /// Test 22: Panic in handler produces correct status 500
    #[tokio::test]
    async fn test_panic_produces_500_status() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            ..Default::default()
        };

        let inner = Arc::new(PanicHandlerImpl);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err());
        let (status, _body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }

    /// Test 23: Valid JSON but invalid schema should fail validation
    #[tokio::test]
    async fn test_valid_json_invalid_schema() {
        let schema = json!({
            "type": "object",
            "properties": {
                "price": {"type": "number", "minimum": 0, "maximum": 1000}
            },
            "required": ["price"]
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({"price": 2000.0}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err(), "Should fail schema validation");
        let (status, _body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    /// Test 24: Empty raw body bytes with validator
    #[tokio::test]
    async fn test_empty_raw_body_bytes() {
        let schema = json!({
            "type": "object"
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data_with_raw_body(vec![]);

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err(), "Empty raw body should fail JSON parsing");
        let (status, _body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    /// Test 25: JSON parsing error message contains useful info
    #[tokio::test]
    async fn test_json_parsing_error_message() {
        let schema = json!({"type": "object"});
        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data_with_raw_body(b"not valid json}}".to_vec());

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err());
        let (_status, body) = rendered(result.unwrap_err());
        assert!(
            body.contains("Invalid JSON"),
            "Error message should mention invalid JSON"
        );
    }

    /// Test 26: Nested object validation in request body
    #[tokio::test]
    async fn test_nested_object_validation() {
        let schema = json!({
            "type": "object",
            "properties": {
                "user": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string"},
                        "age": {"type": "integer"}
                    },
                    "required": ["name"]
                }
            },
            "required": ["user"]
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({"user": {"age": 30}}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err());
        let (status, body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

        let problem: serde_json::Value = serde_json::from_str(&body).expect("Should parse as JSON");
        assert!(problem["errors"].is_array(), "Should contain errors array");
    }

    /// Test 27: Array validation in request body
    #[tokio::test]
    async fn test_array_validation() {
        let schema = json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "items": {"type": "string"}
                }
            },
            "required": ["items"]
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({"items": ["a", "b", "c"]}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_ok(), "Valid array should pass validation");
    }

    /// Test 28: Array with wrong item type validation error
    #[tokio::test]
    async fn test_array_wrong_item_type() {
        let schema = json!({
            "type": "object",
            "properties": {
                "tags": {
                    "type": "array",
                    "items": {"type": "string"}
                }
            },
            "required": ["tags"]
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({"tags": ["tag1", 42, "tag3"]}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err(), "Array with wrong item type should fail");
        let (status, _body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    /// Test 29: Unwind safety with concurrent handler execution
    #[tokio::test]
    async fn test_concurrent_panic_handling() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            ..Default::default()
        };

        let inner = Arc::new(PanicHandlerImpl);
        let validator_handler = Arc::new(ValidatingHandler::new(inner, &route));

        let mut join_handles = vec![];

        for i in 0..5 {
            let shared_handler = validator_handler.clone();
            let handle = tokio::spawn(async move {
                let request_data = create_request_data(json!({"id": i}));

                let result = shared_handler.call(request_data).await;
                assert!(result.is_err(), "Each concurrent panic should be caught");

                let (status, _body) = rendered(result.unwrap_err());
                assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
            });

            join_handles.push(handle);
        }

        for handle in join_handles {
            handle.await.expect("Concurrent test should complete");
        }
    }

    /// Test for multipart body parsing - happy path with text and file fields
    #[tokio::test]
    async fn test_multipart_body_parsed_with_validator() {
        let schema = serde_json::json!({
            "type": "object",
            "properties": {
                "title": {"type": "string"},
                "doc": {
                    "type": "object",
                    "properties": {
                        "filename": {"type": "string"},
                        "size": {"type": "integer"},
                        "content": {"type": "string"},
                        "content_type": {"type": "string"}
                    }
                }
            },
            "required": ["title", "doc"]
        });
        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/upload".to_string(),
            handler_name: "upload_handler".to_string(),
            request_validator: Some(validator),
            ..Default::default()
        };

        let boundary = "TestBoundary1234";
        let body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"title\"\r\n\r\nhello\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"doc\"; filename=\"doc.txt\"\r\nContent-Type: text/plain\r\n\r\nhi there\r\n\
             --{boundary}--\r\n"
        );

        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, multipart_content_type(boundary));

        let request_data = RequestData::builder(Method::POST, Uri::from_static("/upload"))
            .headers(headers)
            .body(Bytes::from(body.into_bytes()))
            .build();

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let result = validator_handler.call(request_data).await;
        assert!(
            result.is_ok(),
            "multipart upload should pass validation: {:?}",
            result.err()
        );

        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let parsed = json_body(&response);

        assert_eq!(parsed["title"], "hello", "text field should be bare string");
        assert_eq!(parsed["doc"]["filename"], "doc.txt");
        assert_eq!(parsed["doc"]["content"], "hi there");
        assert_eq!(parsed["doc"]["content_type"], "text/plain");
        assert_eq!(parsed["doc"]["size"], 8);
    }

    /// Routes without a schema validator must still parse multipart bodies so the
    /// handler receives named parts instead of a null body. Reproduces the Ruby
    /// optional/PDF file-upload tests that 500'd before this dispatch was lifted
    /// out of the validator guard.
    #[tokio::test]
    async fn test_multipart_body_parsed_without_request_validator() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/upload".to_string(),
            handler_name: "upload_handler".to_string(),
            ..Default::default()
        };

        let boundary = "TestBoundary1234";
        let body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"optional.txt\"\r\nContent-Type: text/plain\r\n\r\noptional file content here\r\n\
             --{boundary}--\r\n"
        );

        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, multipart_content_type(boundary));

        let request_data = RequestData::builder(Method::POST, Uri::from_static("/upload"))
            .headers(headers)
            .body(Bytes::from(body.into_bytes()))
            .build();

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let response = validator_handler
            .call(request_data)
            .await
            .expect("multipart without validator must reach handler");
        let parsed = json_body(&response);
        assert_eq!(parsed["file"]["filename"], "optional.txt");
        assert_eq!(parsed["file"]["content"], "optional file content here");
        assert_eq!(parsed["file"]["content_type"], "text/plain");
    }

    /// Ruby Net::HTTP sets Content-Type to application/json for multipart payloads
    /// when no explicit boundary header is provided. Body-sniff fallback must recover
    /// the boundary from the leading `--<boundary>` marker so the handler still sees
    /// parsed parts. Reproduces the rc.11 ruby multipart_spec 500.
    #[tokio::test]
    async fn test_multipart_body_sniffed_without_validator_and_wrong_content_type() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/upload".to_string(),
            handler_name: "upload_handler".to_string(),
            ..Default::default()
        };

        let body = "--alef-boundary\r\nContent-Disposition: form-data; name=\"file\"; filename=\"optional.txt\"\r\nContent-Type: text/plain\r\n\r\noptional file content here\r\n--alef-boundary--\r\n";

        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

        let request_data = RequestData::builder(Method::POST, Uri::from_static("/upload"))
            .headers(headers)
            .body(Bytes::from(body.as_bytes().to_vec()))
            .build();

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let response = validator_handler
            .call(request_data)
            .await
            .expect("sniffed multipart should reach handler");
        let parsed = json_body(&response);
        assert_eq!(parsed["file"]["filename"], "optional.txt");
        assert_eq!(parsed["file"]["content"], "optional file content here");
    }

    /// Routes without a validator and a `multipart/form-data` header lacking a
    /// boundary parameter must NOT attempt to parse the body — the SUT in
    /// Python/Rust upload e2e tests sends exactly that shape and expects to read
    /// raw bytes itself. Regression for rc.12 CI E2E where the no-validator
    /// path attempted parse_multipart_body with no boundary and 400'd.
    #[tokio::test]
    async fn test_multipart_header_without_boundary_no_validator_leaves_body_null() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/upload".to_string(),
            handler_name: "upload_handler".to_string(),
            ..Default::default()
        };

        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("multipart/form-data"));

        let request_data = RequestData::builder(Method::POST, Uri::from_static("/upload"))
            .headers(headers)
            .body(Bytes::from(
                br#"{"file":{"content":"raw","filename":"f.txt"}}"#.to_vec(),
            ))
            .build();

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let response = validator_handler
            .call(request_data)
            .await
            .expect("handler must run even when body cannot be parsed without a boundary");
        assert_eq!(response.status(), StatusCode::OK);
        let parsed = json_body(&response);
        assert!(
            parsed.is_null(),
            "no-validator no-boundary multipart must reach handler with null body, got: {parsed:?}"
        );
    }

    /// Test for malformed multipart body - returns 400
    #[tokio::test]
    async fn test_malformed_multipart_returns_400() {
        let schema = serde_json::json!({"type": "object"});
        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/upload".to_string(),
            handler_name: "upload_handler".to_string(),
            request_validator: Some(validator),
            ..Default::default()
        };

        let mut headers = HeaderMap::new();
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("multipart/form-data; boundary=boundary123"),
        );

        let request_data = RequestData::builder(Method::POST, Uri::from_static("/upload"))
            .headers(headers)
            .body(Bytes::from(b"this is not valid multipart data".to_vec()))
            .build();

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let result = validator_handler.call(request_data).await;
        assert!(result.is_err(), "malformed multipart should fail");
        let (status, _body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn a_truncated_multipart_body_is_malformed() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/upload".to_string(),
            handler_name: "upload_handler".to_string(),
            ..Default::default()
        };
        let validator_handler = ValidatingHandler::new(Arc::new(SuccessEchoHandler), &route);

        for body in [
            "--TestBoundary1234\r\nContent-Disposition: form-data; name=\"title\"\r\n\r\nhel",
            "--TestBoundary1234\r\nContent-Disposition: form-da",
        ] {
            let mut request_data = create_request_data_with_raw_body(body.as_bytes().to_vec());
            request_data.headers_mut().insert(
                CONTENT_TYPE,
                HeaderValue::from_static("multipart/form-data; boundary=TestBoundary1234"),
            );
            let error = validator_handler
                .call(request_data)
                .await
                .expect_err("a truncated body is an error");

            assert!(matches!(error, Error::MalformedBody { .. }), "{error:?}");
            assert_eq!(error.status(), StatusCode::BAD_REQUEST);
            assert_eq!(error.code().as_str(), "bad_request");
            let detail = error.to_problem().detail.expect("a detail");
            assert!(detail.starts_with("Invalid multipart body:"), "{detail}");
        }
    }

    /// Fixture: path_parameter_type_syntax_invalid_uuid
    /// Route /type-syntax/items/{id:uuid}, GET /type-syntax/items/not-a-uuid → 422
    /// Asserts UUID error type is "uuid_parsing" and message is exactly
    /// "Input should be a valid UUID" (no appended verbose detail).
    #[tokio::test]
    async fn test_path_parameter_type_syntax_invalid_uuid() {
        use spikard_core::type_hints::auto_generate_parameter_schema;

        let path = "/type-syntax/items/{id:uuid}";
        let schema = auto_generate_parameter_schema(path).expect("schema from type hint");
        let param_validator = ParameterValidator::new(schema).expect("build param validator");

        let route = spikard_core::Route {
            path: path.to_string(),
            handler_name: "handler".to_string(),
            parameter_validator: Some(param_validator),
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let handler = ValidatingHandler::new(inner, &route);

        let mut path_params = HashMap::new();
        path_params.insert("id".to_string(), "not-a-uuid".to_string());

        let request_data = RequestData::builder(Method::GET, Uri::from_static("/type-syntax/items/not-a-uuid"))
            .path_params(path_params)
            .body(Bytes::new())
            .build();

        let result = handler.call(request_data).await;
        assert!(result.is_err(), "invalid UUID path param should be rejected");
        let (status, body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

        let problem: serde_json::Value = serde_json::from_str(&body).expect("body is JSON");
        assert_eq!(problem["status"], 422);
        assert_eq!(
            problem["type"],
            "https://goldziher.github.io/spikard/errors/validation-error"
        );
        let errors = problem["errors"].as_array().expect("errors array");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0]["type"], "uuid_parsing");
        assert_eq!(errors[0]["loc"][0], "path");
        assert_eq!(errors[0]["loc"][1], "id");
        assert_eq!(errors[0]["msg"], "Input should be a valid UUID");
        assert_eq!(errors[0]["input"], "not-a-uuid");
    }

    /// Fixture: problem_details_400_bad_request
    /// POST /parse with body_schema {type: object}, raw body that is syntactically invalid JSON
    /// (not a valid JSON object — bare text bytes) → 400 ProblemDetails
    /// Asserts the response is RFC 9457 ProblemDetails with type bad-request.
    #[tokio::test]
    async fn test_problem_details_400_bad_request_problem_format() {
        let schema = json!({"type": "object"});
        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/parse".to_string(),
            handler_name: "handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let handler = ValidatingHandler::new(inner, &route);

        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let request_data = RequestData::builder(Method::POST, Uri::from_static("/parse"))
            .headers(headers)
            .body(Bytes::from(b"invalid json".to_vec()))
            .build();

        let result = handler.call(request_data).await;
        assert!(result.is_err(), "invalid JSON body should fail");
        let (status, body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let problem: serde_json::Value = serde_json::from_str(&body).expect("body is JSON");
        assert_eq!(
            problem["type"],
            "https://goldziher.github.io/spikard/errors/bad-request"
        );
        assert_eq!(problem["title"], "Bad Request");
        assert_eq!(problem["status"], 400);
        assert_eq!(problem["detail"], "Invalid JSON in request body");
    }

    /// Fixture: problem_details_400_bad_request (no-validator path)
    /// POST with content-type application/json, no request_validator, raw body = invalid JSON
    /// → 400 ProblemDetails (the no-validator JSON parse path in ValidatingHandler)
    #[tokio::test]
    async fn test_problem_details_400_no_validator_path() {
        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/parse".to_string(),
            handler_name: "handler".to_string(),
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let handler = ValidatingHandler::new(inner, &route);

        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let request_data = RequestData::builder(Method::POST, Uri::from_static("/parse"))
            .headers(headers)
            .body(Bytes::from(b"not json at all".to_vec()))
            .build();

        let result = handler.call(request_data).await;
        assert!(result.is_err(), "invalid JSON body without validator should fail");
        let (status, body) = rendered(result.unwrap_err());
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let problem: serde_json::Value = serde_json::from_str(&body).expect("body is JSON");
        assert_eq!(
            problem["type"],
            "https://goldziher.github.io/spikard/errors/bad-request"
        );
        assert_eq!(problem["title"], "Bad Request");
        assert_eq!(problem["status"], 400);
        assert_eq!(problem["detail"], "Invalid JSON in request body");
    }

    /// Test 30: Problem details status code from validation error
    #[tokio::test]
    async fn test_problem_details_status_code_mapping() {
        let schema = json!({
            "type": "object",
            "properties": {
                "required_field": {"type": "string"}
            },
            "required": ["required_field"]
        });

        let validator = Arc::new(SchemaValidator::new(schema).unwrap());

        let route = spikard_core::Route {
            method: spikard_core::http::Method::Post,
            path: "/test".to_string(),
            handler_name: "test_handler".to_string(),
            request_validator: Some(validator),
            expects_json_body: true,
            ..Default::default()
        };

        let inner = Arc::new(SuccessEchoHandler);
        let validator_handler = ValidatingHandler::new(inner, &route);

        let request_data = create_request_data(json!({}));

        let result = validator_handler.call(request_data).await;

        assert!(result.is_err());
        let (status, body) = rendered(result.unwrap_err());

        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

        let problem: serde_json::Value = serde_json::from_str(&body).expect("Should parse as JSON");
        assert_eq!(problem["status"], 422);
    }
}
