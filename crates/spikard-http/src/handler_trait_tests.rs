//! Unit tests for the Handler trait and related functionality
//!
//! These tests verify the Handler trait works correctly and can be implemented
//! by different language bindings without requiring `PyO3` or other FFI dependencies.

#[cfg(test)]
mod tests {
    use crate::handler_trait::{Handler, HandlerResult, RequestData};
    use axum::http::header::CONTENT_TYPE;
    use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
    use bytes::Bytes;
    use serde_json::{Value, json};
    use spikard_core::HttpResponse;
    use std::collections::HashMap;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Arc;

    /// Mock handler for testing - always returns 200 OK with echoed request data
    struct EchoHandler;

    impl Handler for EchoHandler {
        fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async move {
                let response_body = json!({
                    "path_params": request_data.path_params(),
                    "query_params": request_data.query(),
                    "body": request_data.json().unwrap(),
                    "headers_count": request_data.headers().len(),
                    "cookies_count": request_data.cookies().len(),
                    "method": request_data.method().as_str(),
                    "path": request_data.path(),
                });

                Ok(HttpResponse::json(response_body))
            })
        }
    }

    /// Mock handler for testing - always returns errors
    struct ErrorHandler;

    impl Handler for ErrorHandler {
        fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async move { Err(crate::Error::internal("Handler error")) })
        }
    }

    /// Mock handler that checks for specific query parameters
    struct QueryParamHandler {
        required_param: String,
    }

    impl Handler for QueryParamHandler {
        fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            let required = self.required_param.clone();
            Box::pin(async move {
                if request_data.raw_query().contains_key(&required) {
                    Ok(HttpResponse::text("OK"))
                } else {
                    Err(crate::Error::BadRequest {
                        detail: format!("Missing required parameter: {}", required),
                    })
                }
            })
        }
    }

    #[tokio::test]
    async fn test_handler_trait_echo() {
        let handler = Arc::new(EchoHandler);

        let mut path_params = HashMap::new();
        path_params.insert("id".to_string(), "123".to_string());

        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

        let request_data = RequestData::builder(Method::POST, Uri::from_static("/items/123"))
            .path_params(path_params)
            .query(json!({"page": 1}), HashMap::new())
            .headers(headers)
            .json(json!({"test": "data"}))
            .build();

        let result = handler.call(request_data).await;
        assert!(result.is_ok());

        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_handler_trait_error() {
        let handler = Arc::new(ErrorHandler);

        let request_data = RequestData::builder(Method::GET, Uri::from_static("/error"))
            .body(Bytes::new())
            .build();

        let result = handler.call(request_data).await;
        assert!(result.is_err());

        let error = result.unwrap_err();
        assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let source = std::error::Error::source(&error).expect("the error has a source");
        assert_eq!(source.to_string(), "Handler error");
    }

    #[tokio::test]
    async fn test_handler_trait_query_params() {
        let handler = Arc::new(QueryParamHandler {
            required_param: "api_key".to_string(),
        });

        let mut raw_query_params = HashMap::new();
        raw_query_params.insert("api_key".to_string(), vec!["secret123".to_string()]);

        let request_data = RequestData::builder(Method::GET, Uri::from_static("/api/data"))
            .query(json!({"api_key": "secret123"}), raw_query_params.clone())
            .body(Bytes::new())
            .build();

        let result = handler.call(request_data).await;
        assert!(result.is_ok());

        let request_data_no_param = RequestData::builder(Method::GET, Uri::from_static("/api/data"))
            .body(Bytes::new())
            .build();

        let result_err = handler.call(request_data_no_param).await;
        assert!(result_err.is_err());

        let error = result_err.unwrap_err();
        assert_eq!(error.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            error.to_problem().detail.as_deref(),
            Some("Missing required parameter: api_key")
        );
    }

    #[tokio::test]
    async fn test_request_data_serialization() {
        let mut path_params = HashMap::new();
        path_params.insert("user_id".to_string(), "42".to_string());

        let mut raw_query_params = HashMap::new();
        raw_query_params.insert("filter".to_string(), vec!["active".to_string()]);

        let request_data = RequestData::builder(Method::PUT, Uri::from_static("/users/42"))
            .path_params(path_params)
            .query(json!({"filter": "active"}), raw_query_params)
            .json(json!({"name": "test"}))
            .build();

        let json_str = serde_json::to_string(&request_data).unwrap();
        let deserialized: RequestData = serde_json::from_str(&json_str).unwrap();

        assert_eq!(deserialized.method(), "PUT");
        assert_eq!(deserialized.path(), "/users/42");
        assert_eq!(deserialized.path_params().get("user_id").unwrap(), "42");
        assert_eq!(*deserialized.json().unwrap(), json!({"name": "test"}));
    }

    #[test]
    fn test_request_data_default_values() {
        let request_data = RequestData::builder(Method::GET, Uri::from_static("/"))
            .body(Bytes::new())
            .build();

        assert_eq!(request_data.method(), "GET");
        assert_eq!(request_data.path(), "/");
        assert!(request_data.path_params().is_empty());
        assert!(request_data.raw_query().is_empty());
        assert!(request_data.headers().is_empty());
        assert!(request_data.cookies().is_empty());
        assert_eq!(*request_data.json().unwrap(), Value::Null);
        assert_eq!(*request_data.query(), json!({}));
    }

    #[test]
    fn test_handler_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Arc<dyn Handler>>();
    }
}
