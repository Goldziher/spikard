//! Request parsing and data extraction utilities

use crate::error::Error;
use crate::handler_trait::RequestData;
use crate::middleware::{PreParsedJson, PreReadBody, read_within_limit};
use crate::query_parser::{parse_query_pairs_to_json, parse_query_string};
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::header::CONTENT_TYPE;
use axum::http::{Extensions, HeaderMap, Method, Uri};
use bytes::Bytes;
use serde_json::Value;
use spikard_core::RequestDataBuilder;
use std::collections::HashMap;
use std::net::SocketAddr;
use tower_http::request_id::RequestId;

/// The parts of a request that something on the route reads.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ExtractionOptions {
    pub include_raw_query_params: bool,
    pub include_query_params_json: bool,
    /// Without it the request keeps only `Content-Type`.
    pub include_headers: bool,
    pub include_cookies: bool,
    /// Largest accepted body in bytes. `None` means that there is no limit.
    pub max_body_size: Option<usize>,
}

fn extract_query_params_and_raw(
    uri: &axum::http::Uri,
    include_raw_query_params: bool,
    include_query_params_json: bool,
) -> (Value, HashMap<String, Vec<String>>) {
    let query_string = uri.query().unwrap_or("");
    if query_string.is_empty() {
        return (Value::Object(serde_json::Map::new()), HashMap::new());
    }

    match (include_raw_query_params, include_query_params_json) {
        (false, false) => (Value::Null, HashMap::new()),
        (false, true) => (
            crate::query_parser::parse_query_string_to_json(query_string.as_bytes(), true),
            HashMap::new(),
        ),
        (true, false) => {
            let pairs = parse_query_string(query_string.as_bytes(), '&');
            let mut raw = HashMap::with_capacity(pairs.len());
            for (k, v) in pairs {
                raw.entry(k).or_insert_with(Vec::new).push(v);
            }
            (Value::Null, raw)
        }
        (true, true) => {
            let pairs = parse_query_string(query_string.as_bytes(), '&');
            let json = parse_query_pairs_to_json(&pairs, true);
            let mut raw = HashMap::with_capacity(pairs.len());
            for (k, v) in pairs {
                raw.entry(k).or_insert_with(Vec::new).push(v);
            }
            (json, raw)
        }
    }
}

/// Extract headers from request
pub fn extract_headers(headers: &axum::http::HeaderMap) -> HashMap<String, String> {
    let mut map = HashMap::with_capacity(headers.len());
    for (name, value) in headers.iter() {
        if let Ok(val_str) = value.to_str() {
            map.insert(name.as_str().to_string(), val_str.to_string());
        }
    }
    map
}

/// Extract cookies from request headers
///
/// Performance: Pre-allocates HashMap capacity based on estimated cookie count
/// by counting semicolons in the cookie string (each cookie separated by "; ").
pub fn extract_cookies(headers: &axum::http::HeaderMap) -> HashMap<String, String> {
    let Some(cookie_str) = headers.get(axum::http::header::COOKIE).and_then(|h| h.to_str().ok()) else {
        return HashMap::new();
    };

    let estimated_count = cookie_str.bytes().filter(|&b| b == b';').count() + 1;
    let mut cookies = HashMap::with_capacity(estimated_count);

    for cookie in cookie::Cookie::split_parse(cookie_str).flatten() {
        cookies.insert(cookie.name().to_string(), cookie.value().to_string());
    }

    cookies
}

/// The parts of the request data that do not depend on the body.
pub(crate) fn request_builder(
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    extensions: &Extensions,
    path_params: HashMap<String, String>,
    options: ExtractionOptions,
) -> RequestDataBuilder {
    let (query, raw_query) =
        extract_query_params_and_raw(uri, options.include_raw_query_params, options.include_query_params_json);

    let mut builder = RequestData::builder(method.clone(), uri.clone())
        .path_params(path_params)
        .query(query, raw_query)
        .extensions(extensions.clone());
    if options.include_headers {
        builder = builder.headers(headers.clone());
    } else if let Some(content_type) = headers.get(CONTENT_TYPE) {
        builder = builder.header(CONTENT_TYPE, content_type.clone());
    }
    if options.include_cookies {
        builder = builder.cookies(extract_cookies(headers));
    }
    if let Some(ConnectInfo(addr)) = extensions.get::<ConnectInfo<SocketAddr>>() {
        builder = builder.remote_addr(*addr);
    }
    if let Some(id) = extensions
        .get::<RequestId>()
        .and_then(|id| id.header_value().to_str().ok())
    {
        builder = builder.request_id(id);
    }
    builder
}

