//! GraphQL HTTP handler integration with Spikard
//!
//! This module provides HTTP request handling for GraphQL queries and mutations,
//! implementing the `Handler` trait for integration with Spikard's HTTP server
//! and tower-http middleware stack.

use crate::GraphQLExecutor;
use crate::context::GraphQLRequestContext;
use crate::error::GraphQLError;
use async_graphql::Variables;
use async_graphql_parser::types::{DocumentOperations, ExecutableDocument, OperationType};
use axum::RequestExt;
use axum::body::{Body, Bytes};
use axum::extract::Query as UrlQuery;
use axum::http::header::{CONTENT_TYPE, HeaderMap, HeaderValue};
use axum::http::{Method, Request, StatusCode, Uri};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spikard_http::{
    Error, Handler, HandlerCapabilities, HandlerResult, HttpResponse, ProblemCode, ProblemFieldError, RequestData,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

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

impl GraphQLRequestPayload {
    /// Create a payload without variables and operation name.
    #[must_use]
    pub fn new(query: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            variables: None,
            operation_name: None,
        }
    }

    /// Build the `async-graphql` request, with `context` readable from every resolver.
    pub(crate) fn into_request(self, context: GraphQLRequestContext) -> async_graphql::Request {
        let mut request = async_graphql::Request::new(self.query).data(context);
        if let Some(variables) = self.variables {
            request = request.variables(Variables::from_json(variables));
        }
        if let Some(name) = self.operation_name {
            request = request.operation_name(name);
        }
        request
    }
}

