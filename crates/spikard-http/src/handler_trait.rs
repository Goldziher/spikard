//! Handler trait for language-agnostic request handling
//!
//! This module defines the core trait that all language bindings must implement.
//! It's completely language-agnostic - no Python, Node, or WASM knowledge.

use crate::error::Error;
use axum::{
    body::Body,
    http::{
        HeaderValue, Response, StatusCode,
        header::{CONTENT_TYPE, HeaderName},
    },
};
use bytes::Bytes;
use serde_json::Value;
use spikard_core::{HttpResponse, ResponseBody};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

pub use spikard_core::RequestData;

/// Pre-built response for routes that always return the same content.
///
/// When a route is registered with a `StaticResponse`, the server returns the
/// cached response without reading the request or calling the handler. This is
/// ideal for health-check endpoints or any route whose output never changes at
/// runtime. The server-wide middleware still applies. A route that also has a
/// schema, lifecycle hooks or middleware of its own is handled like any other,
/// and its handler returns the response.
#[derive(Clone, Debug)]
pub struct StaticResponse {
    /// HTTP status code to return (e.g. 200, 404).
    pub status: u16,
    /// Additional HTTP headers to include in the response.
    pub headers: Vec<(HeaderName, HeaderValue)>,
    /// Pre-encoded response body bytes.
    pub body: Bytes,
    /// Value of the `Content-Type` header sent with the response.
    pub content_type: HeaderValue,
}

impl Default for StaticResponse {
    fn default() -> Self {
        Self {
            status: 200,
            headers: Vec::new(),
            body: Bytes::new(),
            // SAFETY: "text/plain" is a valid header value.
            content_type: HeaderValue::from_static("text/plain"),
        }
    }
}

impl StaticResponse {
    /// Build an `axum::response::Response` from this static response.
    ///
    /// This is the single canonical path for constructing HTTP responses from
    /// static data — used by the `FastRouter` middleware, the Axum fallback
    /// handler, and the `StaticResponseHandler::call` fallback.
    #[must_use]
    pub fn to_response(&self) -> Response<Body> {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::OK);
        let mut builder = Response::builder()
            .status(status)
            .header(CONTENT_TYPE, self.content_type.clone());
        for (name, value) in &self.headers {
            builder = builder.header(name.clone(), value.clone());
        }
        builder
            .body(Body::from(self.body.clone()))
            .unwrap_or_else(|error| Error::internal(error).into_axum())
    }

    /// Store a response that never changes.
    ///
    /// Returns `None` for a stream, which can be sent only once, and for a response without a content type, which
    /// this type requires.
    #[must_use]
    pub fn from_response(response: &HttpResponse) -> Option<Self> {
        let body = match response.body() {
            ResponseBody::Empty => Bytes::new(),
            ResponseBody::Json(value) => Bytes::from(value.to_string()),
            ResponseBody::Bytes(bytes) => bytes.clone(),
            ResponseBody::Text(text) => Bytes::copy_from_slice(text.as_bytes()),
            _ => return None,
        };
        Some(Self {
            status: response.status().as_u16(),
            headers: response
                .headers()
                .iter()
                .filter(|(name, _)| *name != CONTENT_TYPE)
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
            body,
            content_type: response.headers().get(CONTENT_TYPE)?.clone(),
        })
    }

    fn to_http_response(&self) -> Result<HttpResponse, Error> {
        let mut response = HttpResponse::new(StatusCode::from_u16(self.status).unwrap_or(StatusCode::OK))
            .with_header(CONTENT_TYPE, self.content_type.clone());
        for (name, value) in &self.headers {
            // ~keep `append` panics when the map is full.
            response
                .headers_mut()
                .try_append(name.clone(), value.clone())
                .map_err(Error::internal)?;
        }
        Ok(response.with_body(ResponseBody::Bytes(self.body.clone())))
    }
}

/// What a handler returns: a response, or a failure that the server renders as a problem document.
pub type HandlerResult = Result<HttpResponse, Error>;

/// Handler trait that all language bindings must implement
///
/// This trait is completely language-agnostic. Each binding implements it to bridge its runtime to the server.
pub trait Handler: Send + Sync {
    /// Handle one request.
    ///
    /// The method, URI, headers and extensions of the request are on [`RequestData`].
    fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>>;

    /// What the handler needs from the server.
    ///
    /// The server reads this once, when it builds the router. A handler that wraps another one returns the
    /// capabilities of the inner handler unchanged.
    fn capabilities(&self) -> HandlerCapabilities {
        HandlerCapabilities::default()
    }
}

