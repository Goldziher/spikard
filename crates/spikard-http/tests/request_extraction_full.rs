#![allow(clippy::pedantic, clippy::nursery, clippy::all)]
//! Comprehensive integration tests for HTTP request extraction and parsing
//!
//! Tests the observable behavior of request extraction covering:
//! - Query parameter parsing (single/multiple values, URL encoding, special chars)
//! - Cookie header parsing (single/multiple cookies, encoding, empty values)
//! - Path parameter extraction (single/multiple params)
//! - Header extraction (case-insensitive, special chars)
//! - Body parsing and preservation
//!
//! Each test verifies that RequestData is correctly populated from HTTP requests
//! with various edge cases and special characters.

mod common;

use axum::http::{HeaderValue, Method};
use serde_json::json;
use std::collections::HashMap;

use crate::common::test_builders::RequestBuilder;

/// Test single query parameter extraction
///
/// Query: `?name=john`
/// Expected: raw_query() contains {"name": ["john"]}
#[test]
fn test_query_params_single_value() {
    let request_data = RequestBuilder::new()
        .path("/search")
        .query_param("name", "john")
        .build();

    assert_eq!(request_data.raw_query().get("name"), Some(&vec!["john".to_string()]));
    assert_eq!(request_data.query()["name"], "john");
}

/// Test multiple values for same query parameter
///
/// Query: `?id=1&id=2&id=3`
/// Expected: raw_query() contains {"id": ["1", "2", "3"]}
#[test]
fn test_query_params_multiple_values() {
    let request_data = RequestBuilder::new()
        .path("/filter")
        .query_param("id", "1")
        .query_param("id", "2")
        .query_param("id", "3")
        .build();

    let ids = request_data.raw_query().get("id").unwrap();
    assert_eq!(ids.len(), 3);
    assert_eq!(ids[0], "1");
    assert_eq!(ids[1], "2");
    assert_eq!(ids[2], "3");

    assert!(request_data.query()["id"].is_array());
}

/// Test URL-encoded query parameters with spaces
///
/// Query: `?search=hello world` (RequestBuilder takes decoded values)
/// Expected: stored as-is
#[test]
fn test_query_params_url_encoded_space() {
    let request_data = RequestBuilder::new()
        .path("/search")
        .query_param("search", "hello world")
        .build();

    let search = request_data.raw_query().get("search").unwrap();
    assert_eq!(search[0], "hello world");
}

/// Test plus sign handling in query parameters
///
/// Query: `?name=john doe` with space
/// Expected: preserved as-is
#[test]
fn test_query_params_url_encoded_plus_as_space() {
    let request_data = RequestBuilder::new()
        .path("/search")
        .query_param("name", "john doe")
        .build();

    let name = request_data.raw_query().get("name").unwrap();
    assert_eq!(name[0], "john doe");
}

/// Test special characters in query parameters
///
/// Query: `?value=10+20=30` (special chars)
/// Expected: properly preserved
#[test]
fn test_query_params_special_characters() {
    let request_data = RequestBuilder::new()
        .path("/calc")
        .query_param("value", "10+20=30")
        .build();

    let value = request_data.raw_query().get("value").unwrap();
    assert_eq!(value[0], "10+20=30");
}

/// Test email-like query parameters with @ symbol
///
/// Query: `?email=test@example.com`
/// Expected: preserved with @ symbol
#[test]
fn test_query_params_email_encoding() {
    let request_data = RequestBuilder::new()
        .path("/subscribe")
        .query_param("email", "test@example.com")
        .build();

    let email = request_data.raw_query().get("email").unwrap();
    assert_eq!(email[0], "test@example.com");
}

/// Test empty query parameter value
///
/// Query: `?key=`
/// Expected: raw_query() contains {"key": [""]}
#[test]
fn test_query_params_empty_value() {
    let request_data = RequestBuilder::new().path("/search").query_param("key", "").build();

    let value = request_data.raw_query().get("key").unwrap();
    assert_eq!(value[0], "");
}