/// Create the request data of a request whose body the server does not read.
pub fn create_request_data_without_body(
    request: &axum::extract::Request,
    path_params: HashMap<String, String>,
    options: ExtractionOptions,
) -> RequestData {
    request_builder(
        request.method(),
        request.uri(),
        request.headers(),
        request.extensions(),
        path_params,
        options,
    )
    // ~keep `RequestData::json` answers null for an empty body, and an error for one that is not read.
    .body(Bytes::new())
    .build()
}

/// Create the request data of a request with a body.
///
/// It takes a body that a middleware already read or parsed out of the extensions of `parts`.
pub async fn create_request_data_with_body(
    parts: &mut axum::http::request::Parts,
    path_params: HashMap<String, String>,
    body: Body,
    options: ExtractionOptions,
) -> Result<RequestData, Error> {
    // ~keep Before the extensions are cloned, because a clone would copy the parsed body.
    let pre_read = parts.extensions.remove::<PreReadBody>();
    let pre_parsed = parts.extensions.remove::<PreParsedJson>();

    let body_bytes = match pre_read {
        Some(PreReadBody(bytes)) => bytes,
        None => {
            read_within_limit(&parts.headers, body, options.max_body_size, |e| Error::BadRequest {
                detail: format!("Failed to read body: {e}"),
            })
            .await?
        }
    };

    let mut builder = request_builder(
        &parts.method,
        &parts.uri,
        &parts.headers,
        &parts.extensions,
        path_params,
        options,
    )
    .body(body_bytes);
    if let Some(PreParsedJson(value)) = pre_parsed {
        builder = builder.json(value);
    }
    Ok(builder.build())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use futures_util::stream;
    use serde_json::json;

    const OPTIONS_ALL: ExtractionOptions = ExtractionOptions {
        include_raw_query_params: true,
        include_query_params_json: true,
        include_headers: true,
        include_cookies: true,
        max_body_size: None,
    };

    const OPTIONS_SKIP_HEADERS: ExtractionOptions = ExtractionOptions {
        include_raw_query_params: true,
        include_query_params_json: true,
        include_headers: false,
        include_cookies: true,
        max_body_size: None,
    };

    const OPTIONS_SKIP_COOKIES: ExtractionOptions = ExtractionOptions {
        include_raw_query_params: true,
        include_query_params_json: true,
        include_headers: true,
        include_cookies: false,
        max_body_size: None,
    };

    fn without_body_at(
        uri: &Uri,
        method: &Method,
        headers: &HeaderMap,
        path_params: HashMap<String, String>,
        options: ExtractionOptions,
    ) -> RequestData {
        let mut request = axum::extract::Request::new(Body::empty());
        *request.uri_mut() = uri.clone();
        *request.method_mut() = method.clone();
        *request.headers_mut() = headers.clone();
        create_request_data_without_body(&request, path_params, options)
    }

    #[test]
    fn test_extract_headers_empty() {
        let headers = HeaderMap::new();
        let result = extract_headers(&headers);
        assert!(result.is_empty());
    }

    #[test]
    fn test_extract_headers_single() {
        let mut headers = HeaderMap::new();
        headers.insert("content-type", HeaderValue::from_static("application/json"));
        let result = extract_headers(&headers);
        assert_eq!(result.get("content-type"), Some(&"application/json".to_string()));
    }

    #[test]
    fn test_extract_headers_multiple() {
        let mut headers = HeaderMap::new();
        headers.insert("content-type", HeaderValue::from_static("application/json"));
        headers.insert("user-agent", HeaderValue::from_static("test-agent"));
        headers.insert("authorization", HeaderValue::from_static("Bearer token123"));

        let result = extract_headers(&headers);
        assert_eq!(result.len(), 3);
        assert_eq!(result.get("content-type"), Some(&"application/json".to_string()));
        assert_eq!(result.get("user-agent"), Some(&"test-agent".to_string()));
        assert_eq!(result.get("authorization"), Some(&"Bearer token123".to_string()));
    }

    #[test]
    fn test_extract_headers_case_insensitive() {
        let mut headers = HeaderMap::new();
        headers.insert("Content-Type", HeaderValue::from_static("text/html"));
        headers.insert("USER-Agent", HeaderValue::from_static("chrome"));

        let result = extract_headers(&headers);
        assert_eq!(result.get("content-type"), Some(&"text/html".to_string()));
        assert_eq!(result.get("user-agent"), Some(&"chrome".to_string()));
    }

    #[test]
    fn test_extract_headers_with_dashes() {
        let mut headers = HeaderMap::new();
        headers.insert("x-custom-header", HeaderValue::from_static("custom-value"));
        headers.insert("x-request-id", HeaderValue::from_static("req-12345"));

        let result = extract_headers(&headers);
        assert_eq!(result.get("x-custom-header"), Some(&"custom-value".to_string()));
        assert_eq!(result.get("x-request-id"), Some(&"req-12345".to_string()));
    }

    #[test]
    fn test_extract_cookies_no_cookie_header() {
        let headers = HeaderMap::new();
        let result = extract_cookies(&headers);
        assert!(result.is_empty());
    }

    #[test]
    fn test_extract_cookies_single() {
        let mut headers = HeaderMap::new();
        headers.insert(axum::http::header::COOKIE, HeaderValue::from_static("session=abc123"));

        let result = extract_cookies(&headers);
        assert_eq!(result.get("session"), Some(&"abc123".to_string()));
    }

    #[test]
    fn test_extract_cookies_multiple() {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            HeaderValue::from_static("session=abc123; user_id=42; theme=dark"),
        );

        let result = extract_cookies(&headers);
        assert_eq!(result.len(), 3);
        assert_eq!(result.get("session"), Some(&"abc123".to_string()));
        assert_eq!(result.get("user_id"), Some(&"42".to_string()));
        assert_eq!(result.get("theme"), Some(&"dark".to_string()));
    }

    #[test]
    fn test_extract_cookies_with_spaces() {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            HeaderValue::from_static("session = abc123 ; theme = light"),
        );

        let result = extract_cookies(&headers);
        assert!(result.len() >= 1);
    }

    #[test]
    fn test_extract_cookies_empty_value() {
        let mut headers = HeaderMap::new();
        headers.insert(axum::http::header::COOKIE, HeaderValue::from_static("empty="));

        let result = extract_cookies(&headers);
        assert_eq!(result.get("empty"), Some(&String::new()));
    }

    #[test]
    fn test_create_request_data_without_body_minimal() {
        let uri: Uri = "/test".parse().unwrap();
        let method = Method::GET;
        let headers = HeaderMap::new();
        let path_params = HashMap::new();

        let result = without_body_at(&uri, &method, &headers, path_params, OPTIONS_ALL);

        assert_eq!(result.method(), "GET");
        assert_eq!(result.path(), "/test");
        assert!(result.path_params().is_empty());
        assert_eq!(*result.query(), json!({}));
        assert!(result.raw_query().is_empty());
        assert!(result.headers().is_empty());
        assert!(result.cookies().is_empty());
        assert_eq!(result.json(), Ok(&Value::Null));
        assert!(result.body().is_empty());
    }

    #[test]
    fn test_create_request_data_without_body_with_path_params() {
        let uri: Uri = "/users/42".parse().unwrap();
        let method = Method::GET;
        let headers = HeaderMap::new();
        let mut path_params = HashMap::new();
        path_params.insert("user_id".to_string(), "42".to_string());

        let result = without_body_at(&uri, &method, &headers, path_params, OPTIONS_ALL);

        assert_eq!(result.path_params().get("user_id"), Some(&"42".to_string()));
    }

    #[test]
    fn test_create_request_data_without_body_with_query_params() {
        let uri: Uri = "/search?q=rust&limit=10".parse().unwrap();
        let method = Method::GET;
        let headers = HeaderMap::new();
        let path_params = HashMap::new();

        let result = without_body_at(&uri, &method, &headers, path_params, OPTIONS_ALL);

        assert_eq!(*result.query(), json!({"q": "rust", "limit": 10}));
        assert_eq!(result.raw_query().get("q"), Some(&vec!["rust".to_string()]));
        assert_eq!(result.raw_query().get("limit"), Some(&vec!["10".to_string()]));
    }

    #[test]
    fn test_create_request_data_without_body_with_headers() {
        let uri: Uri = "/test".parse().unwrap();
        let method = Method::POST;
        let mut headers = HeaderMap::new();
        headers.insert("content-type", HeaderValue::from_static("application/json"));
        headers.insert("authorization", HeaderValue::from_static("Bearer token"));
        let path_params = HashMap::new();

        let result = without_body_at(&uri, &method, &headers, path_params, OPTIONS_ALL);

        assert_eq!(
            result.header("content-type"),
            Some(&HeaderValue::from_static("application/json"))
        );
        assert_eq!(
            result.header("authorization"),
            Some(&HeaderValue::from_static("Bearer token"))
        );
    }

    #[test]
    fn test_create_request_data_without_body_with_cookies() {
        let uri: Uri = "/test".parse().unwrap();
        let method = Method::GET;
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            HeaderValue::from_static("session=xyz; theme=dark"),
        );
        let path_params = HashMap::new();

        let result = without_body_at(&uri, &method, &headers, path_params, OPTIONS_ALL);

        assert_eq!(result.cookie("session"), Some("xyz"));
        assert_eq!(result.cookie("theme"), Some("dark"));
    }

    #[test]
    fn test_create_request_data_without_body_skip_headers() {
        let uri: Uri = "/test".parse().unwrap();
        let method = Method::GET;
        let mut headers = HeaderMap::new();
        headers.insert("authorization", HeaderValue::from_static("Bearer token"));
        let path_params = HashMap::new();

        let result = without_body_at(&uri, &method, &headers, path_params, OPTIONS_SKIP_HEADERS);

        assert!(result.headers().is_empty());
    }

    #[test]
    fn test_create_request_data_without_body_skip_cookies() {
        let uri: Uri = "/test".parse().unwrap();
        let method = Method::GET;
        let mut headers = HeaderMap::new();
        headers.insert(axum::http::header::COOKIE, HeaderValue::from_static("session=xyz"));
        let path_params = HashMap::new();

        let result = without_body_at(&uri, &method, &headers, path_params, OPTIONS_SKIP_COOKIES);

        assert!(result.cookies().is_empty());
    }

    #[test]
    fn test_create_request_data_without_body_different_methods() {
        let uri: Uri = "/resource".parse().unwrap();
        let headers = HeaderMap::new();
        let path_params = HashMap::new();

        for method in &[Method::GET, Method::POST, Method::PUT, Method::DELETE, Method::PATCH] {
            let result = without_body_at(&uri, method, &headers, path_params.clone(), OPTIONS_ALL);
            assert_eq!(result.method(), method.as_str());
        }
    }

    #[tokio::test]
    async fn test_create_request_data_with_body_empty() {
        let mut parts = axum::http::request::Request::builder()
            .method(Method::POST)
            .uri("/test")
            .body(Body::empty())
            .unwrap()
            .into_parts();

        let body = Body::empty();
        let path_params = HashMap::new();

        let result = create_request_data_with_body(&mut parts.0, path_params, body, OPTIONS_ALL)
            .await
            .unwrap();

        assert_eq!(result.method(), "POST");
        assert_eq!(result.path(), "/test");
        assert_eq!(result.json(), Ok(&Value::Null));
        assert!(result.body().is_empty());
    }

    #[tokio::test]
    async fn test_create_request_data_with_body_json() {
        let request_body = Body::from(r#"{"key":"value"}"#);
        let request = axum::http::request::Request::builder()
            .method(Method::POST)
            .uri("/test")
            .body(Body::empty())
            .unwrap();

        let (mut parts, _) = request.into_parts();
        let path_params = HashMap::new();

        let result = create_request_data_with_body(&mut parts, path_params, request_body, OPTIONS_ALL)
            .await
            .unwrap();

        assert_eq!(result.method(), "POST");
        assert_eq!(result.json(), Ok(&json!({"key": "value"})));
        assert_eq!(result.body().as_ref(), br#"{"key":"value"}"#);
    }

    #[tokio::test]
    async fn test_create_request_data_with_body_with_query_params() {
        let request_body = Body::from("test");
        let request = axum::http::request::Request::builder()
            .method(Method::POST)
            .uri("/test?foo=bar&baz=qux")
            .body(Body::empty())
            .unwrap();

        let (mut parts, _) = request.into_parts();
        let path_params = HashMap::new();

        let result = create_request_data_with_body(&mut parts, path_params, request_body, OPTIONS_ALL)
            .await
            .unwrap();

        assert_eq!(*result.query(), json!({"foo": "bar", "baz": "qux"}));
    }

    #[tokio::test]
    async fn test_create_request_data_with_body_with_headers() {
        let request_body = Body::from("test");
        let request = axum::http::request::Request::builder()
            .method(Method::POST)
            .uri("/test")
            .header("content-type", "application/json")
            .header("x-request-id", "req123")
            .body(Body::empty())
            .unwrap();

        let (mut parts, _) = request.into_parts();
        let path_params = HashMap::new();

        let result = create_request_data_with_body(&mut parts, path_params, request_body, OPTIONS_ALL)
            .await
            .unwrap();

        assert_eq!(
            result.header("content-type"),
            Some(&HeaderValue::from_static("application/json"))
        );
        assert_eq!(result.header("x-request-id"), Some(&HeaderValue::from_static("req123")));
    }

    #[tokio::test]
    async fn test_create_request_data_with_body_with_cookies() {
        let request_body = Body::from("test");
        let request = axum::http::request::Request::builder()
            .method(Method::POST)
            .uri("/test")
            .header("cookie", "session=xyz; user=123")
            .body(Body::empty())
            .unwrap();

        let (mut parts, _) = request.into_parts();
        let path_params = HashMap::new();

        let result = create_request_data_with_body(&mut parts, path_params, request_body, OPTIONS_ALL)
            .await
            .unwrap();

        assert_eq!(result.cookie("session"), Some("xyz"));
        assert_eq!(result.cookie("user"), Some("123"));
    }

    #[tokio::test]
    async fn test_create_request_data_with_body_large_payload() {
        let large_json = json!({
            "data": (0..100).map(|i| json!({"id": i, "value": format!("item-{}", i)})).collect::<Vec<_>>()
        });
        let json_str = serde_json::to_string(&large_json).unwrap();
        let request_body = Body::from(json_str.clone());

        let request = axum::http::request::Request::builder()
            .method(Method::POST)
            .uri("/test")
            .body(Body::empty())
            .unwrap();

        let (mut parts, _) = request.into_parts();
        let path_params = HashMap::new();

        let result = create_request_data_with_body(&mut parts, path_params, request_body, OPTIONS_ALL)
            .await
            .unwrap();

        assert!(!result.body().is_empty());
        assert_eq!(result.body().as_ref(), json_str.as_bytes());
    }

    #[tokio::test]
    async fn test_create_request_data_with_body_preserves_all_fields() {
        let request_body = Body::from("request data");
        let request = axum::http::request::Request::builder()
            .method(Method::PUT)
            .uri("/users/42?action=update")
            .header("authorization", "Bearer token")
            .header("cookie", "session=abc")
            .body(Body::empty())
            .unwrap();

        let (mut parts, _) = request.into_parts();
        let mut path_params = HashMap::new();
        path_params.insert("user_id".to_string(), "42".to_string());

        let result = create_request_data_with_body(&mut parts, path_params, request_body, OPTIONS_ALL)
            .await
            .unwrap();

        assert_eq!(result.method(), "PUT");
        assert_eq!(result.path(), "/users/42");
        assert_eq!(result.path_params().get("user_id"), Some(&"42".to_string()));
        assert_eq!(*result.query(), json!({"action": "update"}));
        assert!(result.headers().contains_key("authorization"));
        assert!(result.cookies().contains_key("session"));
        assert!(!result.body().is_empty());
    }

    #[test]
    fn test_arc_wrapping_for_cheap_cloning() {
        let uri: Uri = "/test".parse().unwrap();
        let method = Method::GET;
        let mut headers = HeaderMap::new();
        headers.insert(axum::http::header::COOKIE, HeaderValue::from_static("session=abc"));
        let mut path_params = HashMap::new();
        path_params.insert("id".to_string(), "1".to_string());

        let request_data = without_body_at(&uri, &method, &headers, path_params.clone(), OPTIONS_ALL);

        let cloned = request_data.clone();

        assert!(std::ptr::eq(request_data.path_params(), cloned.path_params()));
        assert!(std::ptr::eq(request_data.headers(), cloned.headers()));
        assert!(std::ptr::eq(request_data.cookies(), cloned.cookies()));
        assert!(std::ptr::eq(request_data.raw_query(), cloned.raw_query()));
    }

    #[tokio::test]
    async fn a_body_that_the_middleware_read_is_taken_out_of_the_extensions() {
        let (mut parts, _) = axum::http::Request::new(Body::empty()).into_parts();
        parts.extensions.insert(PreReadBody(Bytes::from_static(b"{\"id\": 1}")));
        parts.extensions.insert(PreParsedJson(json!({"id": 1})));

        let result = create_request_data_with_body(&mut parts, HashMap::new(), Body::empty(), OPTIONS_ALL)
            .await
            .unwrap();

        assert_eq!(result.body().as_ref(), b"{\"id\": 1}");
        assert_eq!(result.json(), Ok(&json!({"id": 1})));
        assert!(parts.extensions.get::<PreParsedJson>().is_none());
        assert!(result.extensions().get::<PreReadBody>().is_none());
    }

    #[test]
    fn the_peer_address_and_the_request_id_come_from_the_extensions() {
        let mut request = axum::extract::Request::new(Body::empty());
        let addr = SocketAddr::from(([127, 0, 0, 1], 4000));
        request.extensions_mut().insert(ConnectInfo(addr));
        request
            .extensions_mut()
            .insert(RequestId::new(HeaderValue::from_static("req-1")));

        let result = create_request_data_without_body(&request, HashMap::new(), OPTIONS_ALL);

        assert_eq!(result.remote_addr(), Some(addr));
        assert_eq!(result.request_id(), Some("req-1"));
    }

    #[tokio::test]
    async fn create_request_data_with_body_rejects_a_body_over_the_limit() {
        let options = ExtractionOptions {
            max_body_size: Some(4),
            ..OPTIONS_ALL
        };
        let parts = |declared_length: Option<usize>| {
            let mut request = axum::http::Request::new(());
            if let Some(length) = declared_length {
                request
                    .headers_mut()
                    .insert("content-length", HeaderValue::from(length));
            }
            request.into_parts().0
        };

        for (declared_length, sent) in [(None, "12345"), (Some(5), "12345"), (Some(5), "")] {
            let error =
                create_request_data_with_body(&mut parts(declared_length), HashMap::new(), Body::from(sent), options)
                    .await
                    .unwrap_err();
            assert!(
                matches!(error, Error::PayloadTooLarge { limit: 4 }),
                "{declared_length:?}: {error}"
            );
        }

        let request = create_request_data_with_body(&mut parts(Some(4)), HashMap::new(), Body::from("1234"), options)
            .await
            .unwrap();
        assert_eq!(request.body().as_ref(), b"1234");
    }

    #[tokio::test]
    async fn create_request_data_with_body_returns_bad_request_when_body_stream_errors() {
        let request = axum::http::Request::builder()
            .method(Method::POST)
            .uri("/path")
            .body(Body::empty())
            .unwrap();
        let (mut parts, _) = request.into_parts();

        let stream = stream::once(async move {
            Err::<bytes::Bytes, std::io::Error>(std::io::Error::new(std::io::ErrorKind::Other, "boom"))
        });
        let body = Body::from_stream(stream);

        let err = create_request_data_with_body(&mut parts, HashMap::new(), body, OPTIONS_ALL)
            .await
            .unwrap_err();
        assert_eq!(err.code().as_str(), "bad_request");
        assert!(matches!(err, Error::BadRequest { detail } if detail.contains("Failed to read body:")));
    }
}
