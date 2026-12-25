//! The response type that handlers return.

mod cookie;
mod stream;

pub use cookie::{InvalidCookie, SameSite, SetCookie};
pub use stream::{ByteSender, ByteStream, ConnectionClosed, EventSender, EventStream, StreamError, TrySendError};

use crate::problem::{CONTENT_TYPE_PROBLEM_JSON, ProblemDetails};
use bytes::Bytes;
use http::header::{CACHE_CONTROL, CONTENT_TYPE, SET_COOKIE};
use http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use serde::Serialize;
use serde_json::Value;

/// The response of a handler: a status, headers and one kind of body
///
/// Each constructor answers 200 with the content type of its body kind.
///
/// ```
/// use http::StatusCode;
/// use serde_json::json;
/// use spikard_core::HttpResponse;
///
/// let response = HttpResponse::json(json!({"id": 1})).with_status(StatusCode::CREATED);
/// assert_eq!(response.status(), StatusCode::CREATED);
/// assert_eq!(response.headers()["content-type"], "application/json");
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub struct HttpResponse {
    status: StatusCode,
    headers: HeaderMap,
    body: ResponseBody,
}

/// The body of an [`HttpResponse`]
#[derive(Debug, Default)]
#[non_exhaustive]
pub enum ResponseBody {
    /// No body
    #[default]
    Empty,
    /// A JSON value
    Json(Value),
    /// Bytes
    Bytes(Bytes),
    /// Text, sent as UTF-8
    Text(String),
    /// Byte chunks, sent as they arrive
    Stream(ByteStream),
    /// Server-Sent Events, sent as they arrive
    Events(EventStream),
}

impl ResponseBody {
    const fn content_type(&self) -> Option<&'static str> {
        match self {
            Self::Empty => None,
            Self::Json(_) => Some("application/json"),
            Self::Bytes(_) | Self::Stream(_) => Some("application/octet-stream"),
            Self::Text(_) => Some("text/plain; charset=utf-8"),
            Self::Events(_) => Some("text/event-stream"),
        }
    }
}

impl HttpResponse {
    /// Create a response without a body.
    #[must_use]
    pub fn new(status: StatusCode) -> Self {
        Self {
            status,
            headers: HeaderMap::new(),
            body: ResponseBody::Empty,
        }
    }

    /// Answer 200 with a JSON value.
    #[must_use]
    pub fn json(value: Value) -> Self {
        Self::new(StatusCode::OK).with_body(ResponseBody::Json(value))
    }

    /// Answer 200 with a serializable value as JSON.
    ///
    /// # Errors
    ///
    /// Returns an error when the value has no JSON form, for example a map whose keys are not strings.
    pub fn json_from<T: Serialize>(value: &T) -> Result<Self, serde_json::Error> {
        serde_json::to_value(value).map(Self::json)
    }

    /// Answer 200 with bytes, as `application/octet-stream`.
    #[must_use]
    pub fn bytes(body: impl Into<Bytes>) -> Self {
        Self::new(StatusCode::OK).with_body(ResponseBody::Bytes(body.into()))
    }

    /// Answer 200 with text, as `text/plain; charset=utf-8`.
    #[must_use]
    pub fn text(body: impl Into<String>) -> Self {
        Self::new(StatusCode::OK).with_body(ResponseBody::Text(body.into()))
    }

    /// Answer 200 with a stream of byte chunks, as `application/octet-stream`.
    #[must_use]
    pub fn stream(body: ByteStream) -> Self {
        Self::new(StatusCode::OK).with_body(ResponseBody::Stream(body))
    }

    /// Answer 200 with a stream of Server-Sent Events, which caches must not store.
    #[must_use]
    pub fn events(body: EventStream) -> Self {
        Self::new(StatusCode::OK)
            .with_body(ResponseBody::Events(body))
            .with_header(CACHE_CONTROL, HeaderValue::from_static("no-cache"))
    }

