//! GraphQL error types and handling
//!
//! Provides error types compatible with async-graphql and HTTP response conversion.
//! All errors follow the GraphQL specification error format with extensions for
//! HTTP integration.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use spikard_http::ProblemCode;
use thiserror::Error;

/// Result type alias for GraphQL operations
pub type Result<T> = std::result::Result<T, GraphQLError>;

/// Errors that can occur during GraphQL operations
///
/// These errors are compatible with async-graphql error handling and can be
/// converted to structured HTTP responses matching the project's error fixtures.
#[derive(Error, Debug, Clone, Serialize, Deserialize)]
pub enum GraphQLError {
    /// Error during schema execution
    ///
    /// Occurs when the GraphQL executor encounters a runtime error during query execution.
    #[error("execution error: {0}")]
    ExecutionError(String),

    /// Error during schema building
    ///
    /// Occurs when schema construction fails due to invalid definitions or conflicts.
    #[error("schema build error: {0}")]
    SchemaBuildError(String),

    /// Error during request handling
    ///
    /// Occurs when the HTTP request cannot be properly handled or parsed.
    #[error("request handling error: {0}")]
    RequestHandlingError(String),

    /// Serialization error
    ///
    /// Occurs during JSON serialization/deserialization of GraphQL values.
    #[error("serialization error: {0}")]
    SerializationError(String),

    /// JSON parsing error
    ///
    /// Occurs when JSON input cannot be parsed.
    #[error("JSON error: {0}")]
    JsonError(String),

    /// GraphQL validation error
    ///
    /// Occurs when a GraphQL query fails schema validation.
    #[error("GraphQL validation error: {0}")]
    ValidationError(String),

    /// GraphQL parse error
    ///
    /// Occurs when the GraphQL query string cannot be parsed.
    #[error("GraphQL parse error: {0}")]
    ParseError(String),

    /// Authentication error
    ///
    /// Occurs when request authentication fails.
    #[error("Authentication error: {0}")]
    AuthenticationError(String),

    /// Authorization error
    ///
    /// Occurs when user lacks required permissions.
    #[error("Authorization error: {0}")]
    AuthorizationError(String),

    /// Not found error
    ///
    /// Occurs when a requested resource is not found.
    #[error("Not found: {0}")]
    NotFound(String),

    /// Rate limit error
    ///
    /// Occurs when rate limit is exceeded.
    #[error("Rate limit exceeded: {0}")]
    RateLimitExceeded(String),

    /// Invalid input error with validation details
    ///
    /// Occurs during input validation with detailed error information.
    #[error("Invalid input: {message}")]
    InvalidInput {
        /// Error message
        message: String,
    },

    /// Query complexity limit exceeded
    ///
    /// Occurs when a GraphQL query exceeds the configured complexity limit.
    #[error("Query complexity limit exceeded")]
    ComplexityLimitExceeded,

    /// Query depth limit exceeded
    ///
    /// Occurs when a GraphQL query exceeds the configured depth limit.
    #[error("Query depth limit exceeded")]
    DepthLimitExceeded,

    /// Introspection query rejected because introspection is disabled
    ///
    /// Occurs when a query selects `__schema` or `__type` while the schema was
    /// configured with introspection disabled.
    #[error("GraphQL introspection is disabled")]
    IntrospectionDisabled,

    /// Internal server error
    ///
    /// Occurs when an unexpected internal error happens.
    #[error("Internal server error: {0}")]
    InternalError(String),
}

impl GraphQLError {
    /// Convert error to HTTP status code
    ///
    /// Maps GraphQL error types to appropriate HTTP status codes:
    /// - 400: Bad Request for request-handling errors. Only callers of
    ///   `GraphQLHandler::handle_graphql` see it; the HTTP handlers answer a body that is not a GraphQL request
    ///   with a problem that has the status 400, 413 or 422
    /// - 401: Unauthorized for authentication errors
    /// - 403: Forbidden for authorization errors
    /// - 429: Too Many Requests for rate limit errors
    /// - 500: Internal Server Error for schema/serialization/internal errors
    /// - 200: OK for errors arising from processing the GraphQL document itself
    ///   (parse errors, validation failures, complexity/depth-limit rejections,
    ///   execution errors, invalid input, not-found results) — per the GraphQL
    ///   spec, these are reported as `errors` in the response body rather than
    ///   as HTTP-level failures.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use spikard_graphql::error::GraphQLError;
    ///
    /// let error = GraphQLError::AuthenticationError("Invalid token".to_string());
    /// assert_eq!(error.status_code(), 401);
    ///
    /// let error = GraphQLError::ExecutionError("Query failed".to_string());
    /// assert_eq!(error.status_code(), 200); // GraphQL spec: errors return 200 with errors in body
    /// ```
    #[must_use]
    pub const fn status_code(&self) -> u16 {
        match self {
            Self::RequestHandlingError(_) => 400,
            Self::AuthenticationError(_) => 401,
            Self::AuthorizationError(_) => 403,
            Self::ParseError(_)
            | Self::JsonError(_)
            | Self::ValidationError(_)
            | Self::InvalidInput { .. }
            | Self::NotFound(_)
            | Self::ExecutionError(_)
            | Self::ComplexityLimitExceeded
            | Self::DepthLimitExceeded
            | Self::IntrospectionDisabled => 200,
            Self::RateLimitExceeded(_) => 429,
            Self::SchemaBuildError(_) | Self::SerializationError(_) | Self::InternalError(_) => 500,
        }
    }

