//! GraphQL HTTP handler integration with Spikard
//!
//! This module provides HTTP request handling for GraphQL queries and mutations,
//! implementing the `Handler` trait for integration with Spikard's HTTP server
//! and tower-http middleware stack.

use crate::GraphQLExecutor;
use crate::error::GraphQLError;
use axum::{
    body::Body,
    http::{HeaderValue, Request, Response, StatusCode},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spikard_core::ProblemFieldError;
use spikard_http::{Error, Handler, HandlerResult, RequestData};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

/// Maximum allowed GraphQL query size (1MB)
const MAX_QUERY_SIZE: usize = 1_048_576;

/// GraphQL request payload
///
/// Represents a standard GraphQL HTTP request body as defined by the GraphQL
/// specification for application/json requests.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct GraphQLRequestPayload {
    /// The GraphQL query string
    pub query: String,

    /// Optional query variables as a JSON object
    #[serde(default)]
    pub variables: Option<Value>,

    /// Optional operation name for selecting which operation to execute
    /// when the query contains multiple operations
    #[serde(rename = "operationName")]
    pub operation_name: Option<String>,
}

/// GraphQL response payload
///
/// Represents a standard GraphQL HTTP response body containing data
/// and optional errors.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GraphQLResponsePayload {
    /// Execution result data
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,

    /// Execution errors (null if successful)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<GraphQLErrorResponse>>,

    /// Extensions (optional, for tracing, etc.)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extensions: Option<Value>,
}

/// GraphQL error response format
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GraphQLErrorResponse {
    /// Error message
    pub message: String,

    /// Optional locations in the query where the error occurred
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locations: Option<Vec<Value>>,

    /// Optional path to the field that caused the error
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<Vec<Value>>,

    /// Optional additional error details
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extensions: Option<Value>,
}

