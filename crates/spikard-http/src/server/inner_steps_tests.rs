//! Reading the body of a request and validating it, in steps 10 to 13 of a route.

use super::body_step;
use super::layers::StepProbe;
use super::pipeline::{self, RouteRuntime};
use super::policy::PolicyResolver;
use super::route_table::{RouteFamily, template_of};
use crate::error::Error;
use crate::{Handler, HandlerResult, ParameterValidator, RequestData, SchemaValidator, ServerConfig};
use axum::body::Body;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use bytes::Bytes;
use serde_json::{Value, json};
use spikard_core::{HttpResponse, ResponseBody};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tower::ServiceExt;

/// A route without the steps in front of its body.
struct InnerSteps(RouteRuntime);

impl InnerSteps {
    fn new(handler: Arc<dyn Handler>, route: &crate::Route) -> Self {
        let config = ServerConfig::default();
        let policy = PolicyResolver::new(&config)
            .expect("the default configuration is valid")
            .resolve(RouteFamily::User, &template_of(&route.path), route)
            .expect("the route is valid");
        Self(RouteRuntime::new(
            route.clone(),
            handler,
            policy,
            None,
            &config.multipart,
            StepProbe::default(),
        ))
    }

    /// Send a request whose body the client has yet to send.
    async fn call(&self, request: RequestData) -> HandlerResult {
        let body = Body::from(request.body().clone());
        let request = body_step::read(&self.0, request, body).await?;
        pipeline::execute(&self.0, request).await
    }
}

/// The status and the body that the client receives for an error
fn rendered(error: &Error) -> (StatusCode, String) {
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

/// Create a minimal `RequestData` for testing
fn create_request_data(body: Value) -> RequestData {
    RequestData::builder(Method::POST, Uri::from_static("/test"))
        .json(body)
        .build()
}

/// Create `RequestData` with raw body bytes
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
    let validator_handler = InnerSteps::new(inner, &route);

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
    let validator_handler = InnerSteps::new(inner, &route);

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
    let validator_handler = InnerSteps::new(inner, &route);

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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data(json!({"age": 30}));

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err(), "Invalid request should fail validation");
    let (status, body) = rendered(&result.unwrap_err());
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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data_with_raw_body(b"{invalid json}".to_vec());

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err(), "Invalid JSON should fail");
    let (status, body) = rendered(&result.unwrap_err());
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body.contains("Invalid JSON"),
        "Error message should mention invalid JSON"
    );
}

/// Test 6: Raw body parsing - Body is parsed on-demand from `raw_body`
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
    let validator_handler = InnerSteps::new(inner, &route);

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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data(json!({"age": -5}));

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err());
    let (status, body) = rendered(&result.unwrap_err());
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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data(json!({"age": "thirty"}));

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err());
    let (status, body) = rendered(&result.unwrap_err());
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
    let validator_handler = InnerSteps::new(inner, &route);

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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data(json!({}));

    let result = validator_handler.call(request_data).await;

    assert!(result.is_ok());
}

/// Test 11: Request body is null when `raw_body` is None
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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = RequestData::builder(Method::POST, Uri::from_static("/test"))
        .body(Bytes::new())
        .build();

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err(), "Null body with no raw_body should fail");
}

