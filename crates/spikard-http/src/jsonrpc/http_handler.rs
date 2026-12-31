//! The HTTP side of the JSON-RPC endpoint.
//!
//! | Status | When |
//! | --- | --- |
//! | 200 | There is a response object, also one with an error |
//! | 204 | The body has only notifications |
//! | 400 | The body could not be read or is not UTF-8 |
//! | 413 | The body is larger than the limit |
//! | 415 | The content type is missing or is not `application/json` |
//!
//! Every 4xx has an RFC 9457 problem document as its body.

use super::dispatch::{JsonRpcDispatcher, JsonRpcReply};
use crate::error::Error;
use crate::handler_trait::RequestData;
use axum::Extension;
use axum::extract::State;
use axum::extract::rejection::StringRejection;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use spikard_core::ProblemCode;
use std::sync::Arc;

/// Answer a request with one call or a batch.
///
/// `carrier` is the request as the `on_request` hooks and step 8 left it.
pub(super) async fn handle_jsonrpc(
    State(dispatcher): State<Arc<JsonRpcDispatcher>>,
    headers: HeaderMap,
    carrier: Option<Extension<RequestData>>,
    body: Result<String, StringRejection>,
) -> Response {
    if !accepts_content_type(&headers) {
        let content_type = headers
            .get(CONTENT_TYPE)
            .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned());
        return Error::UnsupportedMediaType { content_type }.into_axum();
    }
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_error(&rejection).into_axum(),
    };
    let Some(Extension(mut carrier)) = carrier else {
        return Error::internal("the request reached the JSON-RPC endpoint without the data of step 7").into_axum();
    };
    // ~keep Step 9 removes the headers that describe the compressed body from the request, not from its data.
    if *carrier.headers() != headers {
        *carrier.headers_mut() = headers;
    }

    match dispatcher.handle(&body, &carrier).await {
        JsonRpcReply::Single(answer) => json(&answer),
        JsonRpcReply::Batch(answers) => json(&answers),
        JsonRpcReply::NoContent => StatusCode::NO_CONTENT.into_response(),
    }
}

/// Whether the content type is JSON. A request without one is refused.
fn accepts_content_type(headers: &HeaderMap) -> bool {
    headers.get(CONTENT_TYPE).is_some_and(|value| {
        value.to_str().is_ok_and(|value| {
            let media_type = value.split(';').next().unwrap_or_default();
            media_type.trim().eq_ignore_ascii_case("application/json")
        })
    })
}

fn json(answer: &impl Serialize) -> Response {
    match serde_json::to_vec(answer) {
        Ok(body) => ([(CONTENT_TYPE, "application/json")], body).into_response(),
        Err(error) => Error::internal(error).into_axum(),
    }
}

/// The error of a body that could not be read into a string.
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
    use crate::JsonRpcConfig;
    use crate::server::pipeline::testing::policy;
    use crate::server::route_table::RouteTable;
    use axum::body::Body;
    use axum::extract::FromRequest;
    use axum::http::{HeaderValue, Request};
    use serde_json::{Value, json};

    /// An endpoint without methods, which answers every call with an error object.
    fn dispatcher() -> Arc<JsonRpcDispatcher> {
        let dispatcher =
            JsonRpcDispatcher::from_table(&RouteTable::default(), &JsonRpcConfig::default(), Arc::new(policy()))
                .expect("an empty table is valid");
        Arc::new(dispatcher)
    }

    fn content_type(value: &'static str) -> HeaderMap {
        HeaderMap::from_iter([(CONTENT_TYPE, HeaderValue::from_static(value))])
    }

    async fn send(headers: HeaderMap, body: Result<String, StringRejection>) -> Response {
        let carrier = Some(Extension(RequestData::default()));
        handle_jsonrpc(State(dispatcher()), headers, carrier, body).await
    }

    async fn body_of(response: Response) -> Value {
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    async fn assert_problem(response: Response, status: StatusCode, code: &str) {
        assert_eq!(response.status(), status);
        assert_eq!(
            response.headers()[CONTENT_TYPE],
            spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON
        );
        let problem = body_of(response).await;
        assert_eq!(problem["code"], code);
        assert_eq!(problem["status"], status.as_u16());
    }

    #[tokio::test]
    async fn an_answer_is_a_200_with_json_also_when_it_is_an_error() {
        let call = json!({"jsonrpc": "2.0", "method": "unknown", "id": 1});
        for (body, code) in [
            (call.to_string(), Some(-32601)),
            (json!([call]).to_string(), None),
            ("{".to_string(), Some(-32700)),
            ("[]".to_string(), Some(-32600)),
        ] {
            let response = send(content_type("application/json"), Ok(body)).await;

            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.headers()[CONTENT_TYPE], "application/json");
            let answer = body_of(response).await;
            match code {
                Some(code) => assert_eq!(answer["error"]["code"], code),
                None => assert_eq!(answer[0]["error"]["code"], -32601),
            }
        }
    }

    #[tokio::test]
    async fn notification_returns_204() {
        let notification = json!({"jsonrpc": "2.0", "method": "unknown"});
        for body in [
            notification.to_string(),
            json!([notification, notification]).to_string(),
        ] {
            let response = send(content_type("application/json"), Ok(body)).await;

            assert_eq!(response.status(), StatusCode::NO_CONTENT);
            assert!(!response.headers().contains_key(CONTENT_TYPE));
            let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
            assert!(body.is_empty());
        }
    }

    #[tokio::test]
    async fn another_content_type_is_a_problem() {
        let response = send(content_type("text/plain"), Ok("{}".to_string())).await;

        assert_problem(response, StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type").await;
    }

    #[tokio::test]
    async fn a_missing_content_type_is_a_problem() {
        let response = send(HeaderMap::new(), Ok("{}".to_string())).await;

        assert_problem(response, StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type").await;
    }

    #[test]
    fn json_is_accepted_in_any_case_and_with_parameters() {
        for value in [
            "application/json",
            "application/json; charset=utf-8",
            "Application/JSON",
        ] {
            assert!(accepts_content_type(&content_type(value)), "{value}");
        }
        assert!(!accepts_content_type(&HeaderMap::new()));
        for value in [
            "text/plain",
            "text/plain; note=application/json",
            "application/jsonlines",
        ] {
            assert!(!accepts_content_type(&content_type(value)), "{value}");
        }
    }

    #[tokio::test]
    async fn an_unreadable_body_is_a_problem() {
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
            let response = send(content_type("application/json"), Err(rejection)).await;

            assert_problem(response, status, code).await;
        }
    }

    #[tokio::test]
    async fn a_request_that_skipped_step_7_is_a_problem() {
        let headers = content_type("application/json");

        let response = handle_jsonrpc(State(dispatcher()), headers, None, Ok("{}".to_string())).await;

        assert_problem(response, StatusCode::INTERNAL_SERVER_ERROR, "internal_server_error").await;
    }
}
