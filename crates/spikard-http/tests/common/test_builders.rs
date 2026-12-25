//! Test builder utilities for fluent test construction
//!
//! This module provides builder APIs for constructing mock handlers and test requests,
//! eliminating boilerplate and improving test readability. All builders follow a
//! fluent API pattern enabling method chaining.
//!
//! # Examples
//!
//! ```ignore
//! // Build a mock handler
//! let handler = HandlerBuilder::new()
//!     .status(200)
//!     .json_body(json!({"message": "ok"}))
//!     .delay(Duration::from_millis(50))
//!     .build();
//!
//! // Build a test request
//! let request_data = RequestBuilder::new()
//!     .method(Method::POST)
//!     .path("/api/users")
//!     .json_body(json!({"name": "test"}))
//!     .build();
//! ```

use axum::http::{HeaderName, HeaderValue, Method, StatusCode, Uri};
use bytes::Bytes;
use serde_json::{Value, json};
use spikard_http::{Handler, HandlerResult, HttpResponse, RequestData, ResponseBody};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::sleep;

/// Fluent builder for creating mock handlers with customizable behavior
///
/// Provides a fluent API for configuring handler responses without needing to
/// implement the Handler trait manually. Useful for testing middleware, routing,
/// and error handling without language bindings.
///
/// # Example
///
/// ```ignore
/// let handler = HandlerBuilder::new()
///     .status(StatusCode::CREATED)
///     .json_body(json!({"id": 1, "created": true}))
///     .build();
///
/// let response = handler.call(request_data).await?;
/// assert_eq!(response.status(), StatusCode::CREATED);
/// ```
pub struct HandlerBuilder {
    status: StatusCode,
    body: Value,
    delay: Option<Duration>,
    should_panic: bool,
}

impl HandlerBuilder {
    /// Create a new handler builder with default 200 OK status
    pub fn new() -> Self {
        Self {
            status: StatusCode::OK,
            body: json!({}),
            delay: None,
            should_panic: false,
        }
    }

    /// Set the HTTP status code for the response
    ///
    /// Default: 200 OK
    pub fn status(mut self, code: u16) -> Self {
        self.status = StatusCode::from_u16(code).unwrap_or(StatusCode::OK);
        self
    }

    /// Set the JSON body to return in the response
    ///
    /// Default: empty object `{}`
    pub fn json_body(mut self, body: Value) -> Self {
        self.body = body;
        self
    }

    /// Add a delay to the handler response for testing timeouts
    ///
    /// Useful for simulating slow handlers and testing timeout middleware.
    pub const fn delay(mut self, duration: Duration) -> Self {
        self.delay = Some(duration);
        self
    }

    /// Configure the handler to panic when called
    ///
    /// Useful for testing panic recovery and error handling middleware.
    pub const fn panics(mut self) -> Self {
        self.should_panic = true;
        self
    }

    /// Build the configured handler into an Arc<dyn Handler>
    ///
    /// Returns a handler ready for use in tests.
    pub fn build(self) -> Arc<dyn Handler> {
        Arc::new(ConfiguredHandler {
            status: self.status,
            body: self.body,
            delay: self.delay,
            should_panic: self.should_panic,
        })
    }
}

impl Default for HandlerBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// Internal handler implementation constructed by `HandlerBuilder`
struct ConfiguredHandler {
    status: StatusCode,
    body: Value,
    delay: Option<Duration>,
    should_panic: bool,
}

impl Handler for ConfiguredHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        let status = self.status;
        let body = self.body.clone();
        let delay = self.delay;
        let should_panic = self.should_panic;

        Box::pin(async move {
            assert!(!should_panic, "Handler configured to panic");

            if let Some(duration) = delay {
                sleep(duration).await;
            }

            let response = HttpResponse::json(body).with_status(status);

            Ok(response)
        })
    }
}