/// Test 13: Handler receives request and `request_data` unchanged
#[tokio::test]
async fn test_handler_receives_correct_data() {
    let route = spikard_core::Route {
        method: spikard_core::http::Method::Post,
        path: "/test".to_string(),
        handler_name: "test_handler".to_string(),
        ..Default::default()
    };

    let inner = Arc::new(SuccessEchoHandler);
    let validator_handler = InnerSteps::new(inner, &route);

    let original_body = json!({"test": "data"});
    let request_data = create_request_data(original_body.clone());

    let result = validator_handler.call(request_data).await;

    assert!(result.is_ok());
    let response = result.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

/// Test 14: Raw body parsing when body is null and `raw_body` exists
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
    let validator_handler = InnerSteps::new(inner, &route);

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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data(json!({"count": 0}));

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err());
    let (status, _body) = rendered(&result.unwrap_err());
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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data_with_raw_body(b"[invalid]".to_vec());

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err());
    let (status, _body) = rendered(&result.unwrap_err());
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

    let validator_handler = InnerSteps::new(inner.clone(), &route);

    let request_data = create_request_data(json!({"data": "test"}));

    let result = validator_handler.call(request_data).await;

    assert!(result.is_ok());
    assert_eq!(Arc::as_ptr(&inner), original_arc_ptr);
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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data(json!({}));

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err());
    let (_status, body) = rendered(&result.unwrap_err());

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
    let validator_handler = InnerSteps::new(inner, &route);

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
    let validator_handler = InnerSteps::new(inner, &route);

    let mut request_data = create_request_data(json!({}));
    request_data.set_path_params(HashMap::from([("id".to_string(), "123".to_string())]));
    request_data
        .headers_mut()
        .insert("x-custom", HeaderValue::from_static("header-value"));
    request_data.set_cookies(HashMap::from([("session".to_string(), "abc123".to_string())]));

    let result = validator_handler.call(request_data).await;

    assert!(result.is_ok());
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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data(json!({"price": 2000.0}));

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err(), "Should fail schema validation");
    let (status, _body) = rendered(&result.unwrap_err());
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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data_with_raw_body(vec![]);

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err(), "Empty raw body should fail JSON parsing");
    let (status, _body) = rendered(&result.unwrap_err());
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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data_with_raw_body(b"not valid json}}".to_vec());

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err());
    let (_status, body) = rendered(&result.unwrap_err());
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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data(json!({"user": {"age": 30}}));

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err());
    let (status, body) = rendered(&result.unwrap_err());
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
    let validator_handler = InnerSteps::new(inner, &route);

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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data(json!({"tags": ["tag1", 42, "tag3"]}));

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err(), "Array with wrong item type should fail");
    let (status, _body) = rendered(&result.unwrap_err());
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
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
    let validator_handler = InnerSteps::new(inner, &route);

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
    let validator_handler = InnerSteps::new(inner, &route);

    let response = validator_handler
        .call(request_data)
        .await
        .expect("multipart without validator must reach handler");
    let parsed = json_body(&response);
    assert_eq!(parsed["file"]["filename"], "optional.txt");
    assert_eq!(parsed["file"]["content"], "optional file content here");
    assert_eq!(parsed["file"]["content_type"], "text/plain");
}

/// The declared content type decides the parser, so a body that only looks like multipart is JSON
/// when the header says so, and is invalid here.
#[tokio::test]
async fn should_reject_a_multipart_body_that_is_declared_as_json() {
    let route = spikard_core::Route {
        method: spikard_core::http::Method::Post,
        path: "/upload".to_string(),
        handler_name: "upload_handler".to_string(),
        ..Default::default()
    };
    let body = "--alef-boundary\r\nContent-Disposition: form-data; name=\"file\"; filename=\"optional.txt\"\r\nContent-Type: text/plain\r\n\r\noptional file content here\r\n--alef-boundary--\r\n";
    let request_data = RequestData::builder(Method::POST, Uri::from_static("/upload"))
        .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
        .body(Bytes::from_static(body.as_bytes()))
        .build();
    let handler = InnerSteps::new(Arc::new(SuccessEchoHandler), &route);

    let error = handler
        .call(request_data)
        .await
        .expect_err("the body is not valid JSON");

    assert!(matches!(&error, Error::MalformedBody { detail } if detail == "Invalid JSON in request body"));
}