/// What a handler needs from the server. By default it needs everything.
///
/// ```
/// use spikard_http::HandlerCapabilities;
///
/// let capabilities = HandlerCapabilities::builder().cookies(false).build();
///
/// assert!(!capabilities.cookies);
/// assert!(capabilities.headers);
/// ```
#[cfg_attr(alef, alef(skip))]
#[derive(Clone, Debug)]
#[non_exhaustive]
#[allow(clippy::struct_excessive_bools, reason = "public flags, independent of each other")]
pub struct HandlerCapabilities {
    /// Whether the handler reads the headers. Without it a request keeps only `Content-Type`.
    pub headers: bool,
    /// Whether the handler reads the cookies.
    pub cookies: bool,
    /// Whether the server parses a JSON body before the call. Without it the first use of
    /// [`RequestData::json`] parses the body, unless a request schema needs it earlier.
    pub parsed_body: bool,
    /// Whether the server validates the parameters and sets [`RequestData::validated_params`].
    pub parameters_validated: bool,
    /// Whether the handler reads the claims of a JSON Web Token. A dependency factory sees them in any case.
    pub claims: bool,
    /// The one response of the handler. With it the server never calls the handler.
    pub static_response: Option<StaticResponse>,
}

impl Default for HandlerCapabilities {
    fn default() -> Self {
        Self {
            headers: true,
            cookies: true,
            parsed_body: true,
            parameters_validated: true,
            claims: true,
            static_response: None,
        }
    }
}

impl HandlerCapabilities {
    /// Start from the default capabilities.
    #[must_use]
    pub fn builder() -> HandlerCapabilitiesBuilder {
        HandlerCapabilitiesBuilder::default()
    }

    /// Remove what the handler does not read.
    pub(crate) fn restrict(&self, request: &mut RequestData) {
        if !self.headers {
            // ~keep `RequestData::json` reads the content type.
            let content_type = request.headers_mut().remove(CONTENT_TYPE);
            request.headers_mut().clear();
            if let Some(content_type) = content_type {
                request.headers_mut().insert(CONTENT_TYPE, content_type);
            }
        }
        if !self.cookies {
            request.set_cookies(HashMap::new());
        }
        if !self.claims {
            request.clear_claims();
        }
    }
}

/// Builder of [`HandlerCapabilities`]. Each method sets the field of the same name.
#[cfg_attr(alef, alef(skip))]
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct HandlerCapabilitiesBuilder {
    capabilities: HandlerCapabilities,
}

#[allow(
    clippy::missing_const_for_fn,
    reason = "`const` on a public function is a promise to keep it"
)]
impl HandlerCapabilitiesBuilder {
    /// Set whether the handler reads the headers.
    #[must_use]
    pub fn headers(mut self, headers: bool) -> Self {
        self.capabilities.headers = headers;
        self
    }

    /// Set whether the handler reads the cookies.
    #[must_use]
    pub fn cookies(mut self, cookies: bool) -> Self {
        self.capabilities.cookies = cookies;
        self
    }

    /// Set whether the server parses a JSON body before the call.
    #[must_use]
    pub fn parsed_body(mut self, parsed_body: bool) -> Self {
        self.capabilities.parsed_body = parsed_body;
        self
    }

    /// Set whether the server validates the parameters.
    #[must_use]
    pub fn parameters_validated(mut self, parameters_validated: bool) -> Self {
        self.capabilities.parameters_validated = parameters_validated;
        self
    }

    /// Set whether the handler reads the claims of a JSON Web Token.
    #[must_use]
    pub fn claims(mut self, claims: bool) -> Self {
        self.capabilities.claims = claims;
        self
    }

    /// Answer every request with one response, without a call of the handler.
    #[must_use]
    pub fn static_response(mut self, response: StaticResponse) -> Self {
        self.capabilities.static_response = Some(response);
        self
    }

    /// Create the capabilities.
    #[must_use]
    pub fn build(self) -> HandlerCapabilities {
        self.capabilities
    }
}

/// A no-op handler that declares a static response.
///
/// Language bindings create this handler when a route is registered with
/// `static_response` configuration. The server uses the static response of its
/// [`capabilities`](Handler::capabilities), and invokes `call()` only when the route
/// has a schema, lifecycle hooks or middleware of its own.
#[non_exhaustive]
pub struct StaticResponseHandler {
    response: StaticResponse,
}

impl StaticResponseHandler {
    /// Create a new static response handler.
    #[must_use]
    #[allow(
        clippy::missing_const_for_fn,
        reason = "`const` on a public function is a promise to keep it"
    )]
    pub fn new(response: StaticResponse) -> Self {
        Self { response }
    }

    /// Build a `StaticResponse` from common parameters.
    ///
    /// Convenience constructor for language bindings that pass status, body,
    /// content-type, and optional extra headers.
    #[must_use]
    pub fn from_parts(
        status: u16,
        body: impl Into<Bytes>,
        content_type: Option<&str>,
        extra_headers: Vec<(HeaderName, HeaderValue)>,
    ) -> Self {
        let ct = content_type
            .and_then(|s| HeaderValue::from_str(s).ok())
            .unwrap_or_else(|| HeaderValue::from_static("text/plain; charset=utf-8"));
        Self {
            response: StaticResponse {
                status,
                headers: extra_headers,
                body: body.into(),
                content_type: ct,
            },
        }
    }
}

