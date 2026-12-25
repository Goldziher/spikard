//! The contract of every error response: an RFC 9457 problem with a registered code.
//!
//! [`server`] and [`checked`] apply it to each response of a router, so a test that only looks at the status
//! still fails when the server answers an error in another shape. A handler may return any body it likes, so a
//! test whose handler returns its own 4xx or 5xx response calls the router without them.
//!
//! Test binaries that need no other helper include this file by path.

#![allow(dead_code)]

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, Method, Response, StatusCode};
use axum::middleware::Next;
use spikard_http::{CONTENT_TYPE_PROBLEM_JSON, ProblemCode, ProblemDetails};

/// Parse an error response, or say how it breaks the contract.
pub fn parse_problem(status: StatusCode, headers: &HeaderMap, body: &[u8]) -> Result<ProblemDetails, String> {
    let text = String::from_utf8_lossy(body);

    let content_type = headers.get(CONTENT_TYPE).and_then(|value| value.to_str().ok());
    if content_type != Some(CONTENT_TYPE_PROBLEM_JSON) {
        return Err(format!("{status} has the content type {content_type:?}: {text}"));
    }

    // ~keep `ProblemDetails` fills in an absent `code`, so the member is looked up in the document itself.
    let document: serde_json::Value = serde_json::from_slice(body)
        .map_err(|error| format!("{status} has a body that is not JSON ({error}): {text}"))?;
    let code = document["code"]
        .as_str()
        .ok_or_else(|| format!("{status} has no `code`: {text}"))?;
    if ProblemCode::from_code(code).is_none() {
        return Err(format!(
            "{status} has the code `{code}`, which is not registered: {text}"
        ));
    }

    let problem: ProblemDetails =
        serde_json::from_value(document).map_err(|error| format!("{status} has no problem body ({error}): {text}"))?;
    if problem.status != status.as_u16() {
        return Err(format!(
            "{status} has a problem with the status {}: {text}",
            problem.status
        ));
    }
    Ok(problem)
}

/// Read an error response and assert that it keeps the contract.
pub async fn read_problem(response: Response<Body>) -> ProblemDetails {
    let (parts, body) = response.into_parts();
    let body = to_bytes(body, usize::MAX).await.expect("the body is readable");
    parse_problem(parts.status, &parts.headers, &body).unwrap_or_else(|reason| panic!("{reason}"))
}

/// Make a router panic when it answers with a 4xx or 5xx response that breaks the contract.
pub fn checked(router: axum::Router) -> axum::Router {
    router.layer(axum::middleware::from_fn(check_response))
}

/// A test server for a [`checked`] router.
pub fn server(router: axum::Router) -> axum_test::TestServer {
    axum_test::TestServer::new(checked(router))
}

async fn check_response(request: Request, next: Next) -> Response<Body> {
    let method = request.method().clone();
    let path = request.uri().path().to_string();

    let response = next.run(request).await;

    let is_error = response.status().is_client_error() || response.status().is_server_error();
    // ~keep The response to a HEAD request has no body to check.
    if !is_error || method == Method::HEAD {
        return response;
    }

    let (parts, body) = response.into_parts();
    let body = to_bytes(body, usize::MAX).await.expect("the body is readable");
    if let Err(reason) = parse_problem(parts.status, &parts.headers, &body) {
        panic!("{method} {path}: {reason}");
    }
    Response::from_parts(parts, Body::from(body))
}