/// Nothing can parse a multipart body without the boundary, whether or not the route has a schema.
#[tokio::test]
async fn a_multipart_body_without_a_boundary_is_refused() {
    let route = spikard_core::Route {
        method: spikard_core::http::Method::Post,
        path: "/upload".to_string(),
        handler_name: "upload_handler".to_string(),
        ..Default::default()
    };
    let request_data = RequestData::builder(Method::POST, Uri::from_static("/upload"))
        .header(CONTENT_TYPE, HeaderValue::from_static("multipart/form-data"))
        .body(Bytes::from_static(br#"{"file":{"content":"raw","filename":"f.txt"}}"#))
        .build();

    let error = InnerSteps::new(Arc::new(SuccessEchoHandler), &route)
        .call(request_data)
        .await
        .expect_err("the body cannot be parsed");

    assert_eq!(error.status(), StatusCode::BAD_REQUEST);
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
    let validator_handler = InnerSteps::new(inner, &route);

    let result = validator_handler.call(request_data).await;
    assert!(result.is_err(), "malformed multipart should fail");
    let (status, _body) = rendered(&result.unwrap_err());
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
    let validator_handler = InnerSteps::new(Arc::new(SuccessEchoHandler), &route);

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

/// Fixture: `path_parameter_type_syntax_invalid_uuid`
/// Route /type-syntax/items/{id:uuid}, GET /type-syntax/items/not-a-uuid → 422
/// Asserts UUID error type is "`uuid_parsing`" and message is exactly
/// "Input should be a valid UUID" (no appended verbose detail).
#[tokio::test]
#[allow(clippy::literal_string_with_formatting_args, reason = "route templates have braces")]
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
    let handler = InnerSteps::new(inner, &route);

    let mut path_params = HashMap::new();
    path_params.insert("id".to_string(), "not-a-uuid".to_string());

    let request_data = RequestData::builder(Method::GET, Uri::from_static("/type-syntax/items/not-a-uuid"))
        .path_params(path_params)
        .body(Bytes::new())
        .build();

    let result = handler.call(request_data).await;
    assert!(result.is_err(), "invalid UUID path param should be rejected");
    let (status, body) = rendered(&result.unwrap_err());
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

/// Fixture: `problem_details_400_bad_request`
/// POST /parse with `body_schema` {type: object}, raw body that is syntactically invalid JSON
/// (not a valid JSON object — bare text bytes) → 400 `ProblemDetails`
/// Asserts the response is RFC 9457 `ProblemDetails` with type bad-request.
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
    let handler = InnerSteps::new(inner, &route);

    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let request_data = RequestData::builder(Method::POST, Uri::from_static("/parse"))
        .headers(headers)
        .body(Bytes::from(b"invalid json".to_vec()))
        .build();

    let result = handler.call(request_data).await;
    assert!(result.is_err(), "invalid JSON body should fail");
    let (status, body) = rendered(&result.unwrap_err());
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

/// Fixture: `problem_details_400_bad_request` (no-validator path)
/// POST with content-type application/json, no `request_validator`, raw body = invalid JSON
/// → 400 `ProblemDetails` (a route without a schema)
#[tokio::test]
async fn test_problem_details_400_no_validator_path() {
    let route = spikard_core::Route {
        method: spikard_core::http::Method::Post,
        path: "/parse".to_string(),
        handler_name: "handler".to_string(),
        ..Default::default()
    };

    let inner = Arc::new(SuccessEchoHandler);
    let handler = InnerSteps::new(inner, &route);

    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let request_data = RequestData::builder(Method::POST, Uri::from_static("/parse"))
        .headers(headers)
        .body(Bytes::from(b"not json at all".to_vec()))
        .build();

    let result = handler.call(request_data).await;
    assert!(result.is_err(), "invalid JSON body without validator should fail");
    let (status, body) = rendered(&result.unwrap_err());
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
    let validator_handler = InnerSteps::new(inner, &route);

    let request_data = create_request_data(json!({}));

    let result = validator_handler.call(request_data).await;

    assert!(result.is_err());
    let (status, body) = rendered(&result.unwrap_err());

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let problem: serde_json::Value = serde_json::from_str(&body).expect("Should parse as JSON");
    assert_eq!(problem["status"], 422);
}

#[tokio::test]
async fn concurrent_panics_of_a_handler_are_500_problems_without_the_text() {
    let route = spikard_core::Route {
        path: "/test".to_string(),
        handler_name: "test_handler".to_string(),
        ..Default::default()
    };
    let handler: Arc<dyn Handler> = Arc::new(PanicHandlerImpl);
    let router = crate::__private::build_router_with_handlers_and_config(
        vec![(route, handler)],
        ServerConfig::default(),
        Vec::new(),
    )
    .expect("the router builds");

    let requests: Vec<_> = (0..5)
        .map(|_| {
            let request = axum::http::Request::get("/test")
                .body(Body::empty())
                .expect("a request");
            tokio::spawn(router.clone().oneshot(request))
        })
        .collect();

    assert_eq!(requests.len(), 5);
    for request in requests {
        let response = request
            .await
            .expect("the panic stays in the request")
            .expect("the router is infallible");
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("the body can be read");
        let problem: Value = serde_json::from_slice(&body).expect("the body is JSON");
        assert_eq!(problem["code"], "internal_server_error");
        assert_eq!(problem["title"], "Internal Server Error");
        assert_eq!(problem["status"], 500);
        assert_eq!(problem["detail"], "The server failed to process the request");
        assert!(!String::from_utf8_lossy(&body).contains("Intentional panic"));
    }
}
