//! HTTP Response types
//!
//! Response types for returning custom responses with status codes, headers, and content

use crate::error::Error;
use axum::body::Body;
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{Extensions, StatusCode};
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response as AxumResponse};
use futures::TryStreamExt;
use serde::{Deserialize, Serialize};
use spikard_core::{EventStream, HttpResponse, ResponseBody, SseEvent, StreamError};
use std::collections::HashMap;
use std::fmt::Write as _;

/// HTTP Response with custom status code, headers, and content
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    /// Response body content
    pub content: Option<serde_json::Value>,
    /// HTTP status code (defaults to 200)
    pub status_code: u16,
    /// Response headers
    pub headers: HashMap<String, String>,
}

impl Response {
    /// Create a new Response with default status 200
    #[must_use]
    pub fn new(content: Option<serde_json::Value>) -> Self {
        Self {
            content,
            status_code: 200,
            headers: HashMap::new(),
        }
    }

    /// Create a response with a specific status code
    #[must_use]
    pub fn with_status(content: Option<serde_json::Value>, status_code: u16) -> Self {
        Self {
            content,
            status_code,
            headers: HashMap::new(),
        }
    }

    /// Set a header
    pub fn set_header(&mut self, key: String, value: String) {
        self.headers.insert(key, value);
    }

    /// Set a cookie in the response
    ///
    /// A semicolon, a control character or a character that is not ASCII is percent-encoded in every part, and so are
    /// `=`, `,`, `"` and a space in the name. A cookie that is already in the response is replaced.
    #[allow(
        clippy::too_many_arguments,
        reason = "public signature: one argument for each attribute of a cookie"
    )]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "public signature: the cookie takes owned strings"
    )]
    pub fn set_cookie(
        &mut self,
        key: String,
        value: String,
        secure: bool,
        http_only: bool,
        max_age: Option<i64>,
        domain: Option<String>,
        path: Option<String>,
        same_site: Option<String>,
    ) {
        let mut cookie_value = format!(
            "{}={}",
            encode_cookie_part(&key, b"=, \""),
            encode_cookie_part(&value, b"")
        );

        if let Some(age) = max_age {
            let _ = write!(cookie_value, "; Max-Age={age}");
        }
        if let Some(d) = domain {
            let _ = write!(cookie_value, "; Domain={}", encode_cookie_part(&d, b""));
        }
        if let Some(p) = path {
            let _ = write!(cookie_value, "; Path={}", encode_cookie_part(&p, b""));
        }
        if secure {
            cookie_value.push_str("; Secure");
        }
        if http_only {
            cookie_value.push_str("; HttpOnly");
        }
        if let Some(ss) = same_site {
            let _ = write!(cookie_value, "; SameSite={}", encode_cookie_part(&ss, b""));
        }

        self.headers.retain(|name, _| !name.eq_ignore_ascii_case("set-cookie"));
        self.headers.insert("set-cookie".to_string(), cookie_value);
    }
}

/// Percent-encode the characters that a part of a `set-cookie` header cannot contain, and the bytes in `also`.
///
/// `%` stays as it is, because the caller can have encoded the part. ~keep
fn encode_cookie_part(part: &str, also: &[u8]) -> String {
    let mut encoded = String::with_capacity(part.len());
    for byte in part.bytes() {
        if byte == b';' || !(b' '..=b'~').contains(&byte) || also.contains(&byte) {
            let _ = write!(encoded, "%{byte:02X}");
        } else {
            encoded.push(char::from(byte));
        }
    }
    encoded
}

impl Default for Response {
    // ~keep Spelled out as a struct literal rather than delegating to `Self::new(None)` so the
    // codegen can read the concrete per-field defaults. A delegating body is opaque to it, and
    // every binding would then emit its own target-language zero underneath a doc comment
    // quoting this Rust default -- `status_code` would document 200 and generate 0.
    fn default() -> Self {
        Self {
            content: None,
            status_code: 200,
            headers: HashMap::new(),
        }
    }
}

