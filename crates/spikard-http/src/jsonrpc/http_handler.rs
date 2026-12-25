//! JSON-RPC HTTP handler for processing JSON-RPC requests over HTTP
//!
//! This module provides the HTTP endpoint handler that accepts JSON-RPC requests
//! and routes them through the JSON-RPC router. It handles single and batch requests,
//! validates content-type headers, and returns properly formatted JSON-RPC responses.
//!
//! # Request Processing
//!
//! The handler:
//! 1. Validates that the Content-Type header is `application/json`
//! 2. Parses the request body as JSON-RPC 2.0 (single or batch)
//! 3. Routes requests through the JsonRpcRouter
//! 4. Returns HTTP 200 with JSON-RPC responses
//! 5. Returns appropriate HTTP error codes for non-JSON-RPC errors
//!
//! # Response Codes
//!
//! - HTTP 200: A JSON-RPC response, also when it holds an error object, for example for a parse error
//! - HTTP 400: The body could not be read or is not UTF-8
//! - HTTP 413: The body is larger than the limit
//! - HTTP 415: Invalid Content-Type header
//!
//! Every status other than 200 has an RFC 9457 problem document as its body.
//!
//! # Example
//!
//! ```ignore
//! use axum::{
//!     routing::post,
//!     Router,
//! };
//! use std::sync::Arc;
//! use spikard_http::jsonrpc::{JsonRpcRouter, JsonRpcMethodRegistry};
//!
//! let registry = Arc::new(JsonRpcMethodRegistry::new());
//! let router = Arc::new(JsonRpcRouter::new(registry, true, 100));
//! let state = Arc::new(JsonRpcState { router });
//!
//! let app = Router::new()
//!     .route("/rpc", post(handle_jsonrpc))
//!     .with_state(state);
//! ```

use super::router::{JsonRpcRequestOrBatch, JsonRpcRouter};
use crate::error::Error;
use crate::handler_trait::RequestData;
use axum::{
    Extension,
    extract::{State, rejection::StringRejection},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response as AxumResponse},
};
use bytes::Bytes;
use spikard_core::ProblemCode;
use std::sync::Arc;

/// State passed to the JSON-RPC HTTP handler
///
/// Contains the shared JSON-RPC router instance that dispatches requests
/// to registered method handlers.
#[derive(Clone)]
pub struct JsonRpcState {
    /// The JSON-RPC router for handling requests
    pub router: Arc<JsonRpcRouter>,
}

/// Main JSON-RPC HTTP handler
///
/// Accepts POST requests with JSON-RPC 2.0 payloads (single or batch).
/// Always returns HTTP 200 for valid JSON-RPC requests, with JSON-RPC error
/// codes in the response body if the method invocation failed.
///
/// # Arguments
///
/// * `state` - The application state containing the JSON-RPC router
/// * `headers` - HTTP request headers (used for Content-Type validation)
/// * `uri` - HTTP request URI (used for extracting path and query params)
/// * `carrier` - The request as the `on_request` hooks left it, with the address of the client
/// * `body` - The raw request body as a string, or the reason why it could not be read
///
/// # Returns
///
/// An Axum response with:
/// - HTTP 200 and a JSON-RPC response, which holds an error object if the body cannot be parsed as JSON-RPC
/// - HTTP 415 and a problem document if Content-Type is not application/json
/// - HTTP 413 or 400 and a problem document if the body is too large or cannot be read
///
/// # Example
///
/// Valid single request:
/// ```text
/// POST /rpc HTTP/1.1
/// Content-Type: application/json
///
/// {"jsonrpc":"2.0","method":"add","params":[1,2],"id":1}
/// ```
///
/// Valid batch request:
/// ```text
/// POST /rpc HTTP/1.1
/// Content-Type: application/json
///
/// [{"jsonrpc":"2.0","method":"add","params":[1,2],"id":1},
///  {"jsonrpc":"2.0","method":"multiply","params":[3,4],"id":2}]
/// ```
pub async fn handle_jsonrpc(
    State(state): State<Arc<JsonRpcState>>,
    headers: HeaderMap,
    uri: axum::http::Uri,
    carrier: Option<Extension<RequestData>>,
    body: Result<String, StringRejection>,
) -> AxumResponse {
    if !validate_content_type(&headers) {
        return unsupported_media_type(&headers).into_axum();
    }

    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_error(&rejection).into_axum(),
    };

    let request = match JsonRpcRouter::parse_request(&body) {
        Ok(req) => req,
        Err(error_response) => {
            let json = serde_json::to_string(&error_response).expect("Error serialization should never fail");
            return create_jsonrpc_response(json);
        }
    };

    let request_data = match carrier {
        Some(Extension(data)) => data,
        None => create_jsonrpc_request_data(&headers, &uri),
    };

    let response = match request {
        JsonRpcRequestOrBatch::Single(req) => {
            let response = state.router.route_single(req, &request_data).await;
            serde_json::to_string(&response).expect("Response serialization should never fail")
        }
        JsonRpcRequestOrBatch::Batch(batch) => match state.router.route_batch(batch, &request_data).await {
            Ok(responses) => serde_json::to_string(&responses).expect("Batch response serialization should never fail"),
            Err(error_response) => {
                serde_json::to_string(&error_response).expect("Error serialization should never fail")
            }
        },
    };

    create_jsonrpc_response(response)
}