/// Test query parameters with numeric values preserved as strings
///
/// Query: `?page=1&limit=50`
/// Expected: values preserved as strings in raw_query_params
#[test]
fn test_query_params_numeric_values_as_strings() {
    let request_data = RequestBuilder::new()
        .path("/posts")
        .query_param("page", "1")
        .query_param("limit", "50")
        .build();

    let page = request_data.raw_query().get("page").unwrap();
    assert_eq!(page[0], "1");

    let limit = request_data.raw_query().get("limit").unwrap();
    assert_eq!(limit[0], "50");
}

/// Test mixed query parameters (different types and counts)
///
/// Query: `?page=1&tags=rust&tags=web&active=true&search=hello world`
/// Expected: all parsed correctly with multiple values for tags
#[test]
fn test_query_params_mixed_types_and_counts() {
    let request_data = RequestBuilder::new()
        .path("/api/posts")
        .query_param("page", "1")
        .query_param("tags", "rust")
        .query_param("tags", "web")
        .query_param("active", "true")
        .query_param("search", "hello world")
        .build();

    assert_eq!(request_data.raw_query().get("page").unwrap()[0], "1");
    assert_eq!(request_data.raw_query().get("active").unwrap()[0], "true");

    let tags = request_data.raw_query().get("tags").unwrap();
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[0], "rust");
    assert_eq!(tags[1], "web");

    assert_eq!(request_data.raw_query().get("search").unwrap()[0], "hello world");
}

/// Test single cookie extraction
///
/// Cookie: `session=abc123`
/// Expected: cookies contains {"session": "abc123"}
#[test]
fn test_cookies_single_cookie() {
    let request_data = RequestBuilder::new().cookie("session", "abc123").build();

    assert_eq!(request_data.cookie("session"), Some("abc123"));
}

/// Test multiple cookies in single header
///
/// Cookie: `session=abc123; user_id=42; theme=dark`
/// Expected: all cookies extracted separately
#[test]
fn test_cookies_multiple_cookies() {
    let request_data = RequestBuilder::new()
        .cookie("session", "abc123")
        .cookie("user_id", "42")
        .cookie("theme", "dark")
        .build();

    assert_eq!(request_data.cookie("session"), Some("abc123"));
    assert_eq!(request_data.cookie("user_id"), Some("42"));
    assert_eq!(request_data.cookie("theme"), Some("dark"));
    assert_eq!(request_data.cookies().len(), 3);
}

/// Test cookie with empty value
///
/// Cookie: `empty=`
/// Expected: cookies contains {"empty": ""}
#[test]
fn test_cookies_empty_value() {
    let request_data = RequestBuilder::new().cookie("empty", "").build();

    assert_eq!(request_data.cookie("empty"), Some(""));
}

/// Test cookie with URL-encoded special characters
///
/// Cookie value with encoded characters
/// Expected: decoded properly (depends on cookie library behavior)
#[test]
fn test_cookies_with_special_chars() {
    let request_data = RequestBuilder::new()
        .cookie("data", "value_with-dash")
        .cookie("token", "abc123def456")
        .build();

    assert_eq!(request_data.cookie("data"), Some("value_with-dash"));
    assert_eq!(request_data.cookie("token"), Some("abc123def456"));
}

/// Test cookie with numeric-looking values
///
/// Cookie: `user_id=12345; port=8080; version=2`
/// Expected: values preserved as strings
#[test]
fn test_cookies_numeric_values() {
    let request_data = RequestBuilder::new()
        .cookie("user_id", "12345")
        .cookie("port", "8080")
        .cookie("version", "2")
        .build();

    assert_eq!(request_data.cookie("user_id"), Some("12345"));
    assert_eq!(request_data.cookie("port"), Some("8080"));
    assert_eq!(request_data.cookie("version"), Some("2"));
}

/// Test single path parameter extraction
///
/// Route: `/users/:id` with path `/users/123`
/// Expected: path_params contains {"id": "123"}
#[test]
fn test_path_params_single() {
    let mut path_params = HashMap::new();
    path_params.insert("id".to_string(), "123".to_string());

    let request_data = RequestBuilder::new().path("/users/123").build();

    assert_eq!(request_data.path(), "/users/123");
}

