#![allow(clippy::pedantic, clippy::nursery, clippy::all)]
//! Tests for ServerConfig builder with dependency injection

mod common;

mod di_builder_tests {
    use spikard_core::di::{DependencyContainer, DependencyError, ResolvedDependencies, ValueDependency};
    use spikard_http::{ConfigError, ServerConfig};
    use std::sync::Arc;

    async fn resolve(container: &DependencyContainer, keys: &[&str]) -> ResolvedDependencies {
        let keys: Vec<String> = keys.iter().map(|key| (*key).to_string()).collect();
        let request = axum::http::Request::new(());
        container
            .resolve_for_handler(&keys, &request, &spikard_core::RequestData::default())
            .await
            .expect("dependencies should resolve")
    }

    #[tokio::test]
    async fn cloned_builder_keeps_earlier_dependencies() {
        let builder = ServerConfig::builder().provide_value("first", 1i32);
        let snapshot = builder.clone();

        let config = builder
            .provide_value("second", 2i32)
            .build()
            .expect("config should build");
        let container = config.di_container.expect("dependencies are registered");
        assert_eq!(container.keys(), ["first", "second"]);

        let resolved = resolve(&container, &["first", "second"]).await;
        assert_eq!(resolved.get::<i32>("first").as_deref(), Some(&1));
        assert_eq!(resolved.get::<i32>("second").as_deref(), Some(&2));

        let snapshot = snapshot.build().expect("snapshot should build");
        let container = snapshot.di_container.expect("dependencies are registered");
        assert_eq!(container.keys(), ["first"]);
    }

    #[test]
    fn duplicate_key_is_a_build_error() {
        let with_key = || ServerConfig::builder().provide_value("taken", 1i32);
        let builders = [
            ("provide_value", with_key().provide_value("taken", 2i32)),
            (
                "provide_factory",
                with_key().provide_factory("taken", |_resolved| async { Ok(2i32) }),
            ),
            (
                "provide",
                with_key().provide(Arc::new(ValueDependency::new("taken", 2i32))),
            ),
        ];

        for (method, builder) in builders {
            let error = builder.build().expect_err(method);

            assert_eq!(error.to_string(), "Duplicate dependency key: taken", "{method}");
            assert!(
                matches!(&error, ConfigError::Dependency(DependencyError::DuplicateKey { key }) if key == "taken"),
                "{method}: {error:?}"
            );
        }
    }

    #[test]
    fn build_returns_the_first_registration_error() {
        let error = ServerConfig::builder()
            .provide_value("a", 1i32)
            .provide_value("b", 1i32)
            .provide_value("b", 2i32)
            .provide_value("a", 2i32)
            .clone()
            .build()
            .expect_err("two keys are registered twice");

        assert_eq!(error.to_string(), "Duplicate dependency key: b");
    }

    #[test]
    fn test_builder_basic() {
        let config = ServerConfig::builder()
            .port(3000)
            .host("0.0.0.0")
            .build()
            .expect("config should build");

        assert_eq!(config.port, 3000);
        assert_eq!(config.host, "0.0.0.0");
    }

    #[test]
    fn test_provide_value() {
        let config = ServerConfig::builder()
            .provide_value("test", "value".to_string())
            .build()
            .expect("config should build");

        assert!(config.di_container.is_some());
        let container = config.di_container.unwrap();

        assert!(Arc::strong_count(&container) >= 1);
    }

    #[test]
    fn test_provide_multiple_values() {
        let config = ServerConfig::builder()
            .provide_value("val1", 1)
            .provide_value("val2", 2)
            .provide_value("val3", "three".to_string())
            .build()
            .expect("config should build");

        assert!(config.di_container.is_some());
    }

    #[test]
    fn test_provide_factory() {
        let config = ServerConfig::builder()
            .provide_factory("counter", |_resolved| async { Ok(42) })
            .build()
            .expect("config should build");

        assert!(config.di_container.is_some());
    }

    #[test]
    fn test_provide_value_and_factory() {
        let config = ServerConfig::builder()
            .provide_value("base_value", 10)
            .provide_factory("computed", |_resolved| async { Ok(100) })
            .build()
            .expect("config should build");

        assert!(config.di_container.is_some());
    }