impl Handler for StaticResponseHandler {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { self.response.to_http_response() })
    }

    fn capabilities(&self) -> HandlerCapabilities {
        HandlerCapabilities::builder()
            .static_response(self.response.clone())
            .build()
    }
}

/// Validated parameters from request (path, query, headers, cookies)
#[derive(Debug, Clone)]
pub struct ValidatedParams {
    /// The parameters by name, converted to the types of their schema
    pub params: HashMap<String, Value>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validated_params_basic_creation() {
        let mut params = HashMap::new();
        params.insert("id".to_string(), Value::String("123".to_string()));
        params.insert("active".to_string(), Value::Bool(true));

        let validated = ValidatedParams { params };

        assert_eq!(validated.params.get("id").unwrap(), &Value::String("123".to_string()));
        assert_eq!(validated.params.get("active").unwrap(), &Value::Bool(true));
    }

    #[test]
    fn test_static_response_handler_new() {
        let sr = StaticResponse {
            status: 200,
            headers: vec![],
            body: Bytes::from("OK"),
            content_type: HeaderValue::from_static("text/plain"),
        };
        let handler = StaticResponseHandler::new(sr);
        let resp = handler.capabilities().static_response;
        assert!(resp.is_some());
        let resp = resp.unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.body.as_ref(), b"OK");
    }

    #[test]
    fn test_static_response_handler_from_parts_defaults() {
        let handler = StaticResponseHandler::from_parts(204, "No Content", None, vec![]);
        let resp = handler.capabilities().static_response.unwrap();
        assert_eq!(resp.status, 204);
        assert_eq!(resp.body.as_ref(), b"No Content");
        assert_eq!(resp.content_type, "text/plain; charset=utf-8");
    }

    #[test]
    fn test_static_response_handler_from_parts_custom_content_type() {
        let handler = StaticResponseHandler::from_parts(200, r#"{"ok":true}"#, Some("application/json"), vec![]);
        let resp = handler.capabilities().static_response.unwrap();
        assert_eq!(resp.content_type, "application/json");
    }

    #[test]
    fn test_static_response_handler_from_parts_extra_headers() {
        let handler = StaticResponseHandler::from_parts(
            200,
            "OK",
            None,
            vec![(HeaderName::from_static("x-custom"), HeaderValue::from_static("value"))],
        );
        let resp = handler.capabilities().static_response.unwrap();
        assert_eq!(resp.headers.len(), 1);
        assert_eq!(resp.headers[0].0, "x-custom");
        assert_eq!(resp.headers[0].1, "value");
    }

    #[tokio::test]
    async fn test_static_response_handler_call_fallback() {
        let handler = StaticResponseHandler::from_parts(
            201,
            "created",
            Some("text/plain"),
            vec![(HeaderName::from_static("x-custom"), HeaderValue::from_static("value"))],
        );

        let response = handler.call(RequestData::default()).await.unwrap();

        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(response.headers()[CONTENT_TYPE], "text/plain");
        assert_eq!(response.headers()["x-custom"], "value");
        assert!(matches!(response.body(), ResponseBody::Bytes(body) if body == "created"));
    }

    #[test]
    fn a_response_with_a_content_type_has_a_static_form() {
        let response = HttpResponse::json(serde_json::json!({"ok": true}))
            .with_status(StatusCode::ACCEPTED)
            .with_header(HeaderName::from_static("x-custom"), HeaderValue::from_static("value"));

        let stored = StaticResponse::from_response(&response).unwrap();

        assert_eq!(stored.status, 202);
        assert_eq!(stored.content_type, "application/json");
        assert_eq!(stored.body, r#"{"ok":true}"#);
        assert_eq!(stored.headers.len(), 1);
        assert!(StaticResponse::from_response(&HttpResponse::new(StatusCode::OK)).is_none());

        let (_sender, stream) = spikard_core::ByteStream::channel(std::num::NonZeroUsize::MIN);
        assert!(StaticResponse::from_response(&HttpResponse::stream(stream)).is_none());
    }

    #[tokio::test]
    async fn test_static_response_with_too_many_headers_is_a_problem() {
        const MORE_THAN_A_HEADER_MAP_HOLDS: usize = 40_000;
        let response = StaticResponse {
            headers: (0..MORE_THAN_A_HEADER_MAP_HOLDS)
                .map(|index| {
                    let name = HeaderName::from_bytes(format!("x-{index}").as_bytes()).unwrap();
                    (name, HeaderValue::from_static("value"))
                })
                .collect(),
            ..StaticResponse::default()
        };

        let error = StaticResponseHandler::new(response.clone())
            .call(RequestData::default())
            .await
            .unwrap_err();
        assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);

        let response = response.to_response();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            response.headers()["content-type"],
            spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON
        );
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let problem: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(problem["code"], "internal_server_error");
    }

    #[test]
    fn test_default_handler_static_response_is_none() {
        struct DummyHandler;
        impl Handler for DummyHandler {
            fn call(&self, _: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
                Box::pin(async { Err(Error::RouteNotFound) })
            }
        }
        assert!(DummyHandler.capabilities().static_response.is_none());
    }
}