fn unsupported_media_type(headers: &HeaderMap) -> Error {
    Error::UnsupportedMediaType {
        content_type: headers
            .get(header::CONTENT_TYPE)
            .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned()),
    }
}

/// Helper function to create RequestData from JSON-RPC HTTP context
///
/// Creates a minimal RequestData with the headers and path of the HTTP request. The body is null
/// here: the router sets it to the `params` of each call.
fn create_jsonrpc_request_data(headers: &HeaderMap, uri: &axum::http::Uri) -> RequestData {
    RequestData::builder(Method::POST, uri.clone())
        .headers(headers.clone())
        .body(Bytes::new())
        .build()
}

/// Validates that the Content-Type header is application/json
///
/// Performs case-insensitive matching per HTTP specification.
///
/// # Arguments
///
/// * `headers` - The HTTP headers to validate
///
/// # Returns
///
/// `true` if Content-Type is application/json or absent (defaults to JSON),
/// `false` if Content-Type is present but not JSON
fn validate_content_type(headers: &HeaderMap) -> bool {
    match headers.get(header::CONTENT_TYPE) {
        None => true,
        Some(value) => {
            if let Ok(ct) = value.to_str() {
                let media_type = ct.split(';').next().unwrap_or_default();
                media_type.trim().eq_ignore_ascii_case("application/json")
            } else {
                false
            }
        }
    }
}

/// Creates a JSON-RPC response with proper HTTP headers
///
/// Returns HTTP 200 OK with Content-Type: application/json
///
/// # Arguments
///
/// * `json` - The JSON response body as a string
///
/// # Returns
///
/// An Axum response ready to send to the client
fn create_jsonrpc_response(json: String) -> AxumResponse {
    (StatusCode::OK, [(header::CONTENT_TYPE, "application/json")], json).into_response()
}