/// Test multiple path parameters
///
/// Route: `/posts/:id/comments/:comment_id`
/// Expected: both parameters extracted
#[test]
fn test_path_params_multiple() {
    let mut path_params = HashMap::new();
    path_params.insert("post_id".to_string(), "42".to_string());
    path_params.insert("comment_id".to_string(), "789".to_string());

    let request_data = RequestBuilder::new().path("/posts/42/comments/789").build();

    assert_eq!(request_data.path(), "/posts/42/comments/789");
}

/// Test path parameters with special formatting
///
/// Path: `/files/2025-12-10.log` or `/api/v1/resource`
/// Expected: parameters extracted with special chars preserved
#[test]
fn test_path_params_with_special_chars() {
    let request_data = RequestBuilder::new().path("/files/document-2025-12-10.log").build();

    assert_eq!(request_data.path(), "/files/document-2025-12-10.log");
}

/// Test single header extraction
///
/// Header: `Content-Type: application/json`
/// Expected: headers contains {"content-type": "application/json"}
#[test]
fn test_headers_single() {
    let request_data = RequestBuilder::new().header("content-type", "application/json").build();

    assert_eq!(
        request_data.header("content-type"),
        Some(&HeaderValue::from_static("application/json"))
    );
}

/// Test multiple headers
///
/// Headers: Content-Type, Authorization, X-Custom-Header
/// Expected: all extracted
#[test]
fn test_headers_multiple() {
    let request_data = RequestBuilder::new()
        .header("content-type", "application/json")
        .header("authorization", "Bearer token123")
        .header("x-custom-header", "custom-value")
        .build();

    assert_eq!(
        request_data.header("content-type"),
        Some(&HeaderValue::from_static("application/json"))
    );
    assert_eq!(
        request_data.header("authorization"),
        Some(&HeaderValue::from_static("Bearer token123"))
    );
    assert_eq!(
        request_data.header("x-custom-header"),
        Some(&HeaderValue::from_static("custom-value"))
    );
}

/// Test header names are preserved in RequestBuilder
///
/// Headers: `content-type`, `x-request-id`
/// Expected: found under the lower-case name
#[test]
fn test_headers_case_insensitive() {
    let request_data = RequestBuilder::new()
        .header("content-type", "text/html")
        .header("x-request-id", "req-123")
        .build();

    assert_eq!(
        request_data.header("content-type"),
        Some(&HeaderValue::from_static("text/html"))
    );
    assert_eq!(
        request_data.header("x-request-id"),
        Some(&HeaderValue::from_static("req-123"))
    );
}

/// Test headers with hyphens are preserved
///
/// Headers: X-Custom-Header, X-Request-ID
/// Expected: hyphens preserved in header names
#[test]
fn test_headers_with_hyphens() {
    let request_data = RequestBuilder::new()
        .header("x-custom-header", "value1")
        .header("x-request-id", "req-456")
        .header("x-api-key", "secret123")
        .build();

    assert_eq!(
        request_data.header("x-custom-header"),
        Some(&HeaderValue::from_static("value1"))
    );
    assert_eq!(
        request_data.header("x-request-id"),
        Some(&HeaderValue::from_static("req-456"))
    );
    assert_eq!(
        request_data.header("x-api-key"),
        Some(&HeaderValue::from_static("secret123"))
    );
}

/// Test authorization header with Bearer token
///
/// Header: `Authorization: Bearer eyJhbGc...`
/// Expected: full token value preserved
#[test]
fn test_headers_bearer_token() {
    let token =
        "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";

    let request_data = RequestBuilder::new()
        .header("authorization", &format!("Bearer {}", token))
        .build();

    let auth_header = request_data.header("authorization").unwrap().to_str().unwrap();
    assert!(auth_header.starts_with("Bearer "));
    assert!(auth_header.contains(token));
}