    /// Convert error to GraphQL error response JSON
    ///
    /// Returns a JSON object matching the GraphQL spec error format with
    /// structured extensions for HTTP integration.
    ///
    /// # Format
    ///
    /// ```json
    /// {
    ///   "errors": [
    ///     {
    ///       "message": "error message",
    ///       "extensions": {
    ///         "code": "ERROR_CODE",
    ///         "status": 400,
    ///         "type": "https://goldziher.github.io/spikard/errors/..."
    ///       }
    ///     }
    ///   ]
    /// }
    /// ```
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use spikard_graphql::error::GraphQLError;
    ///
    /// let error = GraphQLError::ValidationError("Invalid query".to_string());
    /// let json = error.to_graphql_response();
    /// assert!(json["errors"].is_array());
    /// ```
    #[must_use]
    pub fn to_graphql_response(&self) -> Value {
        json!({
            "errors": [{
                "message": self.to_string(),
                "extensions": {
                    "code": self.error_code(),
                    "status": self.status_code(),
                    "type": self.error_type_uri()
                }
            }]
        })
    }

    /// Convert error to structured HTTP error response
    ///
    /// Returns a JSON object matching the project's error fixture format,
    /// suitable for direct HTTP response conversion.
    ///
    /// # Format
    ///
    /// ```json
    /// {
    ///   "type": "https://goldziher.github.io/spikard/errors/...",
    ///   "title": "Error Title",
    ///   "status": 422,
    ///   "detail": "error message",
    ///   "code": "ERROR_CODE",
    ///   "errors": [
    ///     {
    ///       "type": "error_code",
    ///       "message": "error message"
    ///     }
    ///   ]
    /// }
    /// ```
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use spikard_graphql::error::GraphQLError;
    ///
    /// let error = GraphQLError::ValidationError("Invalid query".to_string());
    /// let json = error.to_http_response();
    /// assert_eq!(json["status"], 200);
    /// ```
    #[must_use]
    pub fn to_http_response(&self) -> Value {
        let status = self.status_code();
        let title = match self {
            Self::ParseError(_) | Self::JsonError(_) | Self::RequestHandlingError(_) => "Bad Request",
            Self::ValidationError(_)
            | Self::InvalidInput { .. }
            | Self::ComplexityLimitExceeded
            | Self::DepthLimitExceeded
            | Self::IntrospectionDisabled => "Validation Failed",
            Self::AuthenticationError(_) => "Unauthorized",
            Self::AuthorizationError(_) => "Forbidden",
            Self::NotFound(_) => "Not Found",
            Self::RateLimitExceeded(_) => "Too Many Requests",
            Self::ExecutionError(_) => "Execution Error",
            Self::SchemaBuildError(_) | Self::SerializationError(_) | Self::InternalError(_) => "Internal Server Error",
        };

        json!({
            "type": self.error_type_uri(),
            "title": title,
            "status": status,
            "detail": self.to_string(),
            "code": self.error_code(),
            "errors": [{
                "type": self.error_code(),
                "message": self.to_string()
            }]
        })
    }

    /// Whether the error condition is transient and may succeed on retry.
    ///
    /// Returns true for upstream/infrastructure failures (rate limit, internal
    /// error) and false for client-input errors (validation, parse, auth).
    /// Bindings forward this signal to retry/back-off logic.
    #[must_use]
    pub const fn is_transient(&self) -> bool {
        matches!(
            self,
            Self::RateLimitExceeded(_) | Self::InternalError(_) | Self::ExecutionError(_)
        )
    }

