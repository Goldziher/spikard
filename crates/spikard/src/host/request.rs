use super::lock;
use crate::{BodyError, RequestData};
use bytes::Bytes;
use std::sync::{Arc, Mutex};

/// A request that the server and the host share
///
/// Clones share one request: a hook may change it and the handler reads it. [`take`](Self::take) ends the shared
/// use, so a host that keeps the object after its call gets `None` instead of a race.
#[derive(Clone)]
#[cfg_attr(alef, alef(skip))]
pub struct HostRequest(Arc<Mutex<Option<RequestData>>>);

impl HostRequest {
    /// Share a request.
    #[must_use]
    pub fn new(request: RequestData) -> Self {
        Self(Arc::new(Mutex::new(Some(request))))
    }

    /// Read the request. Returns `None` after [`take`](Self::take).
    ///
    /// The request is locked while `read` runs, so `read` must not use this object again or call into the host.
    #[must_use = "`None` means that the request is no longer available"]
    pub fn with<R>(&self, read: impl FnOnce(&RequestData) -> R) -> Option<R> {
        lock(&self.0).as_ref().map(read)
    }

    /// Change the request. Returns `None` after [`take`](Self::take).
    ///
    /// The request is locked while `change` runs, so `change` must not use this object again or call into the host.
    #[must_use = "`None` means that the request is no longer available"]
    pub fn with_mut<R>(&self, change: impl FnOnce(&mut RequestData) -> R) -> Option<R> {
        lock(&self.0).as_mut().map(change)
    }

    /// Take the request back from the host.
    #[must_use = "every clone loses the request"]
    pub fn take(&self) -> Option<RequestData> {
        lock(&self.0).take()
    }

    /// The bytes for the JSON parser of the host.
    ///
    /// A JSON body, or one without a content type, is returned as received and is not parsed here, so the host can
    /// find it malformed. For a form these are the fields as JSON. An empty body is `null`, as in
    /// [`RequestData::json`].
    ///
    /// # Errors
    ///
    /// - [`BodyError::NotRead`] before the server has read the body, and after [`take`](Self::take)
    /// - [`BodyError::NotJson`] when the request declares another content type and the server has no JSON form of
    ///   the body
    /// - [`BodyError::InvalidJson`] when the server has already found the body malformed and dropped its bytes
    pub fn json_bytes(&self) -> Result<Bytes, BodyError> {
        // ~keep A clone is cheap, and writing a large form as JSON must not hold the lock.
        let request = self.with(RequestData::clone).ok_or(BodyError::NotRead)?;
        if !request.body().is_empty() && request.content_type().is_none_or(is_json) {
            return Ok(request.body().clone());
        }
        request.json().map(|value| Bytes::from(value.to_string()))
    }
}

/// Whether `RequestData::json` parses a body with this content type.
fn is_json(content_type: &str) -> bool {
    let media_type = content_type.split(';').next().unwrap_or_default().trim().as_bytes();
    let suffix = media_type.len().saturating_sub("+json".len());
    media_type.eq_ignore_ascii_case(b"application/json") || media_type[suffix..].eq_ignore_ascii_case(b"+json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::CONTENT_TYPE;
    use axum::http::{HeaderValue, Method, Uri};
    use serde_json::json;

    fn request(content_type: Option<&'static str>, body: &'static [u8]) -> RequestData {
        let mut builder =
            RequestData::builder(Method::POST, Uri::from_static("/orders")).body(Bytes::from_static(body));
        if let Some(content_type) = content_type {
            builder = builder.header(CONTENT_TYPE, HeaderValue::from_static(content_type));
        }
        builder.build()
    }

    fn json_bytes(content_type: Option<&'static str>, body: &'static [u8]) -> Result<Bytes, BodyError> {
        HostRequest::new(request(content_type, body)).json_bytes()
    }

    #[test]
    fn clones_share_changes_until_the_request_is_taken() {
        let hook = HostRequest::new(request(None, b""));
        let handler = hook.clone();

        let changed = hook.with_mut(|request| {
            request.headers_mut().insert("x-user", HeaderValue::from_static("7"));
        });
        assert_eq!(changed, Some(()));
        let user = handler.with(|request| request.header("x-user").cloned());
        assert_eq!(user, Some(Some(HeaderValue::from_static("7"))));

        let taken = hook.take().expect("the request");
        assert_eq!(taken.path(), "/orders");
        assert!(handler.with(|_| ()).is_none());
        assert!(handler.with_mut(|_| ()).is_none());
        assert!(handler.take().is_none());
        assert_eq!(handler.json_bytes(), Err(BodyError::NotRead));
    }

    #[test]
    fn a_json_body_is_returned_as_received() {
        // Spacing and digits that a parse and a serialization would lose.
        let body = br#"{ "id" : 123456789012345678901234567890 }"#;

        for content_type in [
            None,
            Some("application/json"),
            Some("Application/JSON; charset=utf-8"),
            Some("application/vnd.order+json"),
        ] {
            let bytes = json_bytes(content_type, body).expect("the body");
            assert_eq!(bytes, body.as_slice(), "{content_type:?}");
        }
    }

    #[test]
    fn a_malformed_json_body_is_left_to_the_parser_of_the_host() {
        assert_eq!(
            json_bytes(Some("application/json"), b"{").expect("the body"),
            b"{".as_slice()
        );
    }

    #[test]
    fn a_form_is_returned_as_json() {
        let mut form = request(Some("application/x-www-form-urlencoded"), b"a=1");
        form.set_parsed_body(json!({"a": "1"}));

        let bytes = HostRequest::new(form).json_bytes().expect("the fields");
        assert_eq!(bytes, br#"{"a":"1"}"#.as_slice());
    }

    #[test]
    fn an_empty_body_is_null() {
        for content_type in [None, Some("application/json"), Some("text/plain")] {
            assert_eq!(json_bytes(content_type, b"").expect("null"), b"null".as_slice());
        }
    }

    #[test]
    fn another_content_type_is_not_json() {
        for content_type in ["text/plain", "application/octet-stream", "application/jsonp"] {
            assert_eq!(
                json_bytes(Some(content_type), b"1"),
                Err(BodyError::NotJson {
                    content_type: Some(content_type.to_string())
                })
            );
        }
    }

    #[test]
    fn a_body_that_is_not_read_is_an_error() {
        assert_eq!(
            HostRequest::new(RequestData::default()).json_bytes(),
            Err(BodyError::NotRead)
        );
    }
}