    /// Set the status.
    #[must_use]
    pub const fn with_status(mut self, status: StatusCode) -> Self {
        self.status = status;
        self
    }

    /// Set a header, replacing every value it has.
    #[must_use]
    pub fn with_header(mut self, name: HeaderName, value: HeaderValue) -> Self {
        self.headers.insert(name, value);
        self
    }

    /// Add a header. Values already present under the name stay.
    #[must_use]
    pub fn with_appended_header(mut self, name: HeaderName, value: HeaderValue) -> Self {
        self.headers.append(name, value);
        self
    }

    /// Add a `set-cookie` header. Cookies already set stay.
    #[must_use]
    pub fn with_cookie(self, cookie: &SetCookie) -> Self {
        match HeaderValue::from_str(&cookie.to_string()) {
            Ok(value) => self.with_appended_header(SET_COOKIE, value),
            Err(error) => {
                // `SetCookie` accepts only characters that a header value can carry.
                tracing::error!(%error, "a cookie is not a valid header value");
                self
            }
        }
    }

    /// Replace the body. A response without a content type gets the one of the body kind.
    #[must_use]
    pub fn with_body(mut self, body: ResponseBody) -> Self {
        if let Some(content_type) = body.content_type() {
            self.headers
                .entry(CONTENT_TYPE)
                .or_insert(HeaderValue::from_static(content_type));
        }
        self.body = body;
        self
    }

    /// The status
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        self.status
    }

    /// Mutable access to the status
    pub const fn status_mut(&mut self) -> &mut StatusCode {
        &mut self.status
    }

    /// The headers
    #[must_use]
    pub const fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    /// Mutable access to the headers
    pub const fn headers_mut(&mut self) -> &mut HeaderMap {
        &mut self.headers
    }

    /// The body
    #[must_use]
    pub const fn body(&self) -> &ResponseBody {
        &self.body
    }

    /// Split the response into its status, headers and body.
    #[must_use]
    pub fn into_parts(self) -> (StatusCode, HeaderMap, ResponseBody) {
        (self.status, self.headers, self.body)
    }
}

/// A plain value is a 200 JSON response.
impl From<Value> for HttpResponse {
    fn from(value: Value) -> Self {
        Self::json(value)
    }
}

/// A response of the `http` crate keeps its status, headers and bytes.
impl From<http::Response<Bytes>> for HttpResponse {
    fn from(response: http::Response<Bytes>) -> Self {
        let (parts, body) = response.into_parts();
        Self {
            status: parts.status,
            headers: parts.headers,
            body: ResponseBody::Bytes(body),
        }
    }
}