/// Why an HTTP body is not a GraphQL request
#[derive(Debug, thiserror::Error)]
pub(crate) enum PayloadError {
    /// The body is larger than `MAX_QUERY_SIZE`
    #[error("Request body exceeds maximum size of {} bytes", MAX_QUERY_SIZE)]
    TooLarge,
    /// The body is not JSON, or not an object with a `query`
    #[error("Failed to parse GraphQL request: {0}")]
    Json(#[from] serde_json::Error),
}

impl From<PayloadError> for GraphQLError {
    fn from(error: PayloadError) -> Self {
        Self::RequestHandlingError(error.to_string())
    }
}

impl From<PayloadError> for Error {
    fn from(error: PayloadError) -> Self {
        match error {
            PayloadError::TooLarge => Self::PayloadTooLarge { limit: MAX_QUERY_SIZE },
            PayloadError::Json(error) if error.is_data() => Self::Validation {
                errors: vec![ProblemFieldError {
                    error_type: "validation_error".to_string(),
                    loc: vec!["body".to_string()],
                    msg: error.to_string(),
                    ..ProblemFieldError::default()
                }],
            },
            PayloadError::Json(_) => Self::MalformedBody {
                detail: "Invalid JSON in request body".to_string(),
            },
        }
    }
}

/// Parse GraphQL request from HTTP request body
///
/// # Arguments
///
/// * `raw_body` - Raw request body bytes
///
/// # Returns
///
/// Parsed GraphQL request payload or error
fn parse_graphql_request(raw_body: &[u8]) -> Result<GraphQLRequestPayload, PayloadError> {
    if raw_body.len() > MAX_QUERY_SIZE {
        return Err(PayloadError::TooLarge);
    }
    parse_payload(raw_body)
}

/// Parse a GraphQL request without a check of its size
pub(crate) fn parse_payload(raw_body: &[u8]) -> Result<GraphQLRequestPayload, PayloadError> {
    Ok(serde_json::from_slice(raw_body)?)
}

/// The body of a request as bytes
pub(crate) fn body_bytes(request_data: &RequestData) -> Vec<u8> {
    request_data.raw_body.as_ref().map_or_else(
        || serde_json::to_vec(&request_data.body).unwrap_or_default(),
        |raw_body| raw_body.to_vec(),
    )
}

/// Create the HTTP response of an executed document
///
/// Errors of the document itself are part of a 200 response, in its `errors` array. Every other error ends the
/// request, and the server renders it as a problem document.
pub(crate) fn respond(result: Result<Value, GraphQLError>) -> HandlerResult {
    let body = match result {
        Ok(response) => response,
        Err(error) if error.status_code() == StatusCode::OK => error.to_graphql_response(),
        Err(error) => return Err(request_error(error)),
    };
    let body = serde_json::to_vec(&body).map_err(Error::internal)?;

    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/json")
        .body(Body::from(body))
        .map_err(Error::internal)
}

/// Convert a failure outside the document. Its text is not sent to the client.
fn request_error(error: GraphQLError) -> Error {
    match error {
        GraphQLError::AuthenticationError(reason) => Error::Unauthorized {
            reason,
            challenge: HeaderValue::from_static("Bearer"),
        },
        // The variant has no wait time. Zero makes the header name the shortest one, a second. ~keep
        GraphQLError::RateLimitExceeded(_) => Error::RateLimited {
            retry_after: Duration::ZERO,
        },
        _ => match StatusCode::from_u16(error.status_code()) {
            Ok(status) if status.is_client_error() => Error::HandlerStatus(status),
            _ => Error::internal(error),
        },
    }
}

/// GraphQL HTTP handler
///
/// Integrates GraphQL execution with Spikard's HTTP server and tower-http
/// middleware stack. Handles parsing GraphQL requests, executing them via
/// the GraphQL executor, and returning properly formatted responses.
///
/// # Type Parameters
///
/// * `Query` - The root GraphQL Query type
/// * `Mutation` - The root GraphQL Mutation type
/// * `Subscription` - The root GraphQL Subscription type
///
/// # Example
///
/// ```ignore
/// use spikard_graphql::{GraphQLHandler, GraphQLExecutor};
///
/// // With concrete types:
/// // let executor = GraphQLExecutor::<Query, Mutation, Subscription>::new(schema);
/// // let handler = GraphQLHandler::new(Arc::new(executor));
/// ```
#[derive(Debug)]
pub struct GraphQLHandler<Query, Mutation, Subscription> {
    executor: Arc<GraphQLExecutor<Query, Mutation, Subscription>>,
}

impl<Query, Mutation, Subscription> GraphQLHandler<Query, Mutation, Subscription>
where
    Query: async_graphql::ObjectType + Send + Sync + 'static,
    Mutation: async_graphql::ObjectType + Send + Sync + 'static,
    Subscription: async_graphql::SubscriptionType + Send + Sync + 'static,
{
    /// Create a new GraphQL handler
    ///
    /// # Arguments
    ///
    /// * `executor` - Arc-wrapped GraphQL executor instance
    ///
    /// # Returns
    ///
    /// A new `GraphQLHandler` instance
    #[must_use]
    pub const fn new(executor: Arc<GraphQLExecutor<Query, Mutation, Subscription>>) -> Self {
        Self { executor }
    }

    /// Handle a GraphQL request
    ///
    /// # Arguments
    ///
    /// * `request_data` - The incoming request data
    ///
    /// # Returns
    ///
    /// Handler result with GraphQL response
    ///
    /// # Errors
    ///
    /// Returns `GraphQLError` if the request body cannot be parsed or execution fails. A body that is not a GraphQL
    /// request is always a [`GraphQLError::RequestHandlingError`], with the status code 400. The HTTP handler tells
    /// the causes apart: it answers with a problem that has the status 400 for malformed JSON, 413 for a body over
    /// the size limit and 422 for JSON of the wrong shape.
    pub async fn handle_graphql(&self, request_data: &RequestData) -> Result<Value, GraphQLError> {
        self.execute(parse_graphql_request(&body_bytes(request_data))?).await
    }

    async fn execute(&self, payload: GraphQLRequestPayload) -> Result<Value, GraphQLError> {
        self.executor
            .execute(
                &payload.query,
                payload.variables.as_ref(),
                payload.operation_name.as_deref(),
            )
            .await
    }
}

impl<Query, Mutation, Subscription> Clone for GraphQLHandler<Query, Mutation, Subscription> {
    fn clone(&self) -> Self {
        Self {
            executor: Arc::clone(&self.executor),
        }
    }
}

impl<Query, Mutation, Subscription> Handler for GraphQLHandler<Query, Mutation, Subscription>
where
    Query: async_graphql::ObjectType + Send + Sync + 'static,
    Mutation: async_graphql::ObjectType + Send + Sync + 'static,
    Subscription: async_graphql::SubscriptionType + Send + Sync + 'static,
{
    fn call(
        &self,
        _request: Request<Body>,
        request_data: RequestData,
    ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let payload = parse_graphql_request(&body_bytes(&request_data))?;
            respond(self.execute(payload).await)
        })
    }

    fn prefers_raw_json_body(&self) -> bool {
        true
    }

    fn wants_headers(&self) -> bool {
        false
    }

    fn wants_cookies(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema};
    use serde_json::json;
    use std::collections::HashMap;

    #[derive(Default)]
    struct TestQuery;

    #[Object]
    impl TestQuery {
        async fn hello(&self) -> &'static str {
            "world"
        }
    }

    fn make_test_handler() -> GraphQLHandler<TestQuery, EmptyMutation, EmptySubscription> {
        let schema = Schema::build(TestQuery, EmptyMutation, EmptySubscription).finish();
        let executor = Arc::new(GraphQLExecutor::new(schema));
        GraphQLHandler::new(executor)
    }

    async fn call(body: impl Into<bytes::Bytes>) -> HandlerResult {
        let request_data = RequestData {
            path_params: Arc::new(HashMap::new()),
            query_params: Arc::new(json!({})),
            validated_params: None,
            raw_query_params: Arc::new(HashMap::new()),
            body: Arc::new(Value::Null),
            raw_body: Some(body.into()),
            headers: Arc::new(HashMap::new()),
            cookies: Arc::new(HashMap::new()),
            method: "POST".to_string(),
            path: "/graphql".to_string(),
            dependencies: None,
        };
        make_test_handler()
            .call(Request::new(Body::empty()), request_data)
            .await
    }

    #[tokio::test]
    async fn test_document_errors_are_a_graphql_response() {
        for (body, message) in [
            (
                r#"{"query":""}"#,
                "GraphQL validation error: Query string cannot be empty",
            ),
            (
                r#"{"query":"{ missing }"}"#,
                "Unknown field \"missing\" on type \"TestQuery\".",
            ),
        ] {
            let response = call(body).await.expect("a GraphQL response");

            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.headers()["content-type"], "application/json");
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let response: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(response["errors"][0]["message"], message);
        }
    }

    #[tokio::test]
    async fn test_malformed_body_is_a_400_and_a_wrong_shape_is_a_422() {
        for (body, status, code) in [
            (r#"{"query":"#, 400, "bad_request"),
            ("{}", 422, "validation_error"),
            (r#"{"query":7}"#, 422, "validation_error"),
        ] {
            let error = call(body).await.expect_err("not a GraphQL request");

            assert_eq!(error.status().as_u16(), status, "{body}");
            assert_eq!(error.to_problem().code, code, "{body}");
        }
    }

    #[tokio::test]
    async fn test_body_over_the_size_limit_is_a_413() {
        let query = r#"{"query":"{ hello }"}"#;
        let padded = |size: usize| format!("{query}{}", " ".repeat(size - query.len()));

        let response = call(padded(MAX_QUERY_SIZE)).await.expect("a body at the limit");
        assert_eq!(response.status(), StatusCode::OK);

        let problem = call(padded(MAX_QUERY_SIZE + 1))
            .await
            .expect_err("a body over the limit")
            .to_problem();
        assert_eq!(problem.status, 413);
        assert_eq!(problem.code, "payload_too_large");
        assert_eq!(
            problem.detail.as_deref(),
            Some("The request body exceeds the limit of 1048576 bytes")
        );
    }

    #[test]
    fn test_authentication_and_rate_limit_failures_carry_their_header() {
        // The server renders `challenge` as WWW-Authenticate and `retry_after` as Retry-After, at least 1. ~keep
        let unauthorized = respond(Err(GraphQLError::AuthenticationError("no token".into())));
        let limited = respond(Err(GraphQLError::RateLimitExceeded("quota".into())));

        assert!(
            matches!(
                &unauthorized,
                Err(Error::Unauthorized { reason, challenge }) if reason == "no token" && challenge == "Bearer"
            ),
            "{unauthorized:?}"
        );
        assert!(
            matches!(&limited, Err(Error::RateLimited { retry_after }) if retry_after.is_zero()),
            "{limited:?}"
        );
    }

    #[test]
    fn test_failures_outside_the_document_end_the_request() {
        for (error, status, code) in [
            (
                GraphQLError::AuthenticationError("SENTINEL".into()),
                401,
                "unauthorized",
            ),
            (GraphQLError::AuthorizationError("SENTINEL".into()), 403, "forbidden"),
            (GraphQLError::RateLimitExceeded("SENTINEL".into()), 429, "rate_limited"),
            (
                GraphQLError::InternalError("SENTINEL".into()),
                500,
                "internal_server_error",
            ),
        ] {
            let problem = respond(Err(error)).expect_err("a failure").to_problem();

            assert_eq!(problem.status, status);
            assert_eq!(problem.code, code);
            assert!(!problem.to_json().unwrap().contains("SENTINEL"));
        }
    }

    #[test]
    fn test_graphql_request_payload_parsing_minimal() {
        let json = r#"{"query":"{ hello }"}"#;
        let payload: GraphQLRequestPayload = serde_json::from_str(json).unwrap();

        assert_eq!(payload.query, "{ hello }");
        assert!(payload.variables.is_none());
        assert!(payload.operation_name.is_none());
    }

    #[test]
    fn test_graphql_request_payload_parsing_with_variables() {
        let json = r#"{"query":"query GetUser($id: ID!) { user(id: $id) { name } }","variables":{"id":"123"}}"#;
        let payload: GraphQLRequestPayload = serde_json::from_str(json).unwrap();

        assert_eq!(payload.query, "query GetUser($id: ID!) { user(id: $id) { name } }");
        assert!(payload.variables.is_some());
        assert_eq!(payload.variables.as_ref().unwrap()["id"], "123");
    }

    #[test]
    fn test_graphql_request_payload_parsing_with_operation_name() {
        let json =
            r#"{"query":"query GetUser { user { name } } query ListUsers { users { id } }","operationName":"GetUser"}"#;
        let payload: GraphQLRequestPayload = serde_json::from_str(json).unwrap();

        assert_eq!(payload.operation_name, Some("GetUser".to_string()));
    }

    #[test]
    fn test_graphql_request_payload_serialization() {
        let payload = GraphQLRequestPayload {
            query: "{ hello }".to_string(),
            variables: Some(json!({"test": "value"})),
            operation_name: Some("TestOp".to_string()),
        };

        let json = serde_json::to_string(&payload).unwrap();
        let parsed: GraphQLRequestPayload = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed.query, payload.query);
        assert_eq!(parsed.variables, payload.variables);
        assert_eq!(parsed.operation_name, payload.operation_name);
    }

    #[test]
    fn test_graphql_response_payload_success() {
        let payload = GraphQLResponsePayload {
            data: Some(json!({"hello": "world"})),
            errors: None,
            extensions: None,
        };

        let json = serde_json::to_string(&payload).unwrap();
        assert!(json.contains("\"data\""));
        assert!(!json.contains("\"errors\""));
    }

    #[test]
    fn test_graphql_response_payload_with_errors() {
        let error = GraphQLErrorResponse {
            message: "Test error".to_string(),
            locations: None,
            path: None,
            extensions: None,
        };

        let payload = GraphQLResponsePayload {
            data: None,
            errors: Some(vec![error]),
            extensions: None,
        };

        let json = serde_json::to_string(&payload).unwrap();
        assert!(json.contains("\"errors\""));
        assert!(json.contains("Test error"));
    }

    #[test]
    fn test_parse_request_invalid_json() {
        let result = parse_graphql_request(b"invalid json");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_request_missing_query() {
        let result = parse_graphql_request(b"{}");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_request_exceeds_size_limit() {
        let huge_request = vec![b'x'; MAX_QUERY_SIZE + 1];
        let result = parse_graphql_request(&huge_request);
        assert!(result.is_err());
        match GraphQLError::from(result.unwrap_err()) {
            GraphQLError::RequestHandlingError(msg) => {
                assert!(msg.contains("exceeds maximum size"));
                assert!(msg.contains("1048576"));
            }
            _ => panic!("Expected RequestHandlingError"),
        }
    }

    #[test]
    fn test_parse_request_at_size_limit() {
        let request_at_limit = vec![b'x'; MAX_QUERY_SIZE];
        let result = parse_graphql_request(&request_at_limit);
        assert!(result.is_err());
        match GraphQLError::from(result.unwrap_err()) {
            GraphQLError::RequestHandlingError(msg) => {
                assert!(!msg.contains("exceeds maximum size"));
                assert!(msg.contains("Failed to parse GraphQL request"));
            }
            _ => panic!("Expected RequestHandlingError"),
        }
    }

    #[test]
    fn test_parse_request_normal_size_succeeds() {
        let json = r#"{"query":"{ hello }"}"#;
        let result = parse_graphql_request(json.as_bytes());
        assert!(result.is_ok());
        let payload = result.unwrap();
        assert_eq!(payload.query, "{ hello }");
    }

    #[test]
    fn test_handler_prefers_raw_json_body() {
        let handler = make_test_handler();
        assert!(handler.prefers_raw_json_body());
    }

    #[test]
    fn test_handler_does_not_want_headers() {
        let handler = make_test_handler();
        assert!(!handler.wants_headers());
    }

    #[test]
    fn test_handler_does_not_want_cookies() {
        let handler = make_test_handler();
        assert!(!handler.wants_cookies());
    }

    #[test]
    fn test_handler_clone() {
        let handler1 = make_test_handler();
        let handler2 = handler1.clone();

        assert!(Arc::ptr_eq(&handler1.executor, &handler2.executor));
    }
}