/// Render the response of a handler.
///
/// A stream is sent as it arrives. Its error is logged and closes the connection, because the status is already
/// sent. A status that has no content (1xx, 204, 205 and 304) drops the body, which tells the producer of a stream
/// that nobody reads it.
pub(crate) fn into_axum(response: HttpResponse) -> AxumResponse {
    let (status, mut headers, body) = response.into_parts();
    let mut extensions = Extensions::new();

    let body = if has_content(status) {
        match body {
            ResponseBody::Empty => Body::empty(),
            ResponseBody::Json(value) => match serde_json::to_vec(&value) {
                Ok(json) => Body::from(json),
                Err(error) => return Error::internal(error).into_axum(),
            },
            ResponseBody::Bytes(bytes) => Body::from(bytes),
            ResponseBody::Text(text) => Body::from(text),
            ResponseBody::Stream(stream) => Body::from_stream(stream.into_boxed().inspect_err(log_stream_error)),
            ResponseBody::Events(events) => event_stream_body(events, &mut extensions),
            _ => return Error::internal("the server cannot send this kind of response body").into_axum(),
        }
    } else {
        // ~keep A 304 describes the content that the client already has, so its headers stay.
        if status != StatusCode::NOT_MODIFIED {
            headers.remove(CONTENT_TYPE);
            headers.remove(CONTENT_LENGTH);
        }
        Body::empty()
    };

    let mut response = AxumResponse::new(body);
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    *response.extensions_mut() = extensions;
    response
}

fn has_content(status: StatusCode) -> bool {
    !status.is_informational()
        && !matches!(
            status,
            StatusCode::NO_CONTENT | StatusCode::RESET_CONTENT | StatusCode::NOT_MODIFIED
        )
}

fn log_stream_error(error: &StreamError) {
    tracing::error!(
        error = error.message(),
        source = std::error::Error::source(error).map(tracing::field::display),
        "a response stream failed after the status was sent"
    );
}

/// The body of an event stream. Its [`IdleLimit`](crate::server::idle::IdleLimit) goes to `extensions`.
#[cfg_attr(
    target_arch = "wasm32",
    allow(unused_variables, reason = "the wasm build has no server that limits the silence")
)]
fn event_stream_body(events: EventStream, extensions: &mut Extensions) -> Body {
    let events = events.into_boxed();
    // ~keep The keep-alive comments are added below, so they do not count as activity.
    #[cfg(not(target_arch = "wasm32"))]
    let events = {
        let limit = crate::server::idle::IdleLimit::default();
        extensions.insert(limit.clone());
        crate::server::idle::end_when_silent(events, limit)
    };
    let events = events
        .inspect_err(log_stream_error)
        .map_ok(|event| sse_event_into_axum(&event));
    let events = Sse::new(events);
    // ~keep The timer of the keep-alive comments needs the `tokio` feature of axum, which the wasm build lacks.
    #[cfg(not(target_arch = "wasm32"))]
    let events = events.keep_alive(axum::response::sse::KeepAlive::default());
    events.into_response().into_body()
}