/// The URL parameters of a GraphQL request over GET.
#[derive(Debug, Deserialize)]
struct UrlParameters {
    query: Option<String>,
    variables: Option<String>,
    #[serde(rename = "operationName")]
    operation_name: Option<String>,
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

/// Why an HTTP request is not a GraphQL request
#[derive(Debug, thiserror::Error)]
enum PayloadError {
    /// The body is not JSON, or not an object with a `query`
    #[error("Failed to parse GraphQL request: {0}")]
    Json(#[from] serde_json::Error),
    /// The URL cannot be decoded
    #[error("{0}")]
    Url(String),
    /// A part of the request is absent or has another type
    #[error("{message}")]
    Shape {
        /// Where the part belongs
        loc: [&'static str; 2],
        /// What is wrong with it
        message: &'static str,
    },
}

impl From<PayloadError> for GraphQLError {
    fn from(error: PayloadError) -> Self {
        Self::RequestHandlingError(error.to_string())
    }
}

impl From<PayloadError> for Error {
    fn from(error: PayloadError) -> Self {
        let msg = error.to_string();
        match error {
            PayloadError::Json(error) if error.is_data() => validation_error(&["body"], msg),
            PayloadError::Json(_) => Self::MalformedBody {
                detail: "Invalid JSON in request body".to_string(),
            },
            PayloadError::Url(detail) => Self::BadRequest { detail },
            PayloadError::Shape { loc, .. } => validation_error(&loc, msg),
        }
    }
}

fn validation_error(loc: &[&str], msg: String) -> Error {
    Error::Validation {
        errors: vec![ProblemFieldError {
            error_type: "validation_error".to_string(),
            loc: loc.iter().map(|part| (*part).to_string()).collect(),
            msg,
            ..ProblemFieldError::default()
        }],
    }
}

/// Parse the JSON body of a GraphQL request.
fn parse_graphql_request(raw_body: &[u8]) -> Result<GraphQLRequestPayload, PayloadError> {
    let payload: GraphQLRequestPayload = serde_json::from_slice(raw_body)?;
    check_variables("body", payload.variables.as_ref())?;
    Ok(payload)
}

/// Parse the URL parameters of a GraphQL request. An empty parameter counts as absent, except `query`.
fn parse_graphql_url(uri: &Uri) -> Result<GraphQLRequestPayload, PayloadError> {
    let UrlQuery(parameters) =
        UrlQuery::<UrlParameters>::try_from_uri(uri).map_err(|e| PayloadError::Url(e.to_string()))?;
    let query = parameters.query.ok_or(PayloadError::Shape {
        loc: ["query", "query"],
        message: "The URL parameter `query` is missing",
    })?;
    let variables = parameters
        .variables
        .filter(|text| !text.is_empty())
        .map(|text| serde_json::from_str::<Value>(&text))
        .transpose()
        .map_err(|e| PayloadError::Url(format!("The URL parameter `variables` is not valid JSON: {e}")))?;
    check_variables("query", variables.as_ref())?;

    Ok(GraphQLRequestPayload {
        query,
        variables,
        operation_name: parameters.operation_name.filter(|name| !name.is_empty()),
    })
}

// ~keep async-graphql replaces variables that are not an object with an empty set, which would hide the
// mistake from the client.
const fn check_variables(source: &'static str, variables: Option<&Value>) -> Result<(), PayloadError> {
    match variables {
        None | Some(Value::Null | Value::Object(_)) => Ok(()),
        Some(_) => Err(PayloadError::Shape {
            loc: [source, "variables"],
            message: "`variables` must be a JSON object",
        }),
    }
}

/// Read the GraphQL request out of an HTTP request.
///
/// GET and HEAD carry it in the URL and can only run a query. POST carries it in a JSON body.
pub(crate) async fn read_graphql_request(request: RequestData) -> Result<async_graphql::Request, Error> {
    let method = request.method().clone();
    match method {
        Method::GET | Method::HEAD => {
            let payload = parse_graphql_url(request.uri())?;
            let mut request = payload.into_request(GraphQLRequestContext::new(request));
            if !is_safe(&mut request) {
                return Err(Error::MethodNotAllowed {
                    allow: vec![Method::POST],
                });
            }
            Ok(request)
        }
        Method::POST => {
            require_json(request.headers())?;
            let body = apply_body_limit(&request).await?;
            let payload = parse_graphql_request(&body)?;
            Ok(payload.into_request(GraphQLRequestContext::new(request)))
        }
        _ => Err(Error::MethodNotAllowed {
            allow: vec![Method::GET, Method::POST],
        }),
    }
}

/// Whether a request runs nothing but a query.
///
/// A request for which `async-graphql` finds no operation is safe: it reports an error and runs nothing.
fn is_safe(request: &mut async_graphql::Request) -> bool {
    let operation_name = request.operation_name.clone();
    request.parsed_query().map_or(true, |document| {
        matches!(
            selected_operation(document, operation_name.as_deref()),
            None | Some(OperationType::Query)
        )
    })
}

/// The type of the operation that `async-graphql` picks from a document, by the same rules.
fn selected_operation(document: &ExecutableDocument, operation_name: Option<&str>) -> Option<OperationType> {
    let operation = match (&document.operations, operation_name) {
        (DocumentOperations::Single(operation), None) => Some(operation),
        (DocumentOperations::Multiple(operations), Some(name)) => operations.get(name),
        (DocumentOperations::Multiple(operations), None) if operations.len() == 1 => operations.values().next(),
        (DocumentOperations::Single(_), Some(_)) | (DocumentOperations::Multiple(_), None) => None,
    };
    operation.map(|operation| operation.node.ty)
}

/// Refuse a body that does not say it is JSON.
///
/// A web page can send the other content types to another origin without a CORS preflight.
fn require_json(headers: &HeaderMap) -> Result<(), Error> {
    let content_type = headers.get(CONTENT_TYPE).and_then(|value| value.to_str().ok());
    let is_json = content_type.is_some_and(|value| {
        let essence = value.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        essence == "application/json" || (essence.starts_with("application/") && essence.ends_with("+json"))
    });
    if is_json {
        return Ok(());
    }
    Err(Error::UnsupportedMediaType {
        content_type: content_type.map(str::to_string),
    })
}

/// Refuse a body over the limit that the server set on the request.
///
/// `ServerConfig::max_body_size` reaches a handler as axum's default body limit, which applies only to a
/// body that is read through this extension trait. A server without a limit disables it.
async fn apply_body_limit(request: &RequestData) -> Result<Bytes, Error> {
    // ~keep axum stores the limit in the extensions of the request.
    let mut limited = Request::new(Body::from(request.body().clone()));
    *limited.extensions_mut() = request.extensions().clone();
    let limited = limited.with_limited_body();
    // ~keep The bytes are in memory, so the limit is the only way in which this read can fail.
    axum::body::to_bytes(limited.into_body(), usize::MAX)
        .await
        .map_err(|_| Error::Rejected {
            code: ProblemCode::PayloadTooLarge,
            detail: Some("The GraphQL request body exceeds the body limit of the server".to_string()),
            retry_after: None,
        })
}

/// Build the HTTP response for a GraphQL execution result.
///
/// Errors about the GraphQL document answer 200 with the GraphQL `errors` array. Failures of the
/// HTTP request itself are errors, which the server renders as an RFC 9457 problem document.
pub(crate) fn respond(result: Result<Value, GraphQLError>) -> HandlerResult {
    match result {
        Ok(body) => Ok(HttpResponse::json(body)),
        Err(error) if error.status_code() == StatusCode::OK.as_u16() => {
            Ok(HttpResponse::json(error.to_graphql_response()))
        }
        Err(error) => Err(request_error(error)),
    }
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
/// // let builder = async_graphql::Schema::build(Query, Mutation, Subscription);
/// // let executor = GraphQLExecutor::new(builder);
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

    /// Execute the GraphQL request in the JSON body of `request_data`.
    ///
    /// This skips the checks of the HTTP request, such as the method, the content type and the body limit.
    ///
    /// # Errors
    ///
    /// Returns `GraphQLError` if the request body cannot be parsed or execution fails. A body that is not a GraphQL
    /// request is always a [`GraphQLError::RequestHandlingError`], with the status code 400. The HTTP handler tells
    /// the causes apart: it answers with a problem that has the status 400 for malformed JSON and 422 for JSON of the
    /// wrong shape.
    pub async fn handle_graphql(&self, request_data: &RequestData) -> Result<Value, GraphQLError> {
        let payload = parse_graphql_request(request_data.body())?;
        self.executor
            .execute(payload, GraphQLRequestContext::new(request_data.clone()))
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
    fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let request = read_graphql_request(request).await?;
            respond(self.executor.execute_request(request).await)
        })
    }