/// Fluent builder for constructing test HTTP requests
///
/// Provides a fluent API for building the `RequestData` that a handler receives. Handles
/// typical test scenarios without requiring manual construction of all components.
///
/// # Example
///
/// ```ignore
/// let request_data = RequestBuilder::new()
///     .method(Method::POST)
///     .path("/api/users")
///     .headers(vec![("authorization".to_string(), "Bearer token".to_string())])
///     .json_body(json!({"name": "Alice", "email": "alice@example.com"}))
///     .build();
///
/// assert_eq!(request_data.method(), "POST");
/// assert_eq!(request_data.path(), "/api/users");
/// ```
pub struct RequestBuilder {
    method: Method,
    path: String,
    headers: HashMap<String, String>,
    cookies: HashMap<String, String>,
    body: Value,
    query_params: HashMap<String, Vec<String>>,
}

impl RequestBuilder {
    /// Create a new request builder with default GET method
    pub fn new() -> Self {
        Self {
            method: Method::GET,
            path: "/".to_string(),
            headers: HashMap::new(),
            cookies: HashMap::new(),
            body: json!(null),
            query_params: HashMap::new(),
        }
    }

    /// Set the HTTP method
    ///
    /// Default: GET
    pub fn method(mut self, method: Method) -> Self {
        self.method = method;
        self
    }

    /// Set the request path
    ///
    /// Default: "/"
    pub fn path(mut self, path: &str) -> Self {
        self.path = path.to_string();
        self
    }

    /// Add or replace headers from a `HashMap`
    ///
    pub fn headers(mut self, headers: HashMap<String, String>) -> Self {
        self.headers = headers;
        self
    }

    /// Add a single header
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(name.into(), value.into());
        self
    }

    /// Add or replace cookies from a `HashMap`
    pub fn cookies(mut self, cookies: HashMap<String, String>) -> Self {
        self.cookies = cookies;
        self
    }

    /// Add a single cookie
    pub fn cookie(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.cookies.insert(name.into(), value.into());
        self
    }

    /// Set the JSON request body
    ///
    /// Default: null
    pub fn json_body(mut self, body: Value) -> Self {
        self.body = body;
        self
    }

    /// Set query parameters as a `HashMap` of name to values
    ///
    /// Values are stored as `Vec<String>` to support multi-valued parameters.
    pub fn query_params(mut self, params: HashMap<String, Vec<String>>) -> Self {
        self.query_params = params;
        self
    }

    /// Add a single query parameter
    pub fn query_param(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.query_params.entry(name.into()).or_default().push(value.into());
        self
    }

    /// Build the request that a handler receives
    ///
    /// Without a JSON body, the request has an empty body that counts as read.
    ///
    /// # Panics
    ///
    /// Panics on a path or a header that HTTP does not allow.
    pub fn build(self) -> RequestData {
        let uri: Uri = self.path.parse().expect("a valid path");
        let mut request = RequestData::builder(self.method, uri)
            .query(build_query_json(&self.query_params), self.query_params)
            .cookies(self.cookies);
        for (name, value) in self.headers {
            request = request.header(
                HeaderName::try_from(name).expect("a valid header name"),
                HeaderValue::try_from(value).expect("a valid header value"),
            );
        }
        let request = if self.body.is_null() {
            request.body(Bytes::new())
        } else {
            request.json(self.body)
        };
        request.build()
    }
}

impl Default for RequestBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// Convert raw query parameters into JSON format
fn build_query_json(raw_params: &HashMap<String, Vec<String>>) -> Value {
    let mut map = serde_json::Map::new();

    for (key, values) in raw_params {
        if values.is_empty() {
            map.insert(key.clone(), json!(null));
        } else if values.len() == 1 {
            map.insert(key.clone(), json!(values[0].clone()));
        } else {
            map.insert(key.clone(), json!(values.clone()));
        }
    }

    Value::Object(map)
}