    /// Stable machine-readable error type identifier (`SCREAMING_SNAKE_CASE`).
    ///
    /// Public alias for the same codes returned by [`Self::error_code`], kept
    /// available to bindings that surface the identifier alongside the
    /// human-readable message.
    #[must_use]
    pub const fn error_type(&self) -> &'static str {
        self.error_code()
    }

    /// Get the error code suitable for machine parsing
    ///
    /// Returns a screaming `SNAKE_CASE` error code that identifies the error type.
    #[must_use]
    pub const fn error_code(&self) -> &'static str {
        match self {
            Self::ParseError(_) => "GRAPHQL_PARSE_ERROR",
            Self::JsonError(_) => "JSON_ERROR",
            Self::ValidationError(_) => "GRAPHQL_VALIDATION_FAILED",
            Self::ExecutionError(_) => "GRAPHQL_EXECUTION_ERROR",
            Self::SchemaBuildError(_) => "GRAPHQL_SCHEMA_BUILD_ERROR",
            Self::RequestHandlingError(_) => "REQUEST_HANDLING_ERROR",
            Self::SerializationError(_) => "SERIALIZATION_ERROR",
            Self::AuthenticationError(_) => "AUTHENTICATION_FAILED",
            Self::AuthorizationError(_) => "AUTHORIZATION_FAILED",
            Self::NotFound(_) => "NOT_FOUND",
            Self::RateLimitExceeded(_) => "RATE_LIMIT_EXCEEDED",
            Self::InvalidInput { .. } => "VALIDATION_ERROR",
            Self::ComplexityLimitExceeded => "GRAPHQL_COMPLEXITY_LIMIT_EXCEEDED",
            Self::DepthLimitExceeded => "GRAPHQL_DEPTH_LIMIT_EXCEEDED",
            Self::IntrospectionDisabled => "GRAPHQL_INTROSPECTION_DISABLED",
            Self::InternalError(_) => "INTERNAL_SERVER_ERROR",
        }
    }

    /// Get the error type URI for structured error responses
    ///
    /// The URI is the address of a page of the error reference. A failure outside the GraphQL document has the type of
    /// the [`ProblemCode`] with which the HTTP handler answers it. An error about the document has a type of its own,
    /// because it is not a problem document and its response has the status 200. `tests/error_pages.rs` renders the
    /// page of each such type.
    ///
    /// `NotFound` and `InvalidInput` are the exception. They have the type of the [`ProblemCode`] with the same
    /// meaning, although their response has the status 200 and not the status of the code.
    fn error_type_uri(&self) -> String {
        match self {
            Self::ParseError(_) => "https://goldziher.github.io/spikard/errors/graphql-parse-error".to_string(),
            Self::JsonError(_) => "https://goldziher.github.io/spikard/errors/json-error".to_string(),
            Self::ValidationError(_) => {
                "https://goldziher.github.io/spikard/errors/graphql-validation-error".to_string()
            }
            Self::ExecutionError(_) => "https://goldziher.github.io/spikard/errors/graphql-execution-error".to_string(),
            Self::ComplexityLimitExceeded => {
                "https://goldziher.github.io/spikard/errors/complexity-limit-exceeded".to_string()
            }
            Self::DepthLimitExceeded => "https://goldziher.github.io/spikard/errors/depth-limit-exceeded".to_string(),
            Self::IntrospectionDisabled => {
                "https://goldziher.github.io/spikard/errors/introspection-disabled".to_string()
            }
            Self::RequestHandlingError(_) => ProblemCode::BadRequest.type_uri(),
            Self::AuthenticationError(_) => ProblemCode::Unauthorized.type_uri(),
            Self::AuthorizationError(_) => ProblemCode::Forbidden.type_uri(),
            Self::NotFound(_) => ProblemCode::NotFound.type_uri(),
            Self::InvalidInput { .. } => ProblemCode::ValidationError.type_uri(),
            Self::RateLimitExceeded(_) => ProblemCode::RateLimited.type_uri(),
            Self::SchemaBuildError(_) | Self::SerializationError(_) | Self::InternalError(_) => {
                ProblemCode::InternalServerError.type_uri()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_status_code_parse_error() {
        let error = GraphQLError::ParseError("Invalid syntax".to_string());
        assert_eq!(error.status_code(), 200);
    }

    #[test]
    fn test_status_code_validation_error() {
        let error = GraphQLError::ValidationError("Invalid query".to_string());
        assert_eq!(error.status_code(), 200);
    }

    #[test]
    fn test_status_code_authentication_error() {
        let error = GraphQLError::AuthenticationError("Invalid token".to_string());
        assert_eq!(error.status_code(), 401);
    }

    #[test]
    fn test_status_code_authorization_error() {
        let error = GraphQLError::AuthorizationError("Forbidden".to_string());
        assert_eq!(error.status_code(), 403);
    }

    #[test]
    fn test_status_code_not_found() {
        let error = GraphQLError::NotFound("User not found".to_string());
        assert_eq!(error.status_code(), 200);
    }

    #[test]
    fn test_status_code_rate_limit() {
        let error = GraphQLError::RateLimitExceeded("Too many requests".to_string());
        assert_eq!(error.status_code(), 429);
    }

    #[test]
    fn test_status_code_execution_error() {
        let error = GraphQLError::ExecutionError("Query execution failed".to_string());
        assert_eq!(error.status_code(), 200);
    }

    #[test]
    fn test_to_graphql_response_structure() {
        let error = GraphQLError::ValidationError("Invalid query".to_string());
        let response = error.to_graphql_response();

        assert!(response["errors"].is_array());
        assert_eq!(response["errors"].as_array().unwrap().len(), 1);
        assert!(response["errors"][0]["message"].is_string());
        assert!(response["errors"][0]["extensions"]["code"].is_string());
        assert_eq!(response["errors"][0]["extensions"]["code"], "GRAPHQL_VALIDATION_FAILED");
        assert_eq!(response["errors"][0]["extensions"]["status"], 200);
    }

    #[test]
    fn test_to_http_response_structure() {
        let error = GraphQLError::AuthenticationError("Invalid token".to_string());
        let response = error.to_http_response();

        assert_eq!(response["status"], 401);
        assert_eq!(response["title"], "Unauthorized");
        assert_eq!(response["code"], "AUTHENTICATION_FAILED");
        assert!(response["type"].is_string());
        assert!(response["errors"].is_array());
        assert_eq!(response["errors"][0]["type"], "AUTHENTICATION_FAILED");
    }

    #[test]
    fn test_error_code_serialization() {
        let error = GraphQLError::InvalidInput {
            message: "Field required".to_string(),
        };
        assert_eq!(error.error_code(), "VALIDATION_ERROR");
    }

    #[test]
    fn test_error_type_uri_parse_error() {
        let error = GraphQLError::ParseError("Invalid".to_string());
        assert_eq!(
            error.error_type_uri(),
            "https://goldziher.github.io/spikard/errors/graphql-parse-error"
        );
    }

    #[test]
    fn a_failure_outside_the_document_has_the_type_of_its_problem_code() {
        for (error, code) in [
            (
                GraphQLError::RequestHandlingError(String::new()),
                ProblemCode::BadRequest,
            ),
            (
                GraphQLError::AuthenticationError(String::new()),
                ProblemCode::Unauthorized,
            ),
            (GraphQLError::AuthorizationError(String::new()), ProblemCode::Forbidden),
            (GraphQLError::RateLimitExceeded(String::new()), ProblemCode::RateLimited),
            (
                GraphQLError::SchemaBuildError(String::new()),
                ProblemCode::InternalServerError,
            ),
            (
                GraphQLError::SerializationError(String::new()),
                ProblemCode::InternalServerError,
            ),
            (
                GraphQLError::InternalError(String::new()),
                ProblemCode::InternalServerError,
            ),
        ] {
            assert_eq!(error.error_type_uri(), code.type_uri(), "{error:?}");
            assert_eq!(error.status_code(), code.status().as_u16(), "{error:?}");
        }
    }

    #[test]
    fn a_missing_resource_and_an_invalid_input_have_the_type_of_a_problem_code_and_the_status_200() {
        for (error, code) in [
            (GraphQLError::NotFound(String::new()), ProblemCode::NotFound),
            (
                GraphQLError::InvalidInput { message: String::new() },
                ProblemCode::ValidationError,
            ),
        ] {
            assert_eq!(error.error_type_uri(), code.type_uri(), "{error:?}");
            assert_eq!(error.status_code(), 200, "{error:?}");
        }
    }

    #[test]
    fn test_json_error_creation() {
        let json_error = GraphQLError::JsonError("Invalid JSON".to_string());
        assert_eq!(json_error.error_code(), "JSON_ERROR");
        assert_eq!(json_error.status_code(), 200);
    }

    #[test]
    fn test_error_message_display() {
        let error = GraphQLError::ExecutionError("Query failed".to_string());
        assert_eq!(error.to_string(), "execution error: Query failed");
    }

    #[test]
    fn test_invalid_input_error() {
        let error = GraphQLError::InvalidInput {
            message: "Invalid input provided".to_string(),
        };

        let response = error.to_http_response();
        assert_eq!(response["status"], 200);
        assert_eq!(response["title"], "Validation Failed");
    }

    #[test]
    fn test_rate_limit_error_status() {
        let error = GraphQLError::RateLimitExceeded("Limit: 100 requests/min".to_string());
        let response = error.to_http_response();
        assert_eq!(response["status"], 429);
        assert_eq!(response["title"], "Too Many Requests");
    }

    #[test]
    fn test_not_found_error_conversion() {
        let error = GraphQLError::NotFound("Product ID 123 not found".to_string());
        let response = error.to_http_response();
        assert_eq!(response["status"], 200);
        assert_eq!(response["title"], "Not Found");
        assert_eq!(response["errors"][0]["type"], "NOT_FOUND");
    }

    #[test]
    fn test_schema_build_error() {
        let error = GraphQLError::SchemaBuildError("Duplicate type definition".to_string());
        assert_eq!(error.status_code(), 500);
        let response = error.to_graphql_response();
        assert_eq!(
            response["errors"][0]["extensions"]["code"],
            "GRAPHQL_SCHEMA_BUILD_ERROR"
        );
    }

    #[test]
    fn test_complexity_limit_exceeded_status_code() {
        let error = GraphQLError::ComplexityLimitExceeded;
        assert_eq!(error.status_code(), 200);
        assert_eq!(error.error_code(), "GRAPHQL_COMPLEXITY_LIMIT_EXCEEDED");
    }

    #[test]
    fn test_depth_limit_exceeded_status_code() {
        let error = GraphQLError::DepthLimitExceeded;
        assert_eq!(error.status_code(), 200);
        assert_eq!(error.error_code(), "GRAPHQL_DEPTH_LIMIT_EXCEEDED");
    }

    #[test]
    fn test_complexity_limit_exceeded_response() {
        let error = GraphQLError::ComplexityLimitExceeded;
        let response = error.to_graphql_response();
        assert_eq!(
            response,
            serde_json::json!({"errors": [{
                "message": "Query complexity limit exceeded",
                "extensions": {
                    "code": "GRAPHQL_COMPLEXITY_LIMIT_EXCEEDED",
                    "status": 200,
                    "type": "https://goldziher.github.io/spikard/errors/complexity-limit-exceeded"
                }
            }]})
        );
    }

    #[test]
    fn test_depth_limit_exceeded_response() {
        let error = GraphQLError::DepthLimitExceeded;
        let response = error.to_graphql_response();
        assert_eq!(
            response,
            serde_json::json!({"errors": [{
                "message": "Query depth limit exceeded",
                "extensions": {
                    "code": "GRAPHQL_DEPTH_LIMIT_EXCEEDED",
                    "status": 200,
                    "type": "https://goldziher.github.io/spikard/errors/depth-limit-exceeded"
                }
            }]})
        );
    }

    #[test]
    fn test_complexity_limit_exceeded_error_type_uri() {
        let error = GraphQLError::ComplexityLimitExceeded;
        assert_eq!(
            error.error_type_uri(),
            "https://goldziher.github.io/spikard/errors/complexity-limit-exceeded"
        );
    }

    #[test]
    fn test_depth_limit_exceeded_error_type_uri() {
        let error = GraphQLError::DepthLimitExceeded;
        assert_eq!(
            error.error_type_uri(),
            "https://goldziher.github.io/spikard/errors/depth-limit-exceeded"
        );
    }

    #[test]
    fn test_all_error_codes_are_static() {
        let errors = vec![
            GraphQLError::ParseError(String::new()),
            GraphQLError::JsonError(String::new()),
            GraphQLError::ValidationError(String::new()),
            GraphQLError::ExecutionError(String::new()),
            GraphQLError::SchemaBuildError(String::new()),
            GraphQLError::RequestHandlingError(String::new()),
            GraphQLError::SerializationError(String::new()),
            GraphQLError::AuthenticationError(String::new()),
            GraphQLError::AuthorizationError(String::new()),
            GraphQLError::NotFound(String::new()),
            GraphQLError::RateLimitExceeded(String::new()),
            GraphQLError::InvalidInput { message: String::new() },
            GraphQLError::ComplexityLimitExceeded,
            GraphQLError::DepthLimitExceeded,
            GraphQLError::IntrospectionDisabled,
            GraphQLError::InternalError(String::new()),
        ];

        for error in errors {
            let code = error.error_code();
            let response = error.to_graphql_response();
            assert_eq!(response["errors"][0]["extensions"]["code"].as_str(), Some(code));
        }
    }
}