    #[test]
    fn test_provide_custom_dependency() {
        let dep = ValueDependency::new("custom", "value".to_string());

        let config = ServerConfig::builder()
            .provide(Arc::new(dep))
            .build()
            .expect("config should build");

        assert!(config.di_container.is_some());
    }

    #[test]
    fn test_builder_chaining() {
        let config = ServerConfig::builder()
            .port(8080)
            .host("localhost")
            .enable_request_id(false)
            .provide_value("app_name", "TestApp".to_string())
            .provide_value("version", "1.0.0".to_string())
            .build()
            .expect("config should build");

        assert_eq!(config.port, 8080);
        assert_eq!(config.host, "localhost");
        assert!(!config.enable_request_id);
        assert!(config.di_container.is_some());
    }

    #[test]
    fn test_builder_with_all_options() {
        use spikard_http::{BackgroundTaskConfig, CompressionConfig, RateLimitConfig};

        let config = ServerConfig::builder()
            .port(9000)
            .host("127.0.0.1")
            .workers(4)
            .enable_request_id(true)
            .max_body_size(Some(5 * 1024 * 1024))
            .request_timeout(Some(60))
            .compression(Some(CompressionConfig::default()))
            .rate_limit(Some(RateLimitConfig::default()))
            .graceful_shutdown(true)
            .shutdown_timeout(30)
            .background_tasks(BackgroundTaskConfig::default())
            .provide_value("config_value", "test".to_string())
            .build()
            .expect("config should build");

        assert_eq!(config.port, 9000);
        assert_eq!(config.host, "127.0.0.1");
        assert_eq!(config.workers, 4);
        assert!(config.enable_request_id);
        assert_eq!(config.max_body_size, Some(5 * 1024 * 1024));
        assert_eq!(config.request_timeout, Some(60));
        assert!(config.compression.is_some());
        assert!(config.rate_limit.is_some());
        assert!(config.graceful_shutdown);
        assert_eq!(config.shutdown_timeout, 30);
        assert!(config.di_container.is_some());
    }

    #[test]
    fn test_factory_with_dependencies() {
        let config = ServerConfig::builder()
            .provide_value("multiplier", 2)
            .provide_factory("result", |resolved| {
                let multiplier = resolved.get::<i32>("multiplier").map(|v| *v);
                async move {
                    let mult = multiplier.ok_or("multiplier not found")?;
                    Ok(mult * 21)
                }
            })
            .build()
            .expect("config should build");

        assert!(config.di_container.is_some());
    }

    #[test]
    fn test_builder_without_di() {
        let config = ServerConfig::builder()
            .port(3000)
            .host("localhost")
            .build()
            .expect("config should build");

        assert_eq!(config.port, 3000);
        assert_eq!(config.host, "localhost");
        assert!(config.di_container.is_none());
    }

    #[test]
    fn test_multiple_factories() {
        let config = ServerConfig::builder()
            .provide_factory("factory1", |_resolved| async { Ok(1) })
            .provide_factory("factory2", |_resolved| async { Ok(2) })
            .provide_factory("factory3", |_resolved| async { Ok(3) })
            .build()
            .expect("config should build");

        assert!(config.di_container.is_some());
    }

    #[test]
    fn test_mixed_dependencies() {
        let config = ServerConfig::builder()
            .provide_value("static1", "value1".to_string())
            .provide_factory("dynamic1", |_resolved| async { Ok("computed1".to_string()) })
            .provide_value("static2", 42)
            .provide_factory("dynamic2", |_resolved| async { Ok(100) })
            .build()
            .expect("config should build");

        assert!(config.di_container.is_some());
    }

    #[test]
    fn test_type_inference() {
        let config = ServerConfig::builder()
            .provide_value("string", "test")
            .provide_value("number", 42)
            .provide_value("bool", true)
            .provide_value("vec", vec![1, 2, 3])
            .build()
            .expect("config should build");

        assert!(config.di_container.is_some());
    }

    #[test]
    fn test_builder_default() {
        let builder = ServerConfig::builder();
        let config = builder.build().expect("config should build");

        assert_eq!(config.port, 8000);
        assert_eq!(config.host, "127.0.0.1");
        assert_eq!(config.workers, 1);
        assert!(!config.enable_request_id);
        assert_eq!(config.max_body_size, Some(10 * 1024 * 1024));
        assert_eq!(config.request_timeout, None);
        assert!(config.graceful_shutdown);
        assert_eq!(config.shutdown_timeout, 30);
    }

