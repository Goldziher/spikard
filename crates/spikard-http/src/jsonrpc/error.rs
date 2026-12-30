//! How a failure becomes a JSON-RPC error object.
//!
//! The `data` of every error object is the RFC 9457 problem document that an HTTP request with the same failure gets.

use super::protocol::{JsonRpcErrorResponse, error_codes};
use crate::error::Error;
use axum::http::StatusCode;
use axum::http::header::RETRY_AFTER;
use serde_json::Value;
use spikard_core::{HttpResponse, ProblemCode, ProblemDetails};

/// The error of a call, without the `id` of the call.
#[derive(Debug)]
pub(super) struct CallFailure {
    pub(super) code: i32,
    message: &'static str,
    problem: Box<ProblemDetails>,
}

impl CallFailure {
    /// The body is not JSON.
    pub(super) fn parse_error(error: &serde_json::Error) -> Self {
        let detail = format!(
            "The body is not valid JSON at line {}, column {}",
            error.line(),
            error.column()
        );
        Self {
            code: error_codes::PARSE_ERROR,
            message: "Parse error",
            problem: Box::new(ProblemDetails::bad_request(detail)),
        }
    }

    /// The body, or an item of a batch, is JSON but not a request.
    pub(super) fn invalid_request(detail: impl Into<String>) -> Self {
        let problem = ProblemDetails::from_code(ProblemCode::JsonrpcInvalidRequest).with_detail(detail);
        Self::new(ProblemCode::JsonrpcInvalidRequest.status(), problem)
    }

    /// The error object for `problem`, whose code follows from `status`.
    pub(super) fn new(status: StatusCode, problem: ProblemDetails) -> Self {
        let (code, message) = code_and_message(status, &problem.code);
        Self {
            code,
            message,
            problem: Box::new(problem),
        }
    }

    pub(super) fn into_response(self, id: Value) -> JsonRpcErrorResponse {
        let data = serde_json::to_value(&self.problem).unwrap_or_else(|error| {
            tracing::error!(%error, "failed to serialize a problem document");
            Value::Null
        });
        JsonRpcErrorResponse::error_with_data(self.code, self.message, data, id)
    }
}

/// The problem that the client receives for `error`.
///
/// `response` is the HTTP response of the error. A call has no headers, so its `Retry-After` becomes the member
/// `retry_after`. `request_id` is added to a failure of the server, unless the handler chose the document.
pub(super) fn problem_of(
    error: &Error,
    response: &HttpResponse,
    request_id: Option<&str>,
    expose_details: bool,
) -> ProblemDetails {
    let mut problem = error.to_client_problem(expose_details);
    let retry_after = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    if let Some(seconds) = retry_after {
        problem = problem.with_extension("retry_after", Value::from(seconds));
    }
    if let Some(id) = request_id
        && error.status().is_server_error()
        && !matches!(error, Error::Problem(_))
    {
        problem = problem.with_request_id(id);
    }
    problem
}

/// Put the body of a 4xx that the handler answered in the document of its status.
///
/// A body that is a problem document with this status takes the place of the document. Any other body becomes the member
/// `body`.
pub(super) fn with_answer(problem: ProblemDetails, status: StatusCode, body: Value) -> ProblemDetails {
    if body.is_null() {
        return problem;
    }
    match serde_json::from_value::<ProblemDetails>(body.clone()) {
        Ok(own) if own.status == status.as_u16() => own,
        _ => problem.with_extension("body", body),
    }
}

/// The code and the message of the error object for a problem with this status.
fn code_and_message(status: StatusCode, problem_code: &str) -> (i32, &'static str) {
    match ProblemCode::from_code(problem_code) {
        Some(ProblemCode::JsonrpcInvalidRequest) => return (error_codes::INVALID_REQUEST, "Invalid Request"),
        Some(ProblemCode::JsonrpcMethodNotFound) => return (error_codes::METHOD_NOT_FOUND, "Method not found"),
        _ => {}
    }
    match status {
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => (error_codes::INVALID_PARAMS, "Invalid params"),
        StatusCode::INTERNAL_SERVER_ERROR => (error_codes::INTERNAL_ERROR, "Internal error"),
        StatusCode::UNAUTHORIZED => (error_codes::UNAUTHORIZED, "Unauthorized"),
        StatusCode::FORBIDDEN => (error_codes::FORBIDDEN, "Forbidden"),
        StatusCode::NOT_FOUND => (error_codes::NOT_FOUND, "Not found"),
        StatusCode::TOO_MANY_REQUESTS => (error_codes::RATE_LIMITED, "Rate limit exceeded"),
        _ => (error_codes::SERVER_ERROR, "Server error"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    #[test]
    fn failing_call_carries_a_registered_problem_code() {
        for (problem_code, code) in [
            (ProblemCode::BadRequest, -32602),
            (ProblemCode::ValidationError, -32602),
            (ProblemCode::InternalServerError, -32603),
            (ProblemCode::DependencyError, -32603),
            (ProblemCode::Unauthorized, -32001),
            (ProblemCode::Forbidden, -32003),
            (ProblemCode::NotFound, -32004),
            (ProblemCode::RateLimited, -32029),
            (ProblemCode::Conflict, -32000),
            (ProblemCode::ServiceUnavailable, -32000),
            (ProblemCode::JsonrpcInvalidRequest, -32600),
            (ProblemCode::JsonrpcMethodNotFound, -32601),
        ] {
            let problem = ProblemDetails::from_code(problem_code);
            let response = CallFailure::new(problem_code.status(), problem).into_response(json!("a"));

            assert_eq!(response.error.code, code, "{problem_code:?}");
            assert_eq!(response.id, "a");
            let data: ProblemDetails = serde_json::from_value(response.error.data.unwrap()).unwrap();
            assert_eq!(data.code, problem_code.as_str());
            assert_eq!(data.status, problem_code.status().as_u16());
        }
    }

    #[test]
    fn a_rate_limited_call_says_when_to_retry() {
        let error = Error::RateLimited {
            retry_after: Duration::from_millis(1_500),
        };

        let problem = problem_of(&error, &error.to_response(), Some("req-1"), false);

        assert_eq!(problem.extensions["retry_after"], 2);
        assert!(!problem.extensions.contains_key("request_id"));
    }

    #[test]
    fn the_answer_of_the_handler_is_the_document_or_a_member_of_it() {
        let status = StatusCode::CONFLICT;
        let general = || ProblemDetails::from_code(ProblemCode::Conflict);
        let own = json!({"type": "https://example.com/taken", "title": "Taken", "status": 409, "code": "taken"});
        let other_status = json!({"type": "https://example.com/taken", "title": "Taken", "status": 400});

        assert_eq!(
            serde_json::to_value(with_answer(general(), status, own.clone())).unwrap(),
            own
        );
        for body in [other_status, json!("the name is taken")] {
            let problem = with_answer(general(), status, body.clone());
            assert_eq!(problem.code, "conflict");
            assert_eq!(problem.extensions["body"], body);
        }
        assert!(with_answer(general(), status, Value::Null).extensions.is_empty());
    }
}