    fn capabilities(&self) -> HandlerCapabilities {
        HandlerCapabilities::builder().parsed_body(false).build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema};
    use serde_json::json;
    use spikard_http::ResponseBody;

    #[derive(Default)]
    struct TestQuery;

    #[Object]
    impl TestQuery {
        async fn hello(&self) -> &'static str {
            "world"
        }
    }

    fn make_test_handler() -> GraphQLHandler<TestQuery, EmptyMutation, EmptySubscription> {
        let builder = Schema::build(TestQuery, EmptyMutation, EmptySubscription);
        let executor = Arc::new(GraphQLExecutor::new(builder));
        GraphQLHandler::new(executor)
    }

    async fn call(body: &'static str) -> HandlerResult {
        let request = RequestData::builder(Method::POST, Uri::from_static("/graphql"))
            .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
            .body(Bytes::from_static(body.as_bytes()))
            .build();
        make_test_handler().call(request).await
    }

    fn json_body(response: &HttpResponse) -> &Value {
        match response.body() {
            ResponseBody::Json(body) => body,
            body => panic!("expected a JSON body, got {body:?}"),
        }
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
            assert_eq!(response.headers()[CONTENT_TYPE], "application/json");
            assert_eq!(json_body(&response)["errors"][0]["message"], message);
        }
    }

    #[tokio::test]
    async fn test_malformed_body_is_a_400_and_a_wrong_shape_is_a_422() {
        for (body, status, code) in [
            (r#"{"query":"#, 400, "bad_request"),
            ("{}", 422, "validation_error"),
            (r#"{"query":7}"#, 422, "validation_error"),
            (r#"{"query":"{ hello }","variables":[1]}"#, 422, "validation_error"),
        ] {
            let error = call(body).await.expect_err("not a GraphQL request");

            assert_eq!(error.status().as_u16(), status, "{body}");
            assert_eq!(error.to_problem().code, code, "{body}");
        }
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
    fn test_parse_request_normal_size_succeeds() {
        let json = r#"{"query":"{ hello }"}"#;
        let result = parse_graphql_request(json.as_bytes());
        assert!(result.is_ok());
        let payload = result.unwrap();
        assert_eq!(payload.query, "{ hello }");
    }

    #[test]
    fn the_server_does_not_parse_the_body() {
        assert!(!make_test_handler().capabilities().parsed_body);
    }

    #[test]
    fn resolvers_get_headers_and_cookies() {
        let capabilities = make_test_handler().capabilities();
        assert!(capabilities.headers);
        assert!(capabilities.cookies);
    }

    #[test]
    fn test_handler_clone() {
        let handler1 = make_test_handler();
        let handler2 = handler1.clone();

        assert!(Arc::ptr_eq(&handler1.executor, &handler2.executor));
    }

    fn url(query: &str) -> Uri {
        format!("/graphql?{query}").parse().expect("URI is valid")
    }

    #[test]
    fn url_parameters_are_decoded() {
        let payload = parse_graphql_url(&url(
            "query=query+Get%7Bhello%7D&variables=%7B%22id%22%3A%221%22%7D&operationName=Get&other=1",
        ))
        .expect("parameters are valid");

        assert_eq!(payload.query, "query Get{hello}");
        assert_eq!(payload.variables, Some(json!({"id": "1"})));
        assert_eq!(payload.operation_name.as_deref(), Some("Get"));
    }

    #[test]
    fn empty_optional_url_parameters_are_absent() {
        let payload = parse_graphql_url(&url("query=%7Bhello%7D&variables=&operationName=")).expect("query is present");

        assert_eq!(payload.variables, None);
        assert_eq!(payload.operation_name, None);
    }

    #[test]
    fn malformed_url_parameters_are_errors() {
        for (query, status) in [
            ("variables=%7B%7D", 422),
            ("query=%7Bhello%7D&query=%7Bhello%7D", 400),
            ("query=%7Bhello%7D&variables=%7B", 400),
            ("query=%7Bhello%7D&variables=%5B1%5D", 422),
        ] {
            let error = parse_graphql_url(&url(query)).expect_err("not a GraphQL request");
            assert_eq!(Error::from(error).status().as_u16(), status, "{query}");
        }
    }

    #[test]
    fn body_variables_must_be_an_object() {
        assert!(parse_graphql_request(br#"{"query": "{ hello }", "variables": null}"#).is_ok());
        assert!(parse_graphql_request(br#"{"query": "{ hello }", "variables": "id=1"}"#).is_err());
    }

    fn is_safe_document(query: &str, operation_name: Option<&str>) -> bool {
        let mut request = async_graphql::Request::new(query);
        request.operation_name = operation_name.map(str::to_string);
        is_safe(&mut request)
    }

    #[test]
    fn only_a_query_is_safe() {
        let two_operations = "query Read { hello } mutation Write { hello }";
        for (query, operation_name, expected) in [
            ("{ hello }", None, true),
            ("mutation { hello }", None, false),
            ("mutation Write { hello }", None, false),
            ("subscription { hello }", None, false),
            (two_operations, Some("Read"), true),
            (two_operations, Some("Write"), false),
            // ~keep async-graphql runs nothing for the next three.
            (two_operations, None, true),
            (two_operations, Some("Other"), true),
            ("mutation {", None, true),
        ] {
            assert_eq!(
                is_safe_document(query, operation_name),
                expected,
                "{query} {operation_name:?}"
            );
        }
    }

    #[test]
    fn only_json_content_types_are_accepted() {
        for (content_type, accepted) in [
            ("application/json", true),
            ("Application/JSON; charset=utf-8", true),
            ("application/vnd.api+json", true),
            ("text/plain", false),
            ("application/x-www-form-urlencoded", false),
            ("application/jsonp", false),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
            assert_eq!(require_json(&headers).is_ok(), accepted, "{content_type}");
        }
        assert!(require_json(&HeaderMap::new()).is_err());
    }

    #[test]
    fn document_errors_use_the_errors_array() {
        let response = respond(Err(GraphQLError::DepthLimitExceeded)).expect("the response is not an HTTP failure");

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[CONTENT_TYPE], "application/json");
        let body = json_body(&response);
        assert_eq!(body["errors"][0]["extensions"]["code"], "GRAPHQL_DEPTH_LIMIT_EXCEEDED");
    }

    #[test]
    fn server_errors_are_problems_without_internal_detail() {
        let error = respond(Err(GraphQLError::InternalError("password=hunter2".to_string())))
            .expect_err("a server error is an HTTP failure");

        assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let problem = error.to_problem().to_json().expect("problem serializes");
        assert!(problem.contains("\"internal_server_error\""), "{problem}");
        assert!(!problem.contains("hunter2"), "{problem}");
    }
}