    #[test]
    fn test_builder_override_defaults() {
        let config = ServerConfig::builder()
            .port(9999)
            .enable_request_id(false)
            .max_body_size(None)
            .build()
            .expect("config should build");

        assert_eq!(config.port, 9999);
        assert!(!config.enable_request_id);
        assert_eq!(config.max_body_size, None);
    }

    #[test]
    fn test_provide_with_arc() {
        let shared_value = Arc::new("shared".to_string());

        let config = ServerConfig::builder()
            .provide_value("shared", shared_value.clone())
            .build()
            .expect("config should build");

        assert!(config.di_container.is_some());
        assert_eq!(*shared_value, "shared");
    }
}

/// Integration tests for common test handlers
///
/// These tests verify that the mock handlers in common module work correctly
/// and can be used for testing HTTP server components.
mod common_handler_tests {
    use crate::common::handlers::{EchoHandler, ErrorHandler, JsonHandler, SuccessHandler};
    use axum::body::Body;
    use axum::http::Request;
    use serde_json::json;
    use spikard_http::{Handler, RequestData};
    use std::collections::HashMap;
    use std::sync::Arc;

    fn create_test_request_data() -> RequestData {
        RequestData {
            path_params: Arc::new(HashMap::new()),
            query_params: Arc::new(serde_json::Value::Null),
            validated_params: None,
            raw_query_params: Arc::new(HashMap::new()),
            body: Arc::new(json!({"test": "data"})),
            raw_body: None,
            headers: Arc::new(HashMap::new()),
            cookies: Arc::new(HashMap::new()),
            method: "GET".to_string(),
            path: "/test".to_string(),
            dependencies: None,
        }
    }

    #[tokio::test]
    async fn test_success_handler_integration() {
        let handler = SuccessHandler;
        let request = Request::builder().body(Body::empty()).unwrap();
        let request_data = create_test_request_data();

        let result = handler.call(request, request_data).await;
        assert!(result.is_ok(), "SuccessHandler should return Ok response");
    }

    #[tokio::test]
    async fn test_error_handler_integration() {
        let handler = ErrorHandler;
        let request = Request::builder().body(Body::empty()).unwrap();
        let request_data = create_test_request_data();

        let result = handler.call(request, request_data).await;
        assert!(result.is_err(), "ErrorHandler should return Err response");
    }

    #[tokio::test]
    async fn test_echo_handler_integration() {
        let handler = EchoHandler;
        let request = Request::builder().body(Body::empty()).unwrap();
        let request_data = create_test_request_data();

        let result = handler.call(request, request_data).await;
        assert!(result.is_ok(), "EchoHandler should return Ok response");
    }

    #[tokio::test]
    async fn test_json_handler_ok_integration() {
        let body = json!({"status": "ok", "data": [1, 2, 3]});
        let handler = JsonHandler::ok(body);
        let request = Request::builder().body(Body::empty()).unwrap();
        let request_data = create_test_request_data();

        let result = handler.call(request, request_data).await;
        assert!(result.is_ok(), "JsonHandler::ok should return Ok response");
    }

    #[tokio::test]
    async fn test_json_handler_created_integration() {
        let body = json!({"id": 123, "created": true});
        let handler = JsonHandler::created(body);
        let request = Request::builder().body(Body::empty()).unwrap();
        let request_data = create_test_request_data();

        let result = handler.call(request, request_data).await;
        assert!(result.is_ok(), "JsonHandler::created should return Ok response");
    }
}

mod runtime_builder_tests {
    use spikard_http::{ServerConfig, build_server_runtime};
    use tokio::runtime::RuntimeFlavor;

    #[test]
    fn build_server_runtime_uses_current_thread_for_single_worker() {
        let config = ServerConfig::builder().workers(1).build().expect("config should build");
        let runtime = build_server_runtime(&config).expect("runtime should build");

        assert_eq!(runtime.handle().runtime_flavor(), RuntimeFlavor::CurrentThread);
    }

    #[test]
    fn build_server_runtime_uses_multi_thread_for_multiple_workers() {
        let config = ServerConfig::builder().workers(4).build().expect("config should build");
        let runtime = build_server_runtime(&config).expect("runtime should build");

        assert_eq!(runtime.handle().runtime_flavor(), RuntimeFlavor::MultiThread);
    }
}