/// A problem is an `application/problem+json` response with the status of the problem.
impl From<ProblemDetails> for HttpResponse {
    fn from(problem: ProblemDetails) -> Self {
        let status = problem.status_code();
        let body = serde_json::to_value(&problem).unwrap_or_else(|error| {
            // Every member of a problem is a string, a number or a JSON value.
            tracing::error!(%error, "a problem document cannot be serialized");
            Value::Null
        });
        Self::json(body)
            .with_status(status)
            .with_header(CONTENT_TYPE, HeaderValue::from_static(CONTENT_TYPE_PROBLEM_JSON))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problem_code::ProblemCode;
    use serde_json::json;
    use std::collections::HashMap;
    use std::num::NonZeroUsize;

    fn content_type(response: &HttpResponse) -> &str {
        response.headers()[CONTENT_TYPE].to_str().unwrap()
    }

    #[test]
    fn each_constructor_sets_the_status_and_the_content_type() {
        let (_bytes, stream) = ByteStream::channel(NonZeroUsize::MIN);
        let (_events, events) = EventStream::channel(NonZeroUsize::MIN);

        for (response, expected) in [
            (HttpResponse::json(json!(1)), "application/json"),
            (HttpResponse::bytes(vec![1, 2]), "application/octet-stream"),
            (HttpResponse::text("hi"), "text/plain; charset=utf-8"),
            (HttpResponse::stream(stream), "application/octet-stream"),
            (HttpResponse::events(events), "text/event-stream"),
        ] {
            assert_eq!(response.status(), StatusCode::OK, "{expected}");
            assert_eq!(content_type(&response), expected);
        }

        let empty = HttpResponse::new(StatusCode::NO_CONTENT);
        assert_eq!(empty.status(), StatusCode::NO_CONTENT);
        assert!(empty.headers().is_empty());
        assert!(matches!(empty.body(), ResponseBody::Empty));
    }

    #[test]
    fn an_event_stream_is_not_cached() {
        let (_sender, events) = EventStream::channel(NonZeroUsize::MIN);
        assert_eq!(HttpResponse::events(events).headers()[CACHE_CONTROL], "no-cache");
    }

    #[test]
    fn json_from_reports_a_value_without_a_json_form() {
        let response = HttpResponse::json_from(&HashMap::from([("a", 1)])).unwrap();
        assert!(matches!(response.body(), ResponseBody::Json(value) if *value == json!({"a": 1})));

        assert!(HttpResponse::json_from(&HashMap::from([([1, 2], 3)])).is_err());
    }

    #[test]
    fn headers_are_replaced_or_appended() {
        let vary = HeaderName::from_static("vary");
        let response = HttpResponse::text("hi")
            .with_status(StatusCode::ACCEPTED)
            .with_header(CONTENT_TYPE, HeaderValue::from_static("text/html"))
            .with_appended_header(vary.clone(), HeaderValue::from_static("accept"))
            .with_appended_header(vary.clone(), HeaderValue::from_static("origin"));

        let (status, headers, body) = response.into_parts();
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(headers[CONTENT_TYPE], "text/html");
        assert_eq!(headers.get_all(vary).iter().collect::<Vec<_>>(), ["accept", "origin"]);
        assert!(matches!(body, ResponseBody::Text(text) if text == "hi"));
    }

    #[test]
    fn a_new_body_keeps_a_content_type_that_is_set() {
        let csv = HttpResponse::new(StatusCode::OK)
            .with_header(CONTENT_TYPE, HeaderValue::from_static("text/csv"))
            .with_body(ResponseBody::Text("a,b".to_string()));
        assert_eq!(content_type(&csv), "text/csv");
    }

    #[test]
    fn every_cookie_gets_its_own_header() {
        let response = HttpResponse::new(StatusCode::OK)
            .with_cookie(&SetCookie::new("a", "1").unwrap())
            .with_cookie(&SetCookie::new("b", "2").unwrap());

        let cookies: Vec<_> = response.headers().get_all(SET_COOKIE).iter().collect();
        assert_eq!(cookies, ["a=1", "b=2"]);
    }

    #[test]
    fn a_plain_value_is_a_json_response() {
        let response = HttpResponse::from(json!([1]));
        assert_eq!(response.status(), StatusCode::OK);
        assert!(matches!(response.body(), ResponseBody::Json(value) if *value == json!([1])));
    }

    #[test]
    fn a_response_of_the_http_crate_keeps_its_parts() {
        let response = http::Response::builder()
            .status(StatusCode::CREATED)
            .header(CONTENT_TYPE, "application/json")
            .body(Bytes::from_static(b"{}"))
            .expect("valid response");
        let response = HttpResponse::from(response);
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(content_type(&response), "application/json");
        assert!(matches!(response.body(), ResponseBody::Bytes(body) if body.as_ref() == b"{}"));
    }

    #[test]
    fn a_problem_keeps_its_status_and_media_type() {
        let response = HttpResponse::from(ProblemDetails::not_found("no such item"));

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(content_type(&response), CONTENT_TYPE_PROBLEM_JSON);
        let ResponseBody::Json(body) = response.body() else {
            panic!("a problem has a JSON body");
        };
        assert_eq!(body["code"], ProblemCode::NotFound.as_str());
        assert_eq!(body["detail"], "no such item");
    }
}