/// Render one event of an event stream.
///
/// `Event` panics on a line break in the type or the ID. `SseEvent` cannot hold one.
pub(crate) fn sse_event_into_axum(event: &SseEvent) -> Event {
    let mut rendered = Event::default().data(event.data().to_string());
    if let Some(event_type) = event.event_type() {
        rendered = rendered.event(event_type);
    }
    if let Some(id) = event.id() {
        rendered = rendered.id(id);
    }
    if let Some(retry) = event.retry() {
        rendered = rendered.retry(retry);
    }
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Bytes;
    use axum::http::HeaderValue;
    use axum::http::header::{ETAG, SET_COOKIE};
    use futures::StreamExt;
    use http_body_util::BodyExt;
    use serde_json::json;
    use spikard_core::{ByteStream, SetCookie};
    use std::num::NonZeroUsize;
    use std::time::Duration;

    async fn body_text(response: AxumResponse) -> String {
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn each_body_kind_is_sent_with_its_content_type() {
        let (chunks, stream) = ByteStream::channel(NonZeroUsize::MIN.saturating_add(1));
        chunks.try_send(Bytes::from_static(b"one,")).unwrap();
        chunks.try_send(Bytes::from_static(b"two")).unwrap();
        drop(chunks);
        let (events, event_stream) = EventStream::channel(NonZeroUsize::MIN);
        events.try_send(SseEvent::new(json!({"count": 1}))).unwrap();
        drop(events);

        for (response, content_type, body) in [
            (
                HttpResponse::json(json!({"id": 1})),
                Some("application/json"),
                "{\"id\":1}",
            ),
            (HttpResponse::json(json!("a")), Some("application/json"), "\"a\""),
            (
                HttpResponse::bytes(&b"raw"[..]),
                Some("application/octet-stream"),
                "raw",
            ),
            (HttpResponse::text("hi"), Some("text/plain; charset=utf-8"), "hi"),
            (
                HttpResponse::stream(stream),
                Some("application/octet-stream"),
                "one,two",
            ),
            (
                HttpResponse::events(event_stream),
                Some("text/event-stream"),
                "data: {\"count\":1}\n\n",
            ),
            (HttpResponse::new(StatusCode::OK), None, ""),
        ] {
            let response = into_axum(response.with_status(StatusCode::ACCEPTED));

            assert_eq!(response.status(), StatusCode::ACCEPTED, "{body}");
            let sent = response
                .headers()
                .get(CONTENT_TYPE)
                .map(|value| value.to_str().unwrap());
            assert_eq!(sent, content_type, "{body}");
            assert_eq!(body_text(response).await, body);
        }
    }

    #[tokio::test]
    async fn every_field_of_an_event_is_sent() {
        let (events, stream) = EventStream::channel(NonZeroUsize::MIN);
        let event = SseEvent::with_type("update", json!({"text": "a\nb"}))
            .unwrap()
            .with_id("event-1")
            .unwrap()
            .with_retry(Duration::from_secs(3));
        events.try_send(event).unwrap();
        drop(events);

        let response = into_axum(HttpResponse::events(stream));

        assert_eq!(response.headers()["cache-control"], "no-cache");
        assert_eq!(
            body_text(response).await,
            "data: {\"text\":\"a\\nb\"}\nevent: update\nid: event-1\nretry: 3000\n\n"
        );
    }

    #[tokio::test]
    async fn a_chunk_is_sent_before_the_producer_finishes() {
        let (chunks, stream) = ByteStream::channel(NonZeroUsize::MIN);
        let mut body = into_axum(HttpResponse::stream(stream)).into_body().into_data_stream();

        chunks.send(Bytes::from_static(b"first")).await.unwrap();
        assert_eq!(body.next().await.unwrap().unwrap(), "first");

        chunks.send(Bytes::from_static(b"second")).await.unwrap();
        drop(chunks);
        assert_eq!(body.next().await.unwrap().unwrap(), "second");
        assert!(body.next().await.is_none());
    }

    #[tokio::test]
    async fn a_stream_error_ends_the_body_with_an_error() {
        let (chunks, stream) = ByteStream::channel(NonZeroUsize::MIN);
        chunks.try_send(Bytes::from_static(b"first")).unwrap();
        chunks.fail(StreamError::new("disk full"));

        let mut body = into_axum(HttpResponse::stream(stream)).into_body().into_data_stream();

        assert_eq!(body.next().await.unwrap().unwrap(), "first");
        let error = body.next().await.unwrap().unwrap_err();
        assert_eq!(error.to_string(), "the response stream failed: disk full");
        assert!(body.next().await.is_none());
    }

    #[test]
    fn repeated_headers_are_sent_as_separate_lines() {
        let response = HttpResponse::text("hi")
            .with_cookie(&SetCookie::new("a", "1").unwrap())
            .with_cookie(&SetCookie::new("b", "2").unwrap());

        let response = into_axum(response);

        let cookies: Vec<_> = response.headers().get_all(SET_COOKIE).iter().collect();
        assert_eq!(cookies, ["a=1", "b=2"]);
    }

    #[tokio::test]
    async fn a_status_without_content_drops_the_body() {
        for status in [StatusCode::NO_CONTENT, StatusCode::RESET_CONTENT] {
            let response = HttpResponse::json(json!({"id": 1}))
                .with_header(CONTENT_LENGTH, HeaderValue::from_static("8"))
                .with_status(status);
            let response = into_axum(response);

            assert_eq!(response.status(), status);
            assert!(response.headers().is_empty(), "{:?}", response.headers());
            assert_eq!(body_text(response).await, "");
        }
    }

    #[tokio::test]
    async fn a_not_modified_response_keeps_its_headers() {
        let response = HttpResponse::text("cached")
            .with_header(ETAG, HeaderValue::from_static("\"v1\""))
            .with_status(StatusCode::NOT_MODIFIED);
        let response = into_axum(response);

        assert_eq!(response.headers()[ETAG], "\"v1\"");
        assert_eq!(response.headers()[CONTENT_TYPE], "text/plain; charset=utf-8");
        assert_eq!(body_text(response).await, "");
    }

    #[tokio::test]
    async fn a_dropped_stream_tells_its_producer() {
        let (chunks, stream) = ByteStream::channel(NonZeroUsize::MIN);

        let _response = into_axum(HttpResponse::stream(stream).with_status(StatusCode::NO_CONTENT));

        chunks.closed().await;
        assert!(chunks.send(Bytes::from_static(b"late")).await.is_err());
    }

    #[test]
    fn response_new_creates_default_status() {
        let response = Response::new(None);
        assert_eq!(response.status_code, 200);
        assert!(response.headers.is_empty());
        assert!(response.content.is_none());
    }

    #[test]
    fn response_new_with_content() {
        let content = json!({"key": "value"});
        let response = Response::new(Some(content.clone()));
        assert_eq!(response.status_code, 200);
        assert_eq!(response.content, Some(content));
    }

    #[test]
    fn response_with_status() {
        let response = Response::with_status(None, 404);
        assert_eq!(response.status_code, 404);
        assert!(response.headers.is_empty());
    }

    #[test]
    fn response_with_status_and_content() {
        let content = json!({"error": "not found"});
        let response = Response::with_status(Some(content.clone()), 404);
        assert_eq!(response.status_code, 404);
        assert_eq!(response.content, Some(content));
    }

    #[test]
    fn response_set_header() {
        let mut response = Response::new(None);
        response.set_header("X-Custom".to_string(), "custom-value".to_string());
        assert_eq!(response.headers.get("X-Custom"), Some(&"custom-value".to_string()));
    }

    #[test]
    fn response_set_multiple_headers() {
        let mut response = Response::new(None);
        response.set_header("Content-Type".to_string(), "application/json".to_string());
        response.set_header("X-Custom".to_string(), "custom-value".to_string());
        assert_eq!(response.headers.len(), 2);
        assert_eq!(
            response.headers.get("Content-Type"),
            Some(&"application/json".to_string())
        );
        assert_eq!(response.headers.get("X-Custom"), Some(&"custom-value".to_string()));
    }

    #[test]
    fn response_set_header_overwrites() {
        let mut response = Response::new(None);
        response.set_header("X-Custom".to_string(), "value1".to_string());
        response.set_header("X-Custom".to_string(), "value2".to_string());
        assert_eq!(response.headers.get("X-Custom"), Some(&"value2".to_string()));
    }

    #[test]
    fn response_set_cookie_minimal() {
        let mut response = Response::new(None);
        response.set_cookie(
            "session_id".to_string(),
            "abc123".to_string(),
            false,
            false,
            None,
            None,
            None,
            None,
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert_eq!(cookie, "session_id=abc123");
    }

    #[test]
    fn response_set_cookie_with_max_age() {
        let mut response = Response::new(None);
        response.set_cookie(
            "session".to_string(),
            "token".to_string(),
            false,
            false,
            Some(3600),
            None,
            None,
            None,
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert!(cookie.contains("session=token"));
        assert!(cookie.contains("Max-Age=3600"));
    }

    #[test]
    fn response_set_cookie_with_domain() {
        let mut response = Response::new(None);
        response.set_cookie(
            "session".to_string(),
            "token".to_string(),
            false,
            false,
            None,
            Some("example.com".to_string()),
            None,
            None,
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert!(cookie.contains("Domain=example.com"));
    }

    #[test]
    fn response_set_cookie_with_path() {
        let mut response = Response::new(None);
        response.set_cookie(
            "session".to_string(),
            "token".to_string(),
            false,
            false,
            None,
            None,
            Some("/app".to_string()),
            None,
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert!(cookie.contains("Path=/app"));
    }

    #[test]
    fn response_set_cookie_secure() {
        let mut response = Response::new(None);
        response.set_cookie(
            "session".to_string(),
            "token".to_string(),
            true,
            false,
            None,
            None,
            None,
            None,
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert!(cookie.contains("Secure"));
    }

    #[test]
    fn response_set_cookie_http_only() {
        let mut response = Response::new(None);
        response.set_cookie(
            "session".to_string(),
            "token".to_string(),
            false,
            true,
            None,
            None,
            None,
            None,
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert!(cookie.contains("HttpOnly"));
    }

    #[test]
    fn response_set_cookie_same_site() {
        let mut response = Response::new(None);
        response.set_cookie(
            "session".to_string(),
            "token".to_string(),
            false,
            false,
            None,
            None,
            None,
            Some("Strict".to_string()),
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert!(cookie.contains("SameSite=Strict"));
    }

    #[test]
    fn response_set_cookie_all_attributes() {
        let mut response = Response::new(None);
        response.set_cookie(
            "session".to_string(),
            "token123".to_string(),
            true,
            true,
            Some(3600),
            Some("example.com".to_string()),
            Some("/app".to_string()),
            Some("Lax".to_string()),
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert!(cookie.contains("session=token123"));
        assert!(cookie.contains("Max-Age=3600"));
        assert!(cookie.contains("Domain=example.com"));
        assert!(cookie.contains("Path=/app"));
        assert!(cookie.contains("Secure"));
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.contains("SameSite=Lax"));
    }

    #[test]
    fn response_set_cookie_overwrites_previous() {
        let mut response = Response::new(None);
        response.set_cookie(
            "session".to_string(),
            "old_token".to_string(),
            false,
            false,
            None,
            None,
            None,
            None,
        );
        response.set_cookie(
            "session".to_string(),
            "new_token".to_string(),
            false,
            false,
            None,
            None,
            None,
            None,
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert!(cookie.contains("new_token"));
        assert!(!cookie.contains("old_token"));
    }

    #[test]
    fn response_default() {
        let response = Response::default();
        assert_eq!(response.status_code, 200);
        assert!(response.headers.is_empty());
        assert!(response.content.is_none());
    }

    #[test]
    fn response_cookie_with_special_chars_in_value() {
        let mut response = Response::new(None);
        response.set_cookie(
            "name".to_string(),
            "value%3D123".to_string(),
            false,
            false,
            None,
            None,
            None,
            None,
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert_eq!(cookie, "name=value%3D123");
    }

    #[test]
    fn response_encodes_the_characters_a_cookie_part_cannot_contain() {
        let mut response = Response::new(None);
        response.set_cookie(
            "na=me; Path=/".to_string(),
            "a b=c; Domain=example.org\r\n\u{e9}".to_string(),
            true,
            false,
            None,
            Some("example.com; HttpOnly".to_string()),
            Some("/app; Max-Age=1".to_string()),
            Some("Lax; Partitioned".to_string()),
        );
        assert_eq!(
            response.headers.get("set-cookie").unwrap(),
            "na%3Dme%3B%20Path%3D/=a b=c%3B Domain=example.org%0D%0A%C3%A9; Domain=example.com%3B HttpOnly; \
             Path=/app%3B Max-Age=1; Secure; SameSite=Lax%3B Partitioned"
        );
    }

    #[test]
    fn response_same_site_variants() {
        for same_site in &["Strict", "Lax", "None"] {
            let mut response = Response::new(None);
            response.set_cookie(
                "test".to_string(),
                "value".to_string(),
                false,
                false,
                None,
                None,
                None,
                Some(same_site.to_string()),
            );
            let cookie = response.headers.get("set-cookie").unwrap();
            assert!(cookie.contains(&format!("SameSite={same_site}")));
        }
    }

    #[test]
    fn response_zero_max_age() {
        let mut response = Response::new(None);
        response.set_cookie(
            "session".to_string(),
            "token".to_string(),
            false,
            false,
            Some(0),
            None,
            None,
            None,
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert!(cookie.contains("Max-Age=0"));
    }

    #[test]
    fn response_negative_max_age() {
        let mut response = Response::new(None);
        response.set_cookie(
            "session".to_string(),
            "token".to_string(),
            false,
            false,
            Some(-1),
            None,
            None,
            None,
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert!(cookie.contains("Max-Age=-1"));
    }

    #[test]
    fn response_various_status_codes() {
        let status_codes = vec![
            (200, "OK"),
            (201, "Created"),
            (204, "No Content"),
            (301, "Moved Permanently"),
            (302, "Found"),
            (304, "Not Modified"),
            (400, "Bad Request"),
            (401, "Unauthorized"),
            (403, "Forbidden"),
            (404, "Not Found"),
            (500, "Internal Server Error"),
            (502, "Bad Gateway"),
            (503, "Service Unavailable"),
        ];

        for (code, _name) in status_codes {
            let response = Response::with_status(None, code);
            assert_eq!(response.status_code, code);
            assert!(response.headers.is_empty());
        }
    }

    #[test]
    fn response_with_large_json_body() {
        let mut items = vec![];
        for i in 0..1000 {
            items.push(json!({"id": i, "name": format!("item_{}", i)}));
        }
        let large_array = serde_json::Value::Array(items);
        let response = Response::new(Some(large_array.clone()));
        assert_eq!(response.status_code, 200);
        assert_eq!(response.content, Some(large_array));
    }

    #[test]
    fn response_with_deeply_nested_json() {
        let nested = json!({
            "level1": {
                "level2": {
                    "level3": {
                        "level4": {
                            "level5": {
                                "data": "deeply nested value"
                            }
                        }
                    }
                }
            }
        });
        let response = Response::new(Some(nested.clone()));
        assert_eq!(response.content, Some(nested));
    }

    #[test]
    fn response_with_empty_json_object() {
        let empty_obj = json!({});
        let response = Response::new(Some(empty_obj.clone()));
        assert_eq!(response.content, Some(empty_obj));
        assert_ne!(response.content, None);
    }

    #[test]
    fn response_with_empty_json_array() {
        let empty_array = json!([]);
        let response = Response::new(Some(empty_array.clone()));
        assert_eq!(response.content, Some(empty_array));
        assert_ne!(response.content, None);
    }

    #[test]
    fn response_with_null_vs_none() {
        let null_value = json!(null);
        let response_with_null = Response::new(Some(null_value.clone()));
        let response_with_none = Response::new(None);

        assert_eq!(response_with_null.content, Some(null_value));
        assert_eq!(response_with_none.content, None);
        assert_ne!(response_with_null.content, response_with_none.content);
    }

    #[test]
    fn response_with_json_primitives() {
        let test_cases = vec![
            json!(true),
            json!(false),
            json!(0),
            json!(-1),
            json!(42),
            json!(2.5),
            json!("string"),
            json!(""),
        ];

        for test_value in test_cases {
            let response = Response::new(Some(test_value.clone()));
            assert_eq!(response.content, Some(test_value));
        }
    }

    #[test]
    fn response_header_case_sensitivity() {
        let mut response = Response::new(None);
        response.set_header("Content-Type".to_string(), "application/json".to_string());
        response.set_header("content-type".to_string(), "text/plain".to_string());

        assert_eq!(response.headers.len(), 2);
        assert_eq!(
            response.headers.get("Content-Type"),
            Some(&"application/json".to_string())
        );
        assert_eq!(response.headers.get("content-type"), Some(&"text/plain".to_string()));
    }

    #[test]
    fn response_header_with_empty_value() {
        let mut response = Response::new(None);
        response.set_header("X-Empty".to_string(), String::new());
        assert_eq!(response.headers.get("X-Empty"), Some(&String::new()));
    }

    #[test]
    fn response_header_with_special_chars() {
        let mut response = Response::new(None);
        response.set_header("X-Special".to_string(), "value; charset=utf-8".to_string());
        assert_eq!(
            response.headers.get("X-Special"),
            Some(&"value; charset=utf-8".to_string())
        );
    }

    #[test]
    fn response_multiple_different_cookies() {
        let mut response = Response::new(None);
        response.set_cookie(
            "session".to_string(),
            "abc123".to_string(),
            false,
            false,
            None,
            None,
            None,
            None,
        );
        let cookie_count = response.headers.iter().filter(|(k, _)| *k == "set-cookie").count();
        assert_eq!(cookie_count, 1);
    }

    #[test]
    fn response_cookie_empty_value() {
        let mut response = Response::new(None);
        response.set_cookie("empty".to_string(), String::new(), false, false, None, None, None, None);
        let cookie = response.headers.get("set-cookie").unwrap();
        assert_eq!(cookie, "empty=");
    }

    #[test]
    fn response_cookie_with_equals_in_value() {
        let mut response = Response::new(None);
        response.set_cookie(
            "data".to_string(),
            "key=value&other=123".to_string(),
            false,
            false,
            None,
            None,
            None,
            None,
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert!(cookie.contains("key=value&other=123"));
    }

    #[test]
    fn response_cookie_attribute_order() {
        let mut response = Response::new(None);
        response.set_cookie(
            "test".to_string(),
            "value".to_string(),
            true,
            true,
            Some(3600),
            Some("example.com".to_string()),
            Some("/".to_string()),
            Some("Strict".to_string()),
        );
        let cookie = response.headers.get("set-cookie").unwrap();

        let parts: Vec<&str> = cookie.split("; ").collect();
        assert_eq!(parts.len(), 7);
        assert!(parts[0].starts_with("test="));
        assert!(parts[1].starts_with("Max-Age="));
        assert!(parts[2].starts_with("Domain="));
        assert!(parts[3].starts_with("Path="));
        assert_eq!(parts[4], "Secure");
        assert_eq!(parts[5], "HttpOnly");
        assert!(parts[6].starts_with("SameSite="));
    }

    #[test]
    fn response_cookie_with_very_long_value() {
        let mut response = Response::new(None);
        let long_value = "x".repeat(4096);
        response.set_cookie(
            "long".to_string(),
            long_value.clone(),
            false,
            false,
            None,
            None,
            None,
            None,
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert!(cookie.contains(&format!("long={long_value}")));
    }

    #[test]
    fn response_cookie_max_age_large_value() {
        let mut response = Response::new(None);
        let max_age_value = 86400 * 365;
        response.set_cookie(
            "session".to_string(),
            "token".to_string(),
            false,
            false,
            Some(max_age_value),
            None,
            None,
            None,
        );
        let cookie = response.headers.get("set-cookie").unwrap();
        assert!(cookie.contains(&format!("Max-Age={max_age_value}")));
    }

    #[test]
    fn response_status_code_informational() {
        let response = Response::with_status(None, 100);
        assert_eq!(response.status_code, 100);
    }

    #[test]
    fn response_status_code_redirect_with_location() {
        let mut response = Response::with_status(None, 301);
        response.set_header("Location".to_string(), "https://example.com/new".to_string());
        assert_eq!(response.status_code, 301);
        assert_eq!(
            response.headers.get("Location"),
            Some(&"https://example.com/new".to_string())
        );
    }

    #[test]
    fn response_with_error_status_and_content() {
        let error_content = json!({
            "error": "Unauthorized",
            "code": 401,
            "message": "Invalid credentials"
        });
        let response = Response::with_status(Some(error_content.clone()), 401);
        assert_eq!(response.status_code, 401);
        assert_eq!(response.content, Some(error_content));
    }

    #[test]
    fn response_clone_preserves_state() {
        let mut original = Response::with_status(Some(json!({"key": "value"})), 202);
        original.set_header("X-Custom".to_string(), "header-value".to_string());
        original.set_cookie(
            "session".to_string(),
            "token".to_string(),
            true,
            false,
            Some(3600),
            None,
            None,
            None,
        );

        let cloned = original.clone();

        assert_eq!(cloned.status_code, 202);
        assert_eq!(cloned.content, original.content);
        assert_eq!(cloned.headers, original.headers);
    }

    #[test]
    fn response_with_numeric_status_boundaries() {
        let boundary_codes = vec![1, 99, 100, 199, 200, 299, 300, 399, 400, 499, 500, 599, 600, 999, 65535];
        for code in boundary_codes {
            let response = Response::with_status(None, code);
            assert_eq!(response.status_code, code);
        }
    }

    #[test]
    fn response_header_unicode_value() {
        let mut response = Response::new(None);
        response.set_header("X-Unicode".to_string(), "こんにちは".to_string());
        assert_eq!(response.headers.get("X-Unicode"), Some(&"こんにちは".to_string()));
    }

    #[test]
    fn response_debug_trait() {
        let response = Response::with_status(Some(json!({"test": "data"})), 200);
        let debug_str = format!("{response:?}");
        assert!(debug_str.contains("Response"));
        assert!(debug_str.contains("200"));
    }
}