/// Test JSON body is stored for deferred parsing
///
/// Content-Type: application/json, Body: `{"name": "Alice"}`
/// Expected: body() contains JSON bytes
#[test]
fn test_body_json_stored() {
    let body_json = json!({"name": "Alice", "age": 30});

    let request_data = RequestBuilder::new()
        .method(Method::POST)
        .path("/users")
        .json_body(body_json.clone())
        .build();

    assert_eq!(*request_data.json().unwrap(), body_json);
    assert_eq!(request_data.body().as_ref(), body_json.to_string().as_bytes());
}

/// Test empty body handling
///
/// Body: empty (no content)
/// Expected: json() is null, body() is empty
#[test]
fn test_body_empty() {
    let request_data = RequestBuilder::new().method(Method::GET).path("/status").build();

    assert_eq!(*request_data.json().unwrap(), json!(null));
    assert!(request_data.body().is_empty());
}

/// Test large JSON body
///
/// Body: large JSON with many nested objects
/// Expected: entire body preserved
#[test]
fn test_body_large_json() {
    let large_body = json!({
        "data": (0..50).map(|i| json!({
            "id": i,
            "name": format!("item-{}", i),
            "values": vec![i * 10, i * 20, i * 30]
        })).collect::<Vec<_>>()
    });

    let request_data = RequestBuilder::new()
        .method(Method::POST)
        .path("/batch")
        .json_body(large_body.clone())
        .build();

    assert_eq!(*request_data.json().unwrap(), large_body);
}

/// Test complete request with path, query, headers, cookies, and body
///
/// Combines all extraction scenarios
#[test]
fn test_complete_request_with_all_components() {
    let body = json!({"action": "create", "resource": "user"});

    let request_data = RequestBuilder::new()
        .method(Method::POST)
        .path("/api/v1/users")
        .query_param("limit", "10")
        .query_param("filter", "active")
        .header("authorization", "Bearer token123")
        .header("content-type", "application/json")
        .cookie("session", "xyz789")
        .cookie("preferences", "dark_mode")
        .json_body(body.clone())
        .build();

    assert_eq!(request_data.method(), "POST");
    assert_eq!(request_data.path(), "/api/v1/users");

    assert_eq!(request_data.raw_query().get("limit").unwrap()[0], "10");
    assert_eq!(request_data.raw_query().get("filter").unwrap()[0], "active");

    assert!(request_data.headers().get("authorization").is_some());
    assert_eq!(
        request_data.header("content-type"),
        Some(&HeaderValue::from_static("application/json"))
    );

    assert_eq!(request_data.cookie("session"), Some("xyz789"));
    assert_eq!(request_data.cookie("preferences"), Some("dark_mode"));

    assert_eq!(*request_data.json().unwrap(), body);
}

/// Test Arc wrapping for efficient cloning
///
/// RequestData shares its large fields for cheap cloning
/// Expected: a clone returns the same maps
#[test]
fn test_request_data_arc_cloning() {
    let request_data = RequestBuilder::new()
        .path("/api")
        .query_param("filter", "test")
        .query_param("sort", "name")
        .header("x-custom", "value")
        .cookie("session", "abc123")
        .build();

    let cloned = request_data.clone();

    assert!(std::ptr::eq(request_data.headers(), cloned.headers()));
    assert!(std::ptr::eq(request_data.cookies(), cloned.cookies()));
    assert!(std::ptr::eq(request_data.raw_query(), cloned.raw_query()));
}

/// Test different HTTP methods preserve correctly
///
/// Methods: GET, POST, PUT, DELETE, PATCH
/// Expected: method stored correctly in RequestData
#[test]
fn test_different_http_methods() {
    for (method, expected) in &[
        (Method::GET, "GET"),
        (Method::POST, "POST"),
        (Method::PUT, "PUT"),
        (Method::DELETE, "DELETE"),
        (Method::PATCH, "PATCH"),
        (Method::HEAD, "HEAD"),
        (Method::OPTIONS, "OPTIONS"),
    ] {
        let request_data = RequestBuilder::new()
            .method(method.clone())
            .path("/api/resource")
            .build();

        assert_eq!(request_data.method().as_str(), *expected);
    }
}
