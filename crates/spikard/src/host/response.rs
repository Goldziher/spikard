use super::HostFailure;
use crate::{ByteStream, EventStream, HttpResponse, ResponseBody};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use bytes::Bytes;
use spikard_core::HostException;

/// Name that the log gives to the exception type of a response that HTTP does not allow.
const INVALID_RESPONSE: &str = "InvalidResponse";

/// Statuses that a handler may answer with. An informational status does not end a request.
const FINAL_STATUSES: std::ops::RangeInclusive<u16> = 200..=599;

/// The body of a [`HostResponse`]
#[cfg_attr(alef, alef(skip))]
pub enum HostBody {
    /// No body
    Empty,
    /// JSON that the host has serialized
    Json(Bytes),
    /// Bytes
    Bytes(Bytes),
    /// Text, sent as UTF-8
    Text(String),
    /// Byte chunks, sent as they arrive
    Stream(ByteStream),
    /// Server-Sent Events, sent as they arrive
    Events(EventStream),
}

impl HostBody {
    const fn is_empty(&self) -> bool {
        match self {
            Self::Empty => true,
            Self::Json(bytes) | Self::Bytes(bytes) => bytes.is_empty(),
            Self::Text(text) => text.is_empty(),
            Self::Stream(_) | Self::Events(_) => false,
        }
    }
}

/// A response as the host gives it, not checked yet
#[cfg_attr(alef, alef(skip))]
pub struct HostResponse {
    /// The status
    pub status: i64,
    /// The headers. A repeated name is sent several times.
    pub headers: Vec<(String, String)>,
    /// The body
    pub body: HostBody,
}

/// Why the response of a host cannot be sent.
///
/// The message goes to the log. It leaves out the value of a header, which can be a credential.
#[derive(Debug, thiserror::Error)]
enum InvalidResponse {
    #[error("the handler returned the status {0}, which is not between 200 and 599")]
    Status(i64),
    #[error("the handler returned a header with the invalid name {0:?}")]
    HeaderName(String),
    #[error("the handler returned an invalid value for the header `{0}`")]
    HeaderValue(HeaderName),
    #[error("the handler returned more headers than a response can carry")]
    TooManyHeaders,
    #[error("the handler returned a body with the status {0}, which has none")]
    BodyNotAllowed(u16),
}

impl From<InvalidResponse> for HostFailure {
    fn from(error: InvalidResponse) -> Self {
        Self::Exception(HostException {
            type_name: INVALID_RESPONSE.to_string(),
            message: error.to_string(),
        })
    }
}

impl HostResponse {
    /// Check the response and convert it.
    ///
    /// A body without a `content-type` header gets the one of its kind: `application/json`,
    /// `application/octet-stream`, `text/plain; charset=utf-8` or `text/event-stream`. Events are also marked
    /// `no-cache`, unless the host has set `cache-control`.
    ///
    /// # Errors
    ///
    /// Returns [`HostFailure::Exception`] with the type `InvalidResponse` for a status outside 200 to 599, for an
    /// invalid header name or value, for too many headers, and for a body on 204, 205 or 304. The client then
    /// receives a fixed 500 problem and the log has the cause.
    pub fn into_http(self) -> Result<HttpResponse, HostFailure> {
        let status = final_status(self.status).ok_or(InvalidResponse::Status(self.status))?;
        let mut headers = checked_headers(self.headers)?;

        let has_no_content = has_no_content(status);
        if has_no_content && !self.body.is_empty() {
            return Err(InvalidResponse::BodyNotAllowed(status.as_u16()).into());
        }

        let body = match self.body {
            _ if has_no_content => ResponseBody::Empty,
            HostBody::Empty => ResponseBody::Empty,
            HostBody::Json(json) => {
                set_default(&mut headers, CONTENT_TYPE, "application/json");
                ResponseBody::Bytes(json)
            }
            HostBody::Bytes(bytes) => ResponseBody::Bytes(bytes),
            HostBody::Text(text) => ResponseBody::Text(text),
            HostBody::Stream(stream) => ResponseBody::Stream(stream),
            HostBody::Events(events) => {
                set_default(&mut headers, CACHE_CONTROL, "no-cache");
                ResponseBody::Events(events)
            }
        };

        let mut response = HttpResponse::new(status);
        *response.headers_mut() = headers;
        // ~keep After the headers: `with_body` adds a content type only when there is none.
        Ok(response.with_body(body))
    }
}