/// The error of a body that could not be read into a string
fn body_error(rejection: &StringRejection) -> Error {
    match rejection {
        StringRejection::InvalidUtf8(_) => Error::MalformedBody {
            detail: "The request body is not valid UTF-8".to_string(),
        },
        _ if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => Error::Rejected {
            code: ProblemCode::PayloadTooLarge,
            detail: None,
            retry_after: None,
        },
        _ => Error::BadRequest {
            detail: "The request body could not be read".to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::ApiKeyVerifier;
    use crate::auth::jwt::JwtVerifier;
    use crate::jsonrpc::method_registry::{JsonRpcMethodRegistry, MethodMetadata, RegistryError};
    use crate::jsonrpc::protocol::error_codes;
    use crate::lifecycle::{ErrorHook, HookOutcome, error_hook, request_hook};
    use crate::rate_limiter::RateLimiter;
    use crate::server::layers::StepProbe;
    use crate::server::pipeline::testing::{policy, runtime_with};
    use crate::server::policy::RoutePolicy;
    use crate::{
        ApiKeyConfig, AuthorizationConfig, Handler, HandlerResult, HttpResponse, JwtConfig, LifecycleHooks,
        RateLimitConfig, Route, SchemaValidator,
    };
    use axum::body::Body;
    use axum::http::Request;
    use jsonwebtoken::{EncodingKey, Header, encode, get_current_timestamp};
    use serde_json::json;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Helper to create a test state
    fn create_test_state() -> Arc<JsonRpcState> {
        let registry = Arc::new(JsonRpcMethodRegistry::new());
        let router = Arc::new(JsonRpcRouter::new(registry, true, 100));
        Arc::new(JsonRpcState { router })
    }

    /// Helper to create headers with JSON content type
    fn create_json_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
        headers
    }

    /// Helper to create headers with wrong content type
    fn create_wrong_content_type_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, "text/plain".parse().unwrap());
        headers
    }

    /// Helper to create empty headers
    fn create_empty_headers() -> HeaderMap {
        HeaderMap::new()
    }

    /// Helper to create a test URI
    fn create_test_uri() -> axum::http::Uri {
        axum::http::Uri::from_static("/rpc")
    }

    /// Assert that the body is a problem document with this code
    async fn assert_problem(response: AxumResponse, code: &str) {
        let status = response.status().as_u16();
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON
        );
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(problem["code"], code);
        assert_eq!(problem["status"], status);
    }

    #[tokio::test]
    async fn test_handle_jsonrpc_single_request() {
        let state = create_test_state();
        let headers = create_json_headers();
        let uri = create_test_uri();
        let body = r#"{"jsonrpc":"2.0","method":"test.method","params":{},"id":1}"#.to_string();

        let response = handle_jsonrpc(State(state), headers, uri, None, Ok(body)).await;

        assert_eq!(response.status(), StatusCode::OK);

        let content_type = response.headers().get(header::CONTENT_TYPE).unwrap().to_str().unwrap();
        assert!(content_type.contains("application/json"));
    }

    #[tokio::test]
    async fn test_handle_jsonrpc_batch_request() {
        let state = create_test_state();
        let headers = create_json_headers();
        let uri = create_test_uri();
        let body = r#"[
            {"jsonrpc":"2.0","method":"test.method","params":{},"id":1},
            {"jsonrpc":"2.0","method":"test.method","params":{},"id":2}
        ]"#
        .to_string();

        let response = handle_jsonrpc(State(state), headers, uri, None, Ok(body)).await;

        assert_eq!(response.status(), StatusCode::OK);

        let content_type = response.headers().get(header::CONTENT_TYPE).unwrap().to_str().unwrap();
        assert!(content_type.contains("application/json"));
    }

    #[tokio::test]
    async fn test_invalid_content_type() {
        let state = create_test_state();
        let headers = create_wrong_content_type_headers();
        let uri = create_test_uri();
        let body = r#"{"jsonrpc":"2.0","method":"test","id":1}"#.to_string();

        let response = handle_jsonrpc(State(state), headers, uri, None, Ok(body)).await;

        assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

        assert_problem(response, "unsupported_media_type").await;
    }

    #[tokio::test]
    async fn test_unreadable_body_is_a_problem() {
        use axum::extract::FromRequest;

        let too_large = String::from_request(
            Request::post("/rpc")
                .body(Body::from("x".repeat(3 * 1024 * 1024)))
                .unwrap(),
            &(),
        )
        .await
        .expect_err("the default limit is 2 MiB");
        let not_utf8 = String::from_request(Request::post("/rpc").body(Body::from(vec![0xff])).unwrap(), &())
            .await
            .expect_err("not UTF-8");

        for (rejection, status, code) in [
            (too_large, StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"),
            (not_utf8, StatusCode::BAD_REQUEST, "bad_request"),
        ] {
            let response = handle_jsonrpc(
                State(create_test_state()),
                create_json_headers(),
                create_test_uri(),
                None,
                Err(rejection),
            )
            .await;

            assert_eq!(response.status(), status);
            assert_problem(response, code).await;
        }
    }

    #[tokio::test]
    async fn test_missing_content_type_defaults_to_json() {
        let state = create_test_state();
        let headers = create_empty_headers();
        let uri = create_test_uri();
        let body = r#"{"jsonrpc":"2.0","method":"test.method","params":{},"id":1}"#.to_string();

        let response = handle_jsonrpc(State(state), headers, uri, None, Ok(body)).await;

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_invalid_json_parse_error() {
        let state = create_test_state();
        let headers = create_json_headers();
        let uri = create_test_uri();
        let body = r#"{"invalid json"}"#.to_string();

        let response = handle_jsonrpc(State(state), headers, uri, None, Ok(body)).await;

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_notification_in_batch() {
        let state = create_test_state();
        let headers = create_json_headers();
        let uri = create_test_uri();
        let body = r#"[
            {"jsonrpc":"2.0","method":"test","params":{},"id":1},
            {"jsonrpc":"2.0","method":"test","params":{}},
            {"jsonrpc":"2.0","method":"test","params":{},"id":2}
        ]"#
        .to_string();

        let response = handle_jsonrpc(State(state), headers, uri, None, Ok(body)).await;

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[test]
    fn test_validate_content_type_valid() {
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
        assert!(validate_content_type(&headers));
    }

    #[test]
    fn test_validate_content_type_valid_with_charset() {
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, "application/json; charset=utf-8".parse().unwrap());
        assert!(validate_content_type(&headers));
    }

    #[test]
    fn test_validate_content_type_invalid() {
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, "text/plain".parse().unwrap());
        assert!(!validate_content_type(&headers));
    }

    #[test]
    fn test_validate_content_type_compares_the_media_type() {
        for value in ["text/plain; note=application/json", "application/jsonlines"] {
            let mut headers = HeaderMap::new();
            headers.insert(header::CONTENT_TYPE, value.parse().unwrap());
            assert!(!validate_content_type(&headers), "{value}");
        }
    }

    #[test]
    fn test_validate_content_type_missing() {
        let headers = HeaderMap::new();
        assert!(validate_content_type(&headers));
    }

    #[test]
    fn test_create_jsonrpc_response() {
        let json = r#"{"jsonrpc":"2.0","result":42,"id":1}"#.to_string();
        let response = create_jsonrpc_response(json);

        assert_eq!(response.status(), StatusCode::OK);
        let content_type = response.headers().get(header::CONTENT_TYPE).unwrap().to_str().unwrap();
        assert_eq!(content_type, "application/json");
    }

    #[tokio::test]
    async fn test_method_not_found_in_single_request() {
        let state = create_test_state();
        let headers = create_json_headers();
        let uri = create_test_uri();
        let body = r#"{"jsonrpc":"2.0","method":"nonexistent.method","params":{},"id":1}"#.to_string();

        let response = handle_jsonrpc(State(state), headers, uri, None, Ok(body)).await;

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_batch_disabled() {
        let registry = Arc::new(JsonRpcMethodRegistry::new());
        let router = Arc::new(JsonRpcRouter::new(registry, false, 100));
        let state = Arc::new(JsonRpcState { router });
        let headers = create_json_headers();
        let uri = create_test_uri();
        let body = r#"[
            {"jsonrpc":"2.0","method":"test","params":{},"id":1}
        ]"#
        .to_string();

        let response = handle_jsonrpc(State(state), headers, uri, None, Ok(body)).await;

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_batch_size_exceeded() {
        let registry = Arc::new(JsonRpcMethodRegistry::new());
        let router = Arc::new(JsonRpcRouter::new(registry, true, 2));
        let state = Arc::new(JsonRpcState { router });
        let headers = create_json_headers();
        let uri = create_test_uri();
        let body = r#"[
            {"jsonrpc":"2.0","method":"test","params":{},"id":1},
            {"jsonrpc":"2.0","method":"test","params":{},"id":2},
            {"jsonrpc":"2.0","method":"test","params":{},"id":3}
        ]"#
        .to_string();

        let response = handle_jsonrpc(State(state), headers, uri, None, Ok(body)).await;

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_empty_batch() {
        let state = create_test_state();
        let headers = create_json_headers();
        let uri = create_test_uri();
        let body = r#"[]"#.to_string();

        let response = handle_jsonrpc(State(state), headers, uri, None, Ok(body)).await;

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_response_with_params() {
        let state = create_test_state();
        let headers = create_json_headers();
        let uri = create_test_uri();
        let params = json!({"key": "value", "number": 42});
        let body = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "method": "test.method",
            "params": params,
            "id": 1
        }))
        .unwrap();

        let response = handle_jsonrpc(State(state), headers, uri, None, Ok(body)).await;

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_content_type_case_insensitive() {
        let state = create_test_state();
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, "Application/JSON".parse().unwrap());
        let uri = create_test_uri();
        let body = r#"{"jsonrpc":"2.0","method":"test","id":1}"#.to_string();

        let response = handle_jsonrpc(State(state), headers, uri, None, Ok(body)).await;

        assert_eq!(response.status(), StatusCode::OK);
    }

    /// Counts its calls and answers with the `params`.
    struct CountingHandler(Arc<AtomicUsize>);

    impl Handler for CountingHandler {
        fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(HttpResponse::json(request.json()?.clone())) })
        }
    }

    /// Serves `route` as the method `pay` with these settings.
    fn state_with(
        route: Route,
        policy: RoutePolicy,
        calls: &Arc<AtomicUsize>,
    ) -> Result<Arc<JsonRpcState>, RegistryError> {
        let registry = JsonRpcMethodRegistry::new();
        let handler = Arc::new(CountingHandler(Arc::clone(calls)));
        let runtime = runtime_with(route, handler, policy, StepProbe::default());
        registry.register("pay", Arc::new(runtime), MethodMetadata::new("pay"))?;
        let router = Arc::new(JsonRpcRouter::new(Arc::new(registry), true, 100));
        Ok(Arc::new(JsonRpcState { router }))
    }

    /// Send a body through the endpoint, with the request that step 7 left behind.
    async fn call(state: &Arc<JsonRpcState>, carrier: RequestData, body: &serde_json::Value) -> serde_json::Value {
        let response = handle_jsonrpc(
            State(Arc::clone(state)),
            create_json_headers(),
            create_test_uri(),
            Some(Extension(carrier)),
            Ok(body.to_string()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    #[tokio::test]
    async fn a_protected_method_is_refused_through_a_public_endpoint() {
        let calls = Arc::new(AtomicUsize::new(0));
        let verifier = ApiKeyVerifier::new("api_key_auth", &ApiKeyConfig::from_keys(["secret"])).unwrap();
        let policy = RoutePolicy {
            api_key: Some(Arc::new(verifier)),
            ..policy()
        };
        let state = state_with(Route::default(), policy, &calls).unwrap();
        let pay = json!({"jsonrpc": "2.0", "method": "pay", "params": {"amount": 1}, "id": 1});

        let single = call(&state, RequestData::default(), &pay).await;
        let batch = call(&state, RequestData::default(), &json!([pay.clone(), pay.clone()])).await;

        assert_eq!(single["error"]["code"], error_codes::UNAUTHORIZED);
        assert_eq!(batch.as_array().map(Vec::len), Some(2));
        assert_eq!(batch[1]["error"]["code"], error_codes::UNAUTHORIZED);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        let mut carrier = RequestData::default();
        carrier
            .headers_mut()
            .insert("x-api-key", header::HeaderValue::from_static("secret"));
        let accepted = call(&state, carrier, &pay).await;

        assert_eq!(accepted["result"], json!({"amount": 1}));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn the_token_and_the_roles_of_the_route_are_checked_for_each_call() {
        const SECRET: &str = "a-test-secret-that-has-32-bytes!";

        let calls = Arc::new(AtomicUsize::new(0));
        let verifier = JwtVerifier::from_config("jwt_auth", &JwtConfig::from_secret(SECRET)).unwrap();
        let policy = RoutePolicy {
            jwt: Some(Arc::new(verifier)),
            authorization: Some(Arc::new(AuthorizationConfig {
                required_roles: vec!["admin".to_string()],
                ..AuthorizationConfig::default()
            })),
            ..policy()
        };
        let state = state_with(Route::default(), policy, &calls).unwrap();
        let carrier = |role: &str| {
            let claims = json!({"sub": "user-1", "exp": get_current_timestamp() + 60, "roles": [role]});
            let key = EncodingKey::from_secret(SECRET.as_bytes()).unwrap();
            let token = encode(&Header::default(), &claims, &key).unwrap();
            let mut carrier = RequestData::default();
            carrier
                .headers_mut()
                .insert(header::AUTHORIZATION, format!("Bearer {token}").parse().unwrap());
            carrier
        };
        let pay = json!({"jsonrpc": "2.0", "method": "pay", "params": {"amount": 1}, "id": 1});
        let batch = json!([pay.clone(), pay.clone()]);

        for (carrier, code) in [
            (RequestData::default(), error_codes::UNAUTHORIZED),
            (carrier("reader"), error_codes::FORBIDDEN),
        ] {
            let single = call(&state, carrier.clone(), &pay).await;
            let items = call(&state, carrier, &batch).await;

            assert_eq!(single["error"]["code"], code);
            assert_eq!(items.as_array().map(Vec::len), Some(2));
            assert_eq!(items[0]["error"]["code"], code);
            assert_eq!(items[1]["error"]["code"], code);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        let single = call(&state, carrier("admin"), &pay).await;
        let items = call(&state, carrier("admin"), &batch).await;

        assert_eq!(single["result"], json!({"amount": 1}));
        assert_eq!(items[1]["result"], json!({"amount": 1}));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn the_schema_of_the_route_checks_the_params() {
        let calls = Arc::new(AtomicUsize::new(0));
        let schema = json!({"type": "object", "required": ["amount"]});
        let route = Route {
            request_validator: Some(Arc::new(SchemaValidator::new(schema).unwrap())),
            ..Route::default()
        };
        let state = state_with(route, policy(), &calls).unwrap();

        let response = call(
            &state,
            RequestData::default(),
            &json!([
                {"jsonrpc": "2.0", "method": "pay", "params": {}, "id": 1},
                {"jsonrpc": "2.0", "method": "pay", "params": {"amount": 1}, "id": 2}
            ]),
        )
        .await;

        assert_eq!(response[0]["error"]["code"], error_codes::INVALID_PARAMS);
        assert_eq!(response[1]["result"], json!({"amount": 1}));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    type Reported = Arc<Mutex<Vec<StatusCode>>>;

    /// A hook that records the status of each failure.
    fn record(reported: &Reported) -> Arc<dyn ErrorHook> {
        let reported = Arc::clone(reported);
        error_hook("record", move |_code, response| {
            reported.lock().unwrap().push(response.status());
            async move { Ok(response) }
        })
    }

    #[tokio::test]
    async fn the_status_of_an_answer_decides_between_result_and_error() {
        let calls = Arc::new(AtomicUsize::new(0));
        let reported = Reported::default();
        let answer = request_hook("answer", |request| async move {
            let status = request.json().ok().and_then(|params| params["status"].as_u64());
            let status = status.map(|status| StatusCode::from_u16(status.try_into().unwrap()).unwrap());
            Ok(match status {
                Some(status) => HookOutcome::Respond(HttpResponse::json(json!("the answer")).with_status(status)),
                None => HookOutcome::Continue(request),
            })
        });
        let hooks = LifecycleHooks::builder()
            .pre_handler(answer)
            .on_error(record(&reported));
        let policy = RoutePolicy {
            hooks: Arc::new(hooks.build()),
            ..policy()
        };
        let state = state_with(Route::default(), policy, &calls).unwrap();
        let pay = |status: u16| json!({"jsonrpc": "2.0", "method": "pay", "params": {"status": status}, "id": status});
        let batch = json!([pay(202), pay(401), pay(403), pay(404), pay(503)]);

        let response = call(&state, RequestData::default(), &batch).await;

        assert_eq!(response[0]["result"], "the answer");
        for (index, code) in [
            (1, error_codes::UNAUTHORIZED),
            (2, error_codes::FORBIDDEN),
            (3, error_codes::INTERNAL_ERROR),
        ] {
            assert_eq!(response[index]["error"]["code"], code);
            assert_eq!(response[index]["error"]["data"]["details"], "the answer");
        }
        assert_eq!(response[4]["error"]["code"], error_codes::INTERNAL_ERROR);
        assert_ne!(response[4]["error"]["data"]["details"], "the answer");
        assert_eq!(*reported.lock().unwrap(), [StatusCode::SERVICE_UNAVAILABLE]);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn the_error_hooks_run_for_each_call_that_fails() {
        let calls = Arc::new(AtomicUsize::new(0));
        let reported = Reported::default();
        let hooks = LifecycleHooks::builder().on_error(record(&reported)).build();
        let limit = RateLimitConfig {
            requests: 2,
            ..RateLimitConfig::default()
        };
        let verifier = ApiKeyVerifier::new("api_key_auth", &ApiKeyConfig::from_keys(["secret"])).unwrap();
        let schema = json!({"type": "object", "required": ["amount"]});
        let route = Route {
            request_validator: Some(Arc::new(SchemaValidator::new(schema).unwrap())),
            ..Route::default()
        };
        let policy = RoutePolicy {
            hooks: Arc::new(hooks),
            rate_limit: Some(Arc::new(RateLimiter::from_config("rate_limit", &limit).unwrap())),
            api_key: Some(Arc::new(verifier)),
            ..policy()
        };
        let state = state_with(route, policy, &calls).unwrap();
        let invalid = json!({"jsonrpc": "2.0", "method": "pay", "params": {}, "id": 1});
        let mut carrier = RequestData::default();
        carrier
            .headers_mut()
            .insert("x-api-key", header::HeaderValue::from_static("secret"));

        call(&state, RequestData::default(), &invalid).await;
        call(&state, carrier.clone(), &invalid).await;
        let limited = call(&state, carrier, &invalid).await;

        assert_eq!(limited["error"]["code"], error_codes::RATE_LIMITED);
        assert_eq!(
            *reported.lock().unwrap(),
            [StatusCode::UNAUTHORIZED, StatusCode::UNPROCESSABLE_ENTITY]
        );
    }

    #[tokio::test]
    async fn the_rate_limit_of_the_route_counts_each_item_of_a_batch() {
        let calls = Arc::new(AtomicUsize::new(0));
        let config = RateLimitConfig {
            requests: 1,
            ..RateLimitConfig::default()
        };
        let policy = RoutePolicy {
            rate_limit: Some(Arc::new(RateLimiter::from_config("rate_limit", &config).unwrap())),
            ..policy()
        };
        let state = state_with(Route::default(), policy, &calls).unwrap();
        let pay = |id: u32| json!({"jsonrpc": "2.0", "method": "pay", "id": id});

        let response = call(&state, RequestData::default(), &json!([pay(1), pay(2)])).await;

        assert_eq!(response[0]["result"], json!(null));
        assert_eq!(response[1]["error"]["code"], error_codes::RATE_LIMITED);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