/// Load a JSON fixture file, or the `http` block of one case in it
///
/// # Arguments
///
/// * `reference` - Path relative to project root, e.g., `"fixtures/headers.json"`, or that path and the id of a
///   case, e.g., `"fixtures/headers.json#user_agent_header_default_value"`
///
/// # Example
///
/// ```ignore
/// let fixture = load_fixture("fixtures/headers.json#user_agent_header_default_value")?;
/// assert!(fixture["request"].is_object());
/// ```
///
/// # Errors
///
/// Returns error if the file doesn't exist or is not valid JSON, or if it has no HTTP case with that id.
pub fn load_fixture(reference: &str) -> Result<Value, Box<dyn std::error::Error>> {
    use std::path::PathBuf;

    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    while root.pop() {
        if root.join("Cargo.toml").exists() {
            break;
        }
    }

    let (relative_path, id) = reference
        .split_once('#')
        .map_or((reference, None), |(path, id)| (path, Some(id)));
    let content = std::fs::read_to_string(root.join(relative_path))?;
    let value: Value = serde_json::from_str(&content)?;
    let Some(id) = id else {
        return Ok(value);
    };
    value
        .as_array()
        .into_iter()
        .flatten()
        .find(|case| case["id"] == id)
        .and_then(|case| case.get("http"))
        .cloned()
        .ok_or_else(|| format!("{relative_path} has no HTTP case `{id}`").into())
}

/// Assert that a response has the expected status code
///
/// # Panics
///
/// Panics if the response status doesn't match the expected value.
///
/// # Example
///
/// ```ignore
/// let response = handler.call(request_data).await?;
/// assert_status(&response, StatusCode::CREATED);
/// ```
pub fn assert_status(response: &HttpResponse, expected: StatusCode) {
    assert_eq!(
        response.status(),
        expected,
        "Expected status {} but got {}",
        expected,
        response.status()
    );
}

