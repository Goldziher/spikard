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
use axum::http::{Method, Request, Response, StatusCode, Uri};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spikard_http::{Error, Handler, HandlerResult, ProblemCode, RequestData};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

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

/// Parse the JSON body of a GraphQL request.
fn parse_graphql_request(raw_body: &[u8]) -> Result<GraphQLRequestPayload, GraphQLError> {
    let payload: GraphQLRequestPayload = serde_json::from_slice(raw_body)
        .map_err(|e| GraphQLError::RequestHandlingError(format!("Failed to parse GraphQL request: {e}")))?;
    check_variables(payload.variables.as_ref())?;
    Ok(payload)
}

/// Parse the URL parameters of a GraphQL request. An empty parameter counts as absent, except `query`.
fn parse_graphql_url(uri: &Uri) -> Result<GraphQLRequestPayload, GraphQLError> {
    let UrlQuery(parameters) =
        UrlQuery::<UrlParameters>::try_from_uri(uri).map_err(|e| GraphQLError::RequestHandlingError(e.to_string()))?;
    let query = parameters
        .query
        .ok_or_else(|| GraphQLError::RequestHandlingError("The URL parameter `query` is missing".to_string()))?;
    let variables = parameters
        .variables
        .filter(|text| !text.is_empty())
        .map(|text| serde_json::from_str::<Value>(&text))
        .transpose()
        .map_err(|e| {
            GraphQLError::RequestHandlingError(format!("The URL parameter `variables` is not valid JSON: {e}"))
        })?;
    check_variables(variables.as_ref())?;

    Ok(GraphQLRequestPayload {
        query,
        variables,
        operation_name: parameters.operation_name.filter(|name| !name.is_empty()),
    })
}

// ~keep async-graphql replaces variables that are not an object with an empty set, which would hide the
// mistake from the client.
fn check_variables(variables: Option<&Value>) -> Result<(), GraphQLError> {
    match variables {
        None | Some(Value::Null | Value::Object(_)) => Ok(()),
        Some(_) => Err(GraphQLError::RequestHandlingError(
            "`variables` must be a JSON object".to_string(),
        )),
    }
}

/// The request body as received, or serialized again when only the parsed form is available.
fn body_bytes(request_data: &RequestData) -> Bytes {
    request_data
        .raw_body
        .clone()
        .unwrap_or_else(|| serde_json::to_vec(&*request_data.body).map_or_else(|_| Bytes::new(), Bytes::from))
}

/// Read the GraphQL request out of an HTTP request.
///
/// GET and HEAD carry it in the URL and can only run a query. POST carries it in a JSON body.
pub(crate) async fn read_graphql_request(
    http_request: Request<Body>,
    request_data: RequestData,
) -> Result<async_graphql::Request, Error> {
    // ~keep A borrow of `Request<Body>` in the scrutinee would stay in scope across the await below, and
    // `Body` is not `Sync`.
    let method = http_request.method().clone();
    match method {
        Method::GET | Method::HEAD => {
            let payload = parse_graphql_url(http_request.uri()).map_err(http_error)?;
            let context = GraphQLRequestContext::from_http(&http_request, request_data);
            let mut request = payload.into_request(context);
            if !is_safe(&mut request) {
                return Err(Error::MethodNotAllowed {
                    allow: vec![Method::POST],
                });
            }
            Ok(request)
        }
        Method::POST => {
            require_json(http_request.headers())?;
            let body = body_bytes(&request_data);
            let context = GraphQLRequestContext::from_http(&http_request, request_data);
            let body = apply_body_limit(http_request, body).await?;
            Ok(parse_graphql_request(&body).map_err(http_error)?.into_request(context))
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
/// body that is read through this extension trait. Without one, axum's own default applies.
async fn apply_body_limit(http_request: Request<Body>, body: Bytes) -> Result<Bytes, Error> {
    let (parts, _) = http_request.into_parts();
    let limited = Request::from_parts(parts, Body::from(body)).with_limited_body();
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
    let body = match result {
        Ok(body) => body,
        Err(error) if error.status_code() == StatusCode::OK.as_u16() => error.to_graphql_response(),
        Err(error) => return Err(http_error(error)),
    };
    let mut response = Response::new(Body::from(body.to_string()));
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    Ok(response)
}

/// Convert an error that is not about the GraphQL document.
fn http_error(error: GraphQLError) -> Error {
    match error {
        GraphQLError::RequestHandlingError(detail) => Error::BadRequest { detail },
        GraphQLError::AuthenticationError(reason) => Error::Unauthorized {
            reason,
            challenge: HeaderValue::from_static("Bearer"),
        },
        GraphQLError::AuthorizationError(detail) => Error::Forbidden { detail },
        GraphQLError::RateLimitExceeded(detail) => Error::Rejected {
            code: ProblemCode::RateLimited,
            detail: Some(detail),
            retry_after: None,
        },
        error => Error::internal(error),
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
    /// Returns `GraphQLError` if the request body cannot be parsed or execution fails.
    pub async fn handle_graphql(&self, request_data: &RequestData) -> Result<Value, GraphQLError> {
        let payload = parse_graphql_request(&body_bytes(request_data))?;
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
    fn call(
        &self,
        request: Request<Body>,
        request_data: RequestData,
    ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let request = read_graphql_request(request, request_data).await?;
            respond(self.executor.execute_request(request).await)
        })
    }

    fn prefers_raw_json_body(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema};
    use serde_json::json;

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
    fn test_handler_prefers_raw_json_body() {
        let handler = make_test_handler();
        assert!(handler.prefers_raw_json_body());
    }

    #[test]
    fn resolvers_get_headers_and_cookies() {
        let handler = make_test_handler();
        assert!(handler.wants_headers());
        assert!(handler.wants_cookies());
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
        for query in [
            "variables=%7B%7D",
            "query=%7Bhello%7D&query=%7Bhello%7D",
            "query=%7Bhello%7D&variables=%7B",
            "query=%7Bhello%7D&variables=%5B1%5D",
        ] {
            let result = parse_graphql_url(&url(query));
            assert!(matches!(result, Err(GraphQLError::RequestHandlingError(_))), "{query}");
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

    #[tokio::test]
    async fn document_errors_use_the_errors_array() {
        let response = respond(Err(GraphQLError::DepthLimitExceeded)).expect("the response is not an HTTP failure");

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[CONTENT_TYPE], "application/json");
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body reads");
        let body: Value = serde_json::from_slice(&bytes).expect("body is JSON");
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