/// Whether a response with this status never has a body.
pub(super) const fn has_no_content(status: StatusCode) -> bool {
    matches!(status.as_u16(), 204 | 205 | 304)
}

fn final_status(status: i64) -> Option<StatusCode> {
    let status = u16::try_from(status).ok()?;
    if !FINAL_STATUSES.contains(&status) {
        return None;
    }
    StatusCode::from_u16(status).ok()
}

fn checked_headers(headers: Vec<(String, String)>) -> Result<HeaderMap, InvalidResponse> {
    // ~keep Two more than the host sends: `into_http` adds a content type and a cache control, and an insertion
    // into a full map panics.
    const DEFAULTS: usize = 2;

    let mut checked = HeaderMap::new();
    for (name, value) in headers {
        let name = HeaderName::try_from(&name).map_err(|_| InvalidResponse::HeaderName(name))?;
        let value = HeaderValue::try_from(value).map_err(|_| InvalidResponse::HeaderValue(name.clone()))?;
        checked
            .try_append(name, value)
            .map_err(|_| InvalidResponse::TooManyHeaders)?;
    }
    checked
        .try_reserve(DEFAULTS)
        .map_err(|_| InvalidResponse::TooManyHeaders)?;
    Ok(checked)
}

fn set_default(headers: &mut HeaderMap, name: HeaderName, value: &'static str) {
    headers.entry(name).or_insert(HeaderValue::from_static(value));
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::SET_COOKIE;
    use std::num::NonZeroUsize;

    fn response(status: i64, headers: &[(&str, &str)], body: HostBody) -> HostResponse {
        HostResponse {
            status,
            headers: headers
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect(),
            body,
        }
    }

    fn cause(response: HostResponse) -> String {
        match response.into_http() {
            Err(HostFailure::Exception(exception)) => {
                assert_eq!(exception.type_name, INVALID_RESPONSE);
                exception.message
            }
            other => panic!("expected an invalid response, got {other:?}"),
        }
    }

    #[test]
    fn each_body_kind_has_a_default_content_type() {
        let (_chunks, stream) = ByteStream::channel(NonZeroUsize::MIN);
        let (_events, events) = EventStream::channel(NonZeroUsize::MIN);
        for (body, expected) in [
            (HostBody::Json(Bytes::from_static(b"{}")), "application/json"),
            (HostBody::Bytes(Bytes::from_static(b"\xff")), "application/octet-stream"),
            (HostBody::Text("hi".to_string()), "text/plain; charset=utf-8"),
            (HostBody::Stream(stream), "application/octet-stream"),
            (HostBody::Events(events), "text/event-stream"),
        ] {
            let http = response(200, &[], body).into_http().expect("a valid response");
            assert_eq!(http.headers()[CONTENT_TYPE], expected);
        }

        let empty = response(200, &[], HostBody::Empty)
            .into_http()
            .expect("a valid response");
        assert!(empty.headers().is_empty());
        assert!(matches!(empty.body(), ResponseBody::Empty));
    }

    #[test]
    fn a_header_of_the_host_replaces_the_default() {
        let json = HostBody::Json(Bytes::from_static(b"{}"));
        let http = response(200, &[("Content-Type", "application/hal+json")], json)
            .into_http()
            .expect("a valid response");
        let content_types: Vec<_> = http.headers().get_all(CONTENT_TYPE).iter().collect();
        assert_eq!(content_types, ["application/hal+json"]);

        let (_events, events) = EventStream::channel(NonZeroUsize::MIN);
        let http = response(200, &[("cache-control", "no-store")], HostBody::Events(events))
            .into_http()
            .expect("a valid response");
        assert_eq!(http.headers()[CACHE_CONTROL], "no-store");
    }

    #[test]
    fn events_are_not_cached_by_default() {
        let (_sender, events) = EventStream::channel(NonZeroUsize::MIN);
        let http = response(200, &[], HostBody::Events(events))
            .into_http()
            .expect("a valid response");
        assert_eq!(http.headers()[CACHE_CONTROL], "no-cache");
    }

    #[test]
    fn json_is_sent_as_the_host_wrote_it() {
        let json = Bytes::from_static(br#"{ "id" : 123456789012345678901234567890 }"#);
        let http = response(201, &[], HostBody::Json(json.clone()))
            .into_http()
            .expect("a valid response");

        assert_eq!(http.status(), StatusCode::CREATED);
        assert!(matches!(http.body(), ResponseBody::Bytes(bytes) if *bytes == json));
    }

    #[test]
    fn repeated_headers_are_kept() {
        let http = response(200, &[("set-cookie", "a=1"), ("Set-Cookie", "b=2")], HostBody::Empty)
            .into_http()
            .expect("a valid response");

        let cookies: Vec<_> = http.headers().get_all(SET_COOKIE).iter().collect();
        assert_eq!(cookies, ["a=1", "b=2"]);
    }

    #[test]
    fn a_status_that_is_not_final_is_a_failure() {
        for status in [i64::MIN, -200, 0, 99, 100, 199, 600, 1000, 65_736, i64::MAX] {
            assert_eq!(
                cause(response(status, &[], HostBody::Empty)),
                format!("the handler returned the status {status}, which is not between 200 and 599")
            );
        }
        for status in [200, 599] {
            let http = response(status, &[], HostBody::Empty)
                .into_http()
                .expect("a valid response");
            assert_eq!(i64::from(http.status().as_u16()), status);
        }
    }

    #[test]
    fn an_invalid_header_is_a_failure_that_hides_its_value() {
        assert_eq!(
            cause(response(200, &[("bad name", "1")], HostBody::Empty)),
            r#"the handler returned a header with the invalid name "bad name""#
        );
        assert_eq!(
            cause(response(
                200,
                &[("x-token", "secret\r\nx-injected: 1")],
                HostBody::Empty
            )),
            "the handler returned an invalid value for the header `x-token`"
        );
    }

    #[test]
    fn a_status_without_content_refuses_a_body() {
        for status in [204, 205, 304] {
            let (_chunks, stream) = ByteStream::channel(NonZeroUsize::MIN);
            for body in [HostBody::Text("hi".to_string()), HostBody::Stream(stream)] {
                assert_eq!(
                    cause(response(status, &[], body)),
                    format!("the handler returned a body with the status {status}, which has none")
                );
            }
            for body in [HostBody::Empty, HostBody::Text(String::new())] {
                let http = response(status, &[("etag", "\"1\"")], body)
                    .into_http()
                    .expect("a valid response");
                assert!(matches!(http.body(), ResponseBody::Empty));
                assert!(!http.headers().contains_key(CONTENT_TYPE));
                assert_eq!(http.headers()["etag"], "\"1\"");
            }
        }
    }

    #[test]
    fn too_many_headers_are_a_failure() {
        const MORE_THAN_A_MAP_HOLDS: usize = 40_000;
        let headers = (0..MORE_THAN_A_MAP_HOLDS)
            .map(|index| (format!("x-{index}"), String::new()))
            .collect();
        let response = HostResponse {
            status: 200,
            headers,
            body: HostBody::Text("hi".to_string()),
        };

        assert_eq!(
            cause(response),
            "the handler returned more headers than a response can carry"
        );
    }
}