/// Parse a response body as JSON
///
/// # Errors
///
/// Returns error if the body is a stream or is not valid JSON.
///
/// # Example
///
/// ```ignore
/// let response = handler.call(request_data).await?;
/// let json = parse_json_body(&response)?;
/// assert_eq!(json["id"], 123);
/// ```
pub fn parse_json_body(response: &HttpResponse) -> Result<Value, Box<dyn std::error::Error>> {
    match response.body() {
        ResponseBody::Json(value) => Ok(value.clone()),
        ResponseBody::Bytes(bytes) => Ok(serde_json::from_slice(bytes)?),
        other => Err(format!("{other:?} is not a JSON body").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_handler_builder_default() {
        let handler = HandlerBuilder::new().build();
        let request_data = RequestData::builder(Method::GET, Uri::from_static("/"))
            .body(Bytes::new())
            .build();

        let result = handler.call(request_data).await;
        assert!(result.is_ok());

        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_handler_builder_custom_status() {
        let handler = HandlerBuilder::new().status(201).build();
        let request_data = RequestData::builder(Method::POST, Uri::from_static("/"))
            .body(Bytes::new())
            .build();

        let result = handler.call(request_data).await;
        assert!(result.is_ok());

        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
    }

    #[tokio::test]
    async fn test_handler_builder_with_body() {
        let body = json!({"message": "success", "code": 42});
        let handler = HandlerBuilder::new().json_body(body.clone()).build();

        let request_data = RequestData::builder(Method::GET, Uri::from_static("/"))
            .body(Bytes::new())
            .build();

        let result = handler.call(request_data).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_handler_builder_with_delay() {
        let start = std::time::Instant::now();
        let handler = HandlerBuilder::new().delay(Duration::from_millis(10)).build();

        let request_data = RequestData::builder(Method::GET, Uri::from_static("/"))
            .body(Bytes::new())
            .build();

        let _result = handler.call(request_data).await;
        let elapsed = start.elapsed();

        assert!(elapsed >= Duration::from_millis(10));
    }

    #[test]
    fn test_request_builder_default() {
        let request_data = RequestBuilder::new().build();

        assert_eq!(request_data.method(), Method::GET);
        assert_eq!(request_data.path(), "/");
        assert!(request_data.body().is_empty());
    }

    #[test]
    fn test_request_builder_post_with_body() {
        let body = json!({"name": "Alice", "age": 30});
        let request_data = RequestBuilder::new()
            .method(Method::POST)
            .path("/users")
            .json_body(body.clone())
            .build();

        assert_eq!(request_data.method(), Method::POST);
        assert_eq!(request_data.path(), "/users");
        assert_eq!(*request_data.json().unwrap(), body);
    }

    #[test]
    fn test_request_builder_with_headers() {
        let mut headers = HashMap::new();
        headers.insert("authorization".to_string(), "Bearer token".to_string());
        headers.insert("x-custom".to_string(), "value".to_string());

        let request_data = RequestBuilder::new().headers(headers.clone()).build();

        assert_eq!(
            request_data.header("authorization"),
            Some(&HeaderValue::from_static("Bearer token"))
        );
        assert_eq!(
            request_data.header("x-custom"),
            Some(&HeaderValue::from_static("value"))
        );
    }

    #[test]
    fn test_request_builder_with_single_header() {
        let request_data = RequestBuilder::new()
            .header("x-api-key", "secret123")
            .header("accept", "application/json")
            .build();

        assert_eq!(
            request_data.header("x-api-key"),
            Some(&HeaderValue::from_static("secret123"))
        );
        assert_eq!(
            request_data.header("accept"),
            Some(&HeaderValue::from_static("application/json"))
        );
    }

    #[test]
    fn test_request_builder_with_cookies() {
        let mut cookies = HashMap::new();
        cookies.insert("session".to_string(), "abc123".to_string());
        cookies.insert("preferences".to_string(), "dark_mode".to_string());

        let request_data = RequestBuilder::new().cookies(cookies).build();

        assert_eq!(request_data.cookie("session"), Some("abc123"));
        assert_eq!(request_data.cookie("preferences"), Some("dark_mode"));
    }

    #[test]
    fn test_request_builder_with_query_params() {
        let mut params = HashMap::new();
        params.insert("page".to_string(), vec!["1".to_string()]);
        params.insert("sort".to_string(), vec!["name".to_string()]);
        params.insert("filter".to_string(), vec!["active".to_string(), "verified".to_string()]);

        let request_data = RequestBuilder::new().query_params(params).build();

        assert_eq!(request_data.query()["page"], "1");
        assert_eq!(request_data.query()["sort"], "name");
    }

    #[test]
    fn test_request_builder_single_query_param() {
        let request_data = RequestBuilder::new()
            .query_param("limit", "10")
            .query_param("offset", "5")
            .build();

        assert_eq!(request_data.query()["limit"], "10");
        assert_eq!(request_data.query()["offset"], "5");
    }

    #[test]
    fn test_request_builder_fluent_api() {
        let body = json!({"name": "Bob"});
        let request_data = RequestBuilder::new()
            .method(Method::PUT)
            .path("/users/42")
            .header("authorization", "Bearer abc123")
            .cookie("session", "xyz789")
            .json_body(body.clone())
            .query_param("notify", "true")
            .build();

        assert_eq!(request_data.method(), "PUT");
        assert_eq!(request_data.path(), "/users/42");
        assert_eq!(*request_data.json().unwrap(), body);
        assert_eq!(
            request_data.header("authorization"),
            Some(&HeaderValue::from_static("Bearer abc123"))
        );
        assert_eq!(request_data.cookie("session"), Some("xyz789"));
    }

    #[test]
    fn test_query_params_conversion() {
        let mut params = HashMap::new();
        params.insert("single".to_string(), vec!["value".to_string()]);

        let query_json = build_query_json(&params);
        assert_eq!(query_json["single"], "value");
    }
}
