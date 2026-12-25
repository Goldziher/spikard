#![allow(clippy::pedantic, clippy::nursery, clippy::all)]
//! Integration tests for Dependency Injection system
//!
//! These tests verify that the DI system integrates correctly with the HTTP handler pipeline.
//! More complex DI features (factories, dependencies, cleanup) are tested in unit tests.

mod common;

use axum::http::{Method, StatusCode, Uri};
use bytes::Bytes;
use spikard_core::di::{DependencyContainer, DependencyError, ValueDependency};
use spikard_http::{
    DependencyInjectingHandler, Error, Handler, HandlerResult, HttpResponse, RequestData, ResponseBody,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Test handler that accesses injected dependencies
struct DependencyAccessHandler {
    dependency_name: String,
}

impl Handler for DependencyAccessHandler {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        let dependency_name = self.dependency_name.clone();

        Box::pin(async move {
            if let Some(deps) = request_data.dependencies() {
                if let Some(value) = deps.get::<String>(&dependency_name) {
                    Ok(HttpResponse::text(format!("Dependency value: {}", *value)))
                } else {
                    Err(Error::internal(format!("Dependency '{}' not found", dependency_name)))
                }
            } else {
                Err(Error::internal("No dependencies attached"))
            }
        })
    }
}

#[tokio::test]
async fn test_di_value_injection() {
    let mut container = DependencyContainer::new();
    container
        .register(
            "config".to_string(),
            Arc::new(ValueDependency::new("config", "test_config_value".to_string())),
        )
        .unwrap();

    let handler = Arc::new(DependencyAccessHandler {
        dependency_name: "config".to_string(),
    });

    let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["config".to_string()]);

    let request_data = RequestData::builder(Method::GET, Uri::from_static("/"))
        .body(Bytes::new())
        .build();

    let result = di_handler.call(request_data).await;

    let response = match result {
        Ok(r) => r,
        Err(error) => {
            panic!("Expected Ok, got {error:?}");
        }
    };
    assert_eq!(response.status(), StatusCode::OK);

    assert!(
        matches!(response.body(), ResponseBody::Text(body) if body == "Dependency value: test_config_value"),
        "{response:?}"
    );
}

#[tokio::test]
async fn test_di_missing_dependency_error() {
    let container = DependencyContainer::new();

    let handler = Arc::new(DependencyAccessHandler {
        dependency_name: "database".to_string(),
    });

    let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["database".to_string()]);

    let request_data = RequestData::builder(Method::GET, Uri::from_static("/"))
        .body(Bytes::new())
        .build();

    let result = di_handler.call(request_data).await;

    let error = result.expect_err("a missing dependency fails the request");
    assert!(
        matches!(&error, Error::Dependency(DependencyError::NotFound { key }) if key == "database"),
        "{error:?}"
    );
}

#[tokio::test]
async fn test_di_multiple_value_dependencies() {
    let mut container = DependencyContainer::new();

    container
        .register(
            "config".to_string(),
            Arc::new(ValueDependency::new("config", "config_value".to_string())),
        )
        .unwrap();

    container
        .register(
            "cache_url".to_string(),
            Arc::new(ValueDependency::new("cache_url", "redis://localhost".to_string())),
        )
        .unwrap();

    let handler = Arc::new(DependencyAccessHandler {
        dependency_name: "cache_url".to_string(),
    });

    let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["cache_url".to_string()]);

    let request_data = RequestData::builder(Method::GET, Uri::from_static("/"))
        .body(Bytes::new())
        .build();

    let result = di_handler.call(request_data).await;

    let response = match result {
        Ok(r) => r,
        Err(error) => {
            panic!("Expected Ok, got {error:?}");
        }
    };
    assert_eq!(response.status(), StatusCode::OK);

    assert!(
        matches!(response.body(), ResponseBody::Text(body) if body == "Dependency value: redis://localhost"),
        "{response:?}"
    );
}
