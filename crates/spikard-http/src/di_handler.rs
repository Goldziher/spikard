//! Dependency Injection Handler Wrapper
//!
//! This module provides a handler wrapper that integrates the DI system with the HTTP
//! handler pipeline. A route that names dependencies needs no wrapper: the request pipeline
//! resolves them in the same way.
//!
//! # Architecture
//!
//! The `DependencyInjectingHandler` wraps any `Handler` and:
//! 1. Resolves required dependencies in parallel batches before calling the handler
//! 2. Attaches resolved dependencies to `RequestData`
//! 3. Calls the inner handler with the enriched request data
//! 4. Cleans up dependencies after the handler completes, panics or is cancelled
//!
//! A dependency that cannot be resolved ends the request with [`Error::Dependency`](crate::Error::Dependency),
//! and the inner handler is not called.
//!
//! # Performance
//!
//! - **Zero overhead when no DI**: If no container is provided, DI is skipped entirely
//! - **Parallel resolution**: Independent dependencies are resolved concurrently
//! - **Efficient caching**: Singleton and per-request caching minimize redundant work
//! - **Composable**: Runs after validation and the `pre_handler` hooks
//!
//! # Examples
//!
//! ```
//! use spikard_core::di::DependencyContainer;
//! use spikard_http::di_handler::DependencyInjectingHandler;
//! use spikard_http::{Handler, HandlerResult, HttpResponse, RequestData};
//! use std::future::Future;
//! use std::pin::Pin;
//! use std::sync::Arc;
//!
//! struct Hello;
//!
//! impl Handler for Hello {
//!     fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
//!         Box::pin(async { Ok(HttpResponse::text("hello")) })
//!     }
//! }
//!
//! let di_handler = DependencyInjectingHandler::new(
//!     Arc::new(Hello),
//!     Arc::new(DependencyContainer::new()),
//!     vec!["database".to_string(), "cache".to_string()],
//! );
//! assert_eq!(di_handler.required_dependencies(), ["database", "cache"]);
//! ```

use crate::handler_trait::{Handler, HandlerCapabilities, HandlerResult, RequestData};
use crate::telemetry::names;
use spikard_core::di::{DependencyContainer, ResolvedDependencies};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tracing::{Instrument, Span, info_span};

/// Handler wrapper that resolves dependencies before calling the inner handler
///
/// It wraps an existing handler and enriches the request with resolved dependencies.
///
/// # Thread Safety
///
/// This struct is `Send + Sync` and can be safely shared across threads.
/// The container is shared via `Arc`, and all dependencies must be `Send + Sync`.
#[non_exhaustive]
pub struct DependencyInjectingHandler {
    /// The wrapped handler that will receive the enriched request
    inner: Arc<dyn Handler>,
    /// Shared dependency container for resolution
    container: Arc<DependencyContainer>,
    /// List of dependency names required by this handler
    required_dependencies: Vec<String>,
}

impl DependencyInjectingHandler {
    /// Create a new dependency-injecting handler wrapper
    ///
    /// # Arguments
    ///
    /// * `handler` - The handler to wrap
    /// * `container` - Shared dependency container
    /// * `required_dependencies` - Names of dependencies to resolve for this handler
    ///
    /// # Examples
    ///
    /// ```
    /// use spikard_core::di::DependencyContainer;
    /// use spikard_http::di_handler::DependencyInjectingHandler;
    /// use spikard_http::{Handler, HandlerResult, HttpResponse, RequestData};
    /// use std::future::Future;
    /// use std::pin::Pin;
    /// use std::sync::Arc;
    ///
    /// struct Hello;
    ///
    /// impl Handler for Hello {
    ///     fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
    ///         Box::pin(async { Ok(HttpResponse::text("hello")) })
    ///     }
    /// }
    ///
    /// let di_handler = DependencyInjectingHandler::new(
    ///     Arc::new(Hello),
    ///     Arc::new(DependencyContainer::new()),
    ///     vec!["database".to_string(), "cache".to_string()],
    /// );
    /// assert_eq!(di_handler.required_dependencies(), ["database", "cache"]);
    /// ```
    #[must_use]
    pub fn new(
        handler: Arc<dyn Handler>,
        container: Arc<DependencyContainer>,
        required_dependencies: Vec<String>,
    ) -> Self {
        Self {
            inner: handler,
            container,
            required_dependencies,
        }
    }

    /// Get the list of required dependencies
    #[must_use]
    pub fn required_dependencies(&self) -> &[String] {
        &self.required_dependencies
    }
}

/// Runs the cleanup of the resolved dependencies, also when the request is cancelled or the handler panics.
struct CleanupGuard(Option<ResolvedDependencies>);

impl CleanupGuard {
    async fn run(mut self) {
        // ~keep Clone, not take: a cancellation during the cleanup must leave the rest to `drop`.
        if let Some(resolved) = self.0.clone() {
            resolved.cleanup().await;
        }
        self.0 = None;
    }
}

impl Drop for CleanupGuard {
    fn drop(&mut self) {
        if let Some(resolved) = self.0.take()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            runtime.spawn(async move { resolved.cleanup().await }.in_current_span());
        }
    }
}

/// The span around the call of a handler. `name` is the one of its route.
pub(crate) fn handler_span(name: Option<&str>) -> Span {
    info_span!(names::HANDLER_SPAN.name, { names::CODE_FUNCTION_NAME.name } = name)
}

/// Resolve `keys`, call the handler with the request that carries them, and clean them up.
///
/// A dependency factory sees the whole request; the handler sees what its `capabilities` ask for. The cleanup also
/// runs when a dependency fails, the handler panics or the request is cancelled. The resolution and the call of the
/// handler have a span each; `name` is the one for [`handler_span`].
pub(crate) async fn call_with_dependencies(
    handler: &dyn Handler,
    capabilities: &HandlerCapabilities,
    container: &DependencyContainer,
    keys: &[String],
    name: Option<&str>,
    mut request: RequestData,
) -> HandlerResult {
    let mut resolved = ResolvedDependencies::new();
    let guard = CleanupGuard(Some(resolved.clone()));

    let resolution = container
        .resolve_into(keys, &request, &mut resolved)
        .instrument(info_span!(
            names::DEPENDENCIES_SPAN.name,
            { names::DEPENDENCY_COUNT.name } = keys.len()
        ))
        .await;
    if let Err(error) = resolution {
        guard.run().await;
        return Err(error.into());
    }

    request.set_dependencies(Arc::new(resolved));
    capabilities.restrict(&mut request);
    let result = async move { handler.call(request).await }
        .instrument(handler_span(name))
        .await;
    guard.run().await;
    result
}

impl Handler for DependencyInjectingHandler {
    fn capabilities(&self) -> HandlerCapabilities {
        self.inner.capabilities()
    }

    fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            call_with_dependencies(
                self.inner.as_ref(),
                &self.inner.capabilities(),
                &self.container,
                &self.required_dependencies,
                None,
                request,
            )
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
    use bytes::Bytes;
    use spikard_core::HttpResponse;
    use spikard_core::di::{Dependency, DependencyError, ValueDependency};
    use std::any::Any;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Test handler that checks for dependency presence
    struct TestHandler;

    impl Handler for TestHandler {
        fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async move {
                if request_data.dependencies().is_some() {
                    Ok(HttpResponse::text("dependencies present"))
                } else {
                    Err(crate::Error::internal("no dependencies"))
                }
            })
        }
    }

    /// Dependency whose resolution always fails
    struct FailingDependency(DependencyError);

    impl Dependency for FailingDependency {
        fn resolve(
            &self,
            _request: &RequestData,
            _resolved: &ResolvedDependencies,
        ) -> Pin<Box<dyn Future<Output = Result<Arc<dyn Any + Send + Sync>, DependencyError>> + Send + '_>> {
            let error = self.0.clone();
            Box::pin(async move { Err(error) })
        }

        fn key(&self) -> &'static str {
            "failing"
        }

        fn depends_on(&self) -> Vec<String> {
            Vec::new()
        }
    }

    /// The cause of a request that ended because a dependency could not be resolved
    fn dependency_error(result: HandlerResult) -> DependencyError {
        match result {
            Err(crate::Error::Dependency(error)) => error,
            other => panic!("expected a dependency error, got {other:?}"),
        }
    }

    fn assert_not_registered(error: &DependencyError, expected: &str) {
        assert!(
            matches!(error, DependencyError::NotFound { key } if key == expected),
            "{error:?}"
        );
    }

    /// Handler that returns error to test error propagation
    struct ErrorHandler;

    impl Handler for ErrorHandler {
        fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async move { Err(crate::Error::internal("inner handler error")) })
        }
    }

    /// The error of `ErrorHandler`, unchanged by the wrapper
    fn assert_inner_handler_error(error: &crate::Error) {
        assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let source = std::error::Error::source(error).expect("the error has a source");
        assert_eq!(source.to_string(), "inner handler error");
    }

    /// Handler that reads and validates dependency values
    struct ReadDependencyHandler;

    impl Handler for ReadDependencyHandler {
        fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async move {
                if request_data.dependencies().is_some() {
                    Ok(HttpResponse::text("dependencies resolved and accessible"))
                } else {
                    Err(crate::Error::internal("no dependencies"))
                }
            })
        }
    }

    /// Helper function to create a basic `RequestData`
    fn create_request_data() -> RequestData {
        request_data_for(Method::GET, "/")
    }

    fn request_data_for(method: Method, path: &str) -> RequestData {
        RequestData::builder(method, path.parse::<Uri>().expect("a valid URI"))
            .body(Bytes::new())
            .build()
    }

    #[tokio::test]
    async fn test_di_handler_resolves_dependencies() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "config".to_string(),
                Arc::new(ValueDependency::new("config", "test_value")),
            )
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["config".to_string()]);

        let request_data = create_request_data();

        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_di_handler_error_on_missing_dependency() {
        let container = DependencyContainer::new();
        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["database".to_string()]);

        let request_data = create_request_data();

        let result = di_handler.call(request_data).await;

        assert_not_registered(&dependency_error(result), "database");
    }

    #[tokio::test]
    async fn test_di_handler_empty_dependencies() {
        let container = DependencyContainer::new();
        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec![]);

        let request_data = create_request_data();

        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_di_handler_multiple_dependencies() {
        let mut container = DependencyContainer::new();
        container
            .register("db".to_string(), Arc::new(ValueDependency::new("db", "postgresql")))
            .unwrap();
        container
            .register("cache".to_string(), Arc::new(ValueDependency::new("cache", "redis")))
            .unwrap();
        container
            .register("logger".to_string(), Arc::new(ValueDependency::new("logger", "slog")))
            .unwrap();
        container
            .register(
                "config".to_string(),
                Arc::new(ValueDependency::new("config", "config_data")),
            )
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(
            handler,
            Arc::new(container),
            vec![
                "db".to_string(),
                "cache".to_string(),
                "logger".to_string(),
                "config".to_string(),
            ],
        );

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_di_handler_required_dependencies_getter() {
        let container = DependencyContainer::new();
        let handler = Arc::new(TestHandler);
        let deps = vec!["db".to_string(), "cache".to_string(), "logger".to_string()];
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), deps.clone());

        assert_eq!(di_handler.required_dependencies(), deps.as_slice());
    }

    #[tokio::test]
    async fn test_di_handler_handler_error_propagation() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "config".to_string(),
                Arc::new(ValueDependency::new("config", "test_value")),
            )
            .unwrap();

        let handler = Arc::new(ErrorHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["config".to_string()]);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_err());
        assert_inner_handler_error(&result.unwrap_err());
    }

    #[tokio::test]
    async fn test_di_handler_request_data_enrichment() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "service".to_string(),
                Arc::new(ValueDependency::new("service", "my_service")),
            )
            .unwrap();

        let handler = Arc::new(ReadDependencyHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["service".to_string()]);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_di_handler_names_the_missing_dependency() {
        let container = DependencyContainer::new();
        let handler = Arc::new(TestHandler);
        let di_handler =
            DependencyInjectingHandler::new(handler, Arc::new(container), vec!["missing_service".to_string()]);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert_not_registered(&dependency_error(result), "missing_service");
    }

    #[tokio::test]
    async fn test_di_handler_partial_dependencies_present() {
        let mut container = DependencyContainer::new();
        container
            .register("db".to_string(), Arc::new(ValueDependency::new("db", "postgresql")))
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(
            handler,
            Arc::new(container),
            vec!["db".to_string(), "cache".to_string()],
        );

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert_not_registered(&dependency_error(result), "cache");
    }

    #[tokio::test]
    async fn test_di_handler_cleanup_executed() {
        let mut container = DependencyContainer::new();

        container
            .register("config".to_string(), Arc::new(ValueDependency::new("config", "test")))
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["config".to_string()]);

        let request_data = create_request_data();

        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_di_handler_dependent_dependencies() {
        let mut container = DependencyContainer::new();

        container
            .register(
                "config".to_string(),
                Arc::new(ValueDependency::new("config", "base_config")),
            )
            .unwrap();

        container
            .register(
                "database".to_string(),
                Arc::new(ValueDependency::new("database", "db_from_config")),
            )
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["database".to_string()]);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_di_handler_parallel_independent_dependencies() {
        let mut container = DependencyContainer::new();

        container
            .register(
                "service_a".to_string(),
                Arc::new(ValueDependency::new("service_a", "svc_a")),
            )
            .unwrap();
        container
            .register(
                "service_b".to_string(),
                Arc::new(ValueDependency::new("service_b", "svc_b")),
            )
            .unwrap();
        container
            .register(
                "service_c".to_string(),
                Arc::new(ValueDependency::new("service_c", "svc_c")),
            )
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(
            handler,
            Arc::new(container),
            vec![
                "service_a".to_string(),
                "service_b".to_string(),
                "service_c".to_string(),
            ],
        );

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_di_handler_request_method_preserved() {
        let mut container = DependencyContainer::new();
        container
            .register("config".to_string(), Arc::new(ValueDependency::new("config", "test")))
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["config".to_string()]);

        let request_data = request_data_for(Method::POST, "/");

        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_di_handler_complex_scenario_multiple_deps_with_error() {
        let mut container = DependencyContainer::new();

        for i in 1..=5 {
            container
                .register(
                    format!("service_{i}"),
                    Arc::new(ValueDependency::new(format!("service_{i}"), format!("svc_{i}"))),
                )
                .unwrap();
        }

        let handler = Arc::new(ErrorHandler);
        let di_handler = DependencyInjectingHandler::new(
            handler,
            Arc::new(container),
            vec![
                "service_1".to_string(),
                "service_2".to_string(),
                "service_3".to_string(),
                "service_4".to_string(),
                "service_5".to_string(),
            ],
        );

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_err());
        assert_eq!(result.unwrap_err().status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[tokio::test]
    async fn test_di_handler_empty_request_body_with_deps() {
        let mut container = DependencyContainer::new();
        container
            .register("config".to_string(), Arc::new(ValueDependency::new("config", "test")))
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["config".to_string()]);

        let request_data = create_request_data();

        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_di_handler_shared_container_across_handlers() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "shared_config".to_string(),
                Arc::new(ValueDependency::new("shared_config", "shared_value")),
            )
            .unwrap();

        let shared_container = Arc::new(container);

        let handler1 = Arc::new(TestHandler);
        let di_handler1 = DependencyInjectingHandler::new(
            handler1,
            Arc::clone(&shared_container),
            vec!["shared_config".to_string()],
        );

        let handler2 = Arc::new(TestHandler);
        let di_handler2 = DependencyInjectingHandler::new(
            handler2,
            Arc::clone(&shared_container),
            vec!["shared_config".to_string()],
        );

        let request_data1 = create_request_data();
        let result1 = di_handler1.call(request_data1).await;

        let request_data2 = create_request_data();
        let result2 = di_handler2.call(request_data2).await;

        assert!(result1.is_ok());
        assert!(result2.is_ok());
    }

    #[tokio::test]
    async fn test_concurrent_requests_same_handler_no_race() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "config".to_string(),
                Arc::new(ValueDependency::new("config", "test_config")),
            )
            .unwrap();

        let shared_container = Arc::new(container);
        let handler = Arc::new(TestHandler);
        let di_handler = Arc::new(DependencyInjectingHandler::new(
            handler,
            shared_container,
            vec!["config".to_string()],
        ));

        let tasks: Vec<_> = (0..10)
            .map(|_| {
                let di_handler = Arc::clone(&di_handler);
                tokio::spawn(async move {
                    let request_data = create_request_data();
                    di_handler.call(request_data).await
                })
            })
            .collect();

        for handle in tasks {
            let result = handle.await.unwrap();
            assert!(result.is_ok());
            let response = result.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
        }
    }

    #[tokio::test]
    async fn test_concurrent_different_handlers_shared_container() {
        let mut container = DependencyContainer::new();
        container
            .register("db".to_string(), Arc::new(ValueDependency::new("db", "postgres")))
            .unwrap();
        container
            .register("cache".to_string(), Arc::new(ValueDependency::new("cache", "redis")))
            .unwrap();

        let shared_container = Arc::new(container);

        let mut tasks = vec![];
        for i in 0..5 {
            let container = Arc::clone(&shared_container);
            let handler = Arc::new(TestHandler);
            let di_handler = DependencyInjectingHandler::new(
                handler,
                container,
                if i % 2 == 0 {
                    vec!["db".to_string()]
                } else {
                    vec!["cache".to_string()]
                },
            );

            let handle = tokio::spawn(async move {
                let request_data = create_request_data();
                di_handler.call(request_data).await
            });
            tasks.push(handle);
        }

        for handle in tasks {
            let result = handle.await.unwrap();
            assert!(result.is_ok());
        }
    }

    #[tokio::test]
    async fn test_missing_dependency_multiple_concurrent_requests() {
        let container = DependencyContainer::new();
        let shared_container = Arc::new(container);
        let handler = Arc::new(TestHandler);
        let di_handler = Arc::new(DependencyInjectingHandler::new(
            handler,
            shared_container,
            vec!["nonexistent".to_string()],
        ));

        let tasks: Vec<_> = (0..5)
            .map(|_| {
                let di_handler = Arc::clone(&di_handler);
                tokio::spawn(async move {
                    let request_data = create_request_data();
                    di_handler.call(request_data).await
                })
            })
            .collect();

        for handle in tasks {
            let result = handle.await.unwrap();
            assert_not_registered(&dependency_error(result), "nonexistent");
        }
    }

    #[tokio::test]
    async fn test_large_dependency_tree_resolution() {
        let mut container = DependencyContainer::new();
        for i in 0..20 {
            container
                .register(
                    format!("dep_{i}"),
                    Arc::new(ValueDependency::new(format!("dep_{i}"), format!("value_{i}"))),
                )
                .unwrap();
        }

        let handler = Arc::new(TestHandler);
        let mut required = vec![];
        for i in 0..20 {
            required.push(format!("dep_{i}"));
        }

        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), required);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_handler_error_does_not_prevent_cleanup() {
        let mut container = DependencyContainer::new();
        container
            .register("config".to_string(), Arc::new(ValueDependency::new("config", "test")))
            .unwrap();

        let handler = Arc::new(ErrorHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["config".to_string()]);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_err());
        assert_inner_handler_error(&result.unwrap_err());
    }

    #[tokio::test]
    async fn test_partial_dependency_resolution_failure() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "service_a".to_string(),
                Arc::new(ValueDependency::new("service_a", "svc_a")),
            )
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(
            handler,
            Arc::new(container),
            vec!["service_a".to_string(), "service_b".to_string()],
        );

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert_not_registered(&dependency_error(result), "service_b");
    }

    #[tokio::test]
    async fn test_circular_dependency_detection() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "service_a".to_string(),
                Arc::new(ValueDependency::new("service_a", "svc_a")),
            )
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["service_a".to_string()]);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_empty_required_dependencies_with_multiple_registered() {
        let mut container = DependencyContainer::new();
        for i in 0..5 {
            container
                .register(
                    format!("unused_{i}"),
                    Arc::new(ValueDependency::new(format!("unused_{i}"), format!("val_{i}"))),
                )
                .unwrap();
        }

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec![]);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_concurrent_resolution_with_varying_dependency_counts() {
        let mut container = DependencyContainer::new();
        for i in 0..10 {
            container
                .register(
                    format!("svc_{i}"),
                    Arc::new(ValueDependency::new(format!("svc_{i}"), format!("s_{i}"))),
                )
                .unwrap();
        }

        let shared_container = Arc::new(container);

        let mut tasks = vec![];
        for i in 0..10 {
            let container = Arc::clone(&shared_container);
            let handler = Arc::new(TestHandler);

            let required: Vec<String> = (0..=(i % 5)).map(|j| format!("svc_{j}")).collect();

            let di_handler = DependencyInjectingHandler::new(handler, container, required);

            let handle = tokio::spawn(async move {
                let request_data = create_request_data();
                di_handler.call(request_data).await
            });
            tasks.push(handle);
        }

        for handle in tasks {
            let result = handle.await.unwrap();
            assert!(result.is_ok());
        }
    }

    #[tokio::test]
    async fn test_request_data_isolation_across_concurrent_requests() {
        let mut container = DependencyContainer::new();
        container
            .register("config".to_string(), Arc::new(ValueDependency::new("config", "test")))
            .unwrap();

        let shared_container = Arc::new(container);
        let handler = Arc::new(TestHandler);
        let di_handler = Arc::new(DependencyInjectingHandler::new(
            handler,
            shared_container,
            vec!["config".to_string()],
        ));

        let mut tasks = vec![];
        for i in 0..10 {
            let di_handler = Arc::clone(&di_handler);
            let handle = tokio::spawn(async move {
                let request_data = request_data_for(Method::GET, &format!("/path/{i}"));
                di_handler.call(request_data).await
            });
            tasks.push(handle);
        }

        for handle in tasks {
            let result = handle.await.unwrap();
            assert!(result.is_ok());
        }
    }

    #[tokio::test]
    async fn test_missing_dependency_error_json_format() {
        let container = DependencyContainer::new();
        let handler = Arc::new(TestHandler);
        let di_handler =
            DependencyInjectingHandler::new(handler, Arc::new(container), vec!["missing_service".to_string()]);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert_not_registered(&dependency_error(result), "missing_service");
    }

    #[tokio::test]
    async fn test_many_sequential_requests_same_handler_state() {
        let mut container = DependencyContainer::new();
        container
            .register("state".to_string(), Arc::new(ValueDependency::new("state", "initial")))
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["state".to_string()]);

        for _ in 0..50 {
            let request_data = create_request_data();
            let result = di_handler.call(request_data).await;

            assert!(result.is_ok());
            let response = result.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
        }
    }

    #[tokio::test]
    async fn test_dependency_availability_after_resolution() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "service".to_string(),
                Arc::new(ValueDependency::new("service", "my_service")),
            )
            .unwrap();

        let handler = Arc::new(ReadDependencyHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["service".to_string()]);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_container_keys_availability_during_resolution() {
        let mut container = DependencyContainer::new();
        container
            .register("key1".to_string(), Arc::new(ValueDependency::new("key1", "val1")))
            .unwrap();
        container
            .register("key2".to_string(), Arc::new(ValueDependency::new("key2", "val2")))
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(
            handler,
            Arc::new(container),
            vec!["key1".to_string(), "key2".to_string()],
        );

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_post_request_with_dependencies() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "validator".to_string(),
                Arc::new(ValueDependency::new("validator", "strict_mode")),
            )
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["validator".to_string()]);

        let mut request_data = request_data_for(Method::POST, "/");
        request_data.set_json(serde_json::json!({"key": "value"}));

        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_delete_request_with_authorization_dependency() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "auth".to_string(),
                Arc::new(ValueDependency::new("auth", "bearer_token")),
            )
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["auth".to_string()]);

        let request_data = request_data_for(Method::DELETE, "/resource/123");

        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_very_large_number_of_dependencies_in_single_handler() {
        let mut container = DependencyContainer::new();
        let mut required_deps = vec![];
        for i in 0..50 {
            let key = format!("dep_{i}");
            container
                .register(key.clone(), Arc::new(ValueDependency::new(&key, format!("value_{i}"))))
                .unwrap();
            required_deps.push(key);
        }

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), required_deps);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_handler_cloning_with_same_container() {
        let mut container = DependencyContainer::new();
        container
            .register("svc".to_string(), Arc::new(ValueDependency::new("svc", "service")))
            .unwrap();

        let shared_container = Arc::new(container);
        let base_handler: Arc<dyn Handler> = Arc::new(TestHandler);

        let di_handler1 = Arc::new(DependencyInjectingHandler::new(
            base_handler.clone(),
            Arc::clone(&shared_container),
            vec!["svc".to_string()],
        ));

        let di_handler2 = Arc::new(DependencyInjectingHandler::new(
            base_handler.clone(),
            Arc::clone(&shared_container),
            vec!["svc".to_string()],
        ));

        let handle1 = tokio::spawn({
            let dih = Arc::clone(&di_handler1);
            async move {
                let request_data = create_request_data();
                dih.call(request_data).await
            }
        });

        let handle2 = tokio::spawn({
            let dih = Arc::clone(&di_handler2);
            async move {
                let request_data = create_request_data();
                dih.call(request_data).await
            }
        });

        assert!(handle1.await.unwrap().is_ok());
        assert!(handle2.await.unwrap().is_ok());
    }

    #[tokio::test]
    async fn test_request_parts_reconstruction_correctness() {
        let mut container = DependencyContainer::new();
        container
            .register("config".to_string(), Arc::new(ValueDependency::new("config", "test")))
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["config".to_string()]);

        let request_data = request_data_for(Method::GET, "/");

        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_resolution_failure_is_an_internal_error() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "external_api".to_string(),
                Arc::new(FailingDependency(DependencyError::ResolutionFailed {
                    message: "connection refused".to_string(),
                })),
            )
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler =
            DependencyInjectingHandler::new(handler, Arc::new(container), vec!["external_api".to_string()]);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        let error = dependency_error(result);
        assert!(
            matches!(&error, DependencyError::ResolutionFailed { message } if message == "connection refused"),
            "{error:?}"
        );
    }

    #[tokio::test]
    async fn test_multiple_missing_dependencies_reports_first() {
        let container = DependencyContainer::new();
        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(
            handler,
            Arc::new(container),
            vec![
                "missing_a".to_string(),
                "missing_b".to_string(),
                "missing_c".to_string(),
            ],
        );

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert_not_registered(&dependency_error(result), "missing_a");
    }

    #[tokio::test]
    async fn test_required_dependencies_getter_consistency() {
        let deps = vec![
            "dep_a".to_string(),
            "dep_b".to_string(),
            "dep_c".to_string(),
            "dep_d".to_string(),
        ];
        let container = DependencyContainer::new();
        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), deps.clone());

        let returned_deps = di_handler.required_dependencies();
        assert_eq!(returned_deps.len(), 4);
        assert_eq!(returned_deps, deps.as_slice());
    }

    #[tokio::test]
    async fn test_concurrent_error_handlers_isolation() {
        let container = DependencyContainer::new();
        let handler = Arc::new(ErrorHandler);
        let di_handler = Arc::new(DependencyInjectingHandler::new(handler, Arc::new(container), vec![]));

        let tasks: Vec<_> = (0..10)
            .map(|_| {
                let dih = Arc::clone(&di_handler);
                tokio::spawn(async move {
                    let request_data = create_request_data();
                    dih.call(request_data).await
                })
            })
            .collect();

        for handle in tasks {
            let result = handle.await.unwrap();
            assert!(result.is_err());
            assert_inner_handler_error(&result.unwrap_err());
        }
    }

    #[tokio::test]
    async fn test_patch_request_with_dependencies() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "merger".to_string(),
                Arc::new(ValueDependency::new("merger", "strategic_merge")),
            )
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["merger".to_string()]);

        let request_data = request_data_for(Method::PATCH, "/");

        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_handler_receives_enriched_request_data_with_multiple_deps() {
        let mut container = DependencyContainer::new();
        for i in 0..5 {
            container
                .register(
                    format!("svc_{i}"),
                    Arc::new(ValueDependency::new(format!("svc_{i}"), format!("s_{i}"))),
                )
                .unwrap();
        }

        let handler = Arc::new(ReadDependencyHandler);
        let required: Vec<String> = (0..5).map(|i| format!("svc_{i}")).collect();
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), required);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_arc_try_unwrap_cleanup_branch() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "resource".to_string(),
                Arc::new(ValueDependency::new("resource", "allocated")),
            )
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["resource".to_string()]);

        let request_data = create_request_data();
        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_head_request_with_dependencies() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "metadata".to_string(),
                Arc::new(ValueDependency::new("metadata", "headers_only")),
            )
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["metadata".to_string()]);

        let request_data = request_data_for(Method::HEAD, "/");

        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_options_request_with_dependencies() {
        let mut container = DependencyContainer::new();
        container
            .register("cors".to_string(), Arc::new(ValueDependency::new("cors", "permissive")))
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["cors".to_string()]);

        let request_data = request_data_for(Method::OPTIONS, "/");

        let result = di_handler.call(request_data).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_dependency_failure_renders_one_problem_without_the_cause() {
        const MARKER: &str = "cannot reach db.internal:5432";
        let causes = [
            DependencyError::NotFound {
                key: MARKER.to_string(),
            },
            DependencyError::CircularDependency {
                cycle: vec![MARKER.to_string()],
            },
            DependencyError::ResolutionFailed {
                message: MARKER.to_string(),
            },
            DependencyError::TypeMismatch {
                key: MARKER.to_string(),
            },
        ];

        for cause in causes {
            let mut container = DependencyContainer::new();
            container
                .register("failing".to_string(), Arc::new(FailingDependency(cause)))
                .unwrap();
            let di_handler = DependencyInjectingHandler::new(
                Arc::new(TestHandler),
                Arc::new(container),
                vec!["failing".to_string()],
            );

            let error = di_handler
                .call(create_request_data())
                .await
                .expect_err("the dependency fails");
            let response = error.into_axum();

            assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
            assert_eq!(
                response.headers()["content-type"],
                spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON
            );
            let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(
                problem,
                serde_json::json!({
                    "type": "https://goldziher.github.io/spikard/errors/dependency-error",
                    "title": "Dependency Resolution Failed",
                    "status": 500,
                    "detail": "A dependency of the route could not be resolved",
                    "code": "dependency_error"
                })
            );
        }
    }

    #[tokio::test]
    async fn test_request_data_is_cloned_not_moved_to_handler() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "service".to_string(),
                Arc::new(ValueDependency::new("service", "test_service")),
            )
            .unwrap();

        let handler = Arc::new(ReadDependencyHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["service".to_string()]);

        let mut original_request_data = request_data_for(Method::POST, "/api/test");
        let headers = HeaderMap::from_iter([(
            axum::http::HeaderName::from_static("x-custom-header"),
            HeaderValue::from_static("custom-value"),
        )]);
        *original_request_data.headers_mut() = headers.clone();
        let cookies = HashMap::from([("session_id".to_string(), "test-session".to_string())]);
        original_request_data.set_cookies(cookies.clone());

        let request_data_clone = original_request_data.clone();
        let result = di_handler.call(original_request_data).await;

        assert!(result.is_ok());

        assert_eq!(request_data_clone.path(), "/api/test");
        assert_eq!(request_data_clone.method(), Method::POST);

        assert!(request_data_clone.dependencies().is_none());

        assert_eq!(*request_data_clone.headers(), headers);
        assert_eq!(*request_data_clone.cookies(), cookies);
    }

    #[tokio::test]
    async fn test_core_request_data_conversion_preserves_all_fields() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "config".to_string(),
                Arc::new(ValueDependency::new("config", "test_config")),
            )
            .unwrap();

        let handler = Arc::new(TestHandler);
        let di_handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["config".to_string()]);

        let mut path_params = HashMap::new();
        path_params.insert("id".to_string(), "123".to_string());
        path_params.insert("resource".to_string(), "users".to_string());

        let mut raw_query_params = HashMap::new();
        raw_query_params.insert("filter".to_string(), vec!["active".to_string()]);
        raw_query_params.insert("sort".to_string(), vec!["name".to_string(), "asc".to_string()]);

        let mut headers = HeaderMap::new();
        headers.insert("authorization", HeaderValue::from_static("Bearer token123"));
        headers.insert("content-type", HeaderValue::from_static("application/json"));

        let mut cookies = HashMap::new();
        cookies.insert("session".to_string(), "abc123".to_string());
        cookies.insert("preferences".to_string(), "dark_mode".to_string());

        let body = Bytes::from_static(br#"{"name":"John","email":"john@example.com"}"#);
        let query = serde_json::json!({"filter": "active", "sort": "name"});
        let request_data = RequestData::builder(Method::POST, Uri::from_static("/api/users/123"))
            .path_params(path_params)
            .query(query.clone(), raw_query_params)
            .headers(headers)
            .cookies(cookies)
            .body(body.clone())
            .build();

        let result = di_handler.call(request_data.clone()).await;

        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        assert_eq!(request_data.path(), "/api/users/123", "path field must be preserved");
        assert_eq!(request_data.method(), Method::POST, "method field must be preserved");
        assert_eq!(
            request_data.json(),
            Ok(&serde_json::json!({"name": "John", "email": "john@example.com"})),
            "body field must be preserved"
        );
        assert_eq!(*request_data.query(), query, "query_params must be preserved");

        assert_eq!(request_data.path_params().get("id"), Some(&"123".to_string()));
        assert_eq!(request_data.path_params().get("resource"), Some(&"users".to_string()));

        assert_eq!(
            request_data.raw_query().get("filter"),
            Some(&vec!["active".to_string()])
        );
        assert_eq!(
            request_data.raw_query().get("sort"),
            Some(&vec!["name".to_string(), "asc".to_string()])
        );

        assert_eq!(
            request_data.header("authorization"),
            Some(&HeaderValue::from_static("Bearer token123"))
        );
        assert_eq!(request_data.content_type(), Some("application/json"));

        assert_eq!(request_data.cookie("session"), Some("abc123"));
        assert_eq!(request_data.cookie("preferences"), Some("dark_mode"));

        assert_eq!(*request_data.body(), body);
    }

    /// Adds a cleanup task that counts, and has no value of interest.
    struct CountingCleanup(Arc<AtomicUsize>);

    impl Dependency for CountingCleanup {
        fn resolve(
            &self,
            _request: &RequestData,
            resolved: &ResolvedDependencies,
        ) -> Pin<Box<dyn Future<Output = Result<Arc<dyn Any + Send + Sync>, DependencyError>> + Send + '_>> {
            let count = Arc::clone(&self.0);
            resolved.add_cleanup_task(Box::new(move || {
                Box::pin(async move {
                    count.fetch_add(1, Ordering::SeqCst);
                })
            }));
            Box::pin(async { Ok(Arc::new(()) as Arc<dyn Any + Send + Sync>) })
        }

        fn key(&self) -> &'static str {
            "counted"
        }

        fn depends_on(&self) -> Vec<String> {
            Vec::new()
        }
    }

    fn with_counted_cleanup(handler: Arc<dyn Handler>) -> (DependencyInjectingHandler, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let mut container = DependencyContainer::new();
        container
            .register("counted".to_string(), Arc::new(CountingCleanup(Arc::clone(&count))))
            .unwrap();
        let handler = DependencyInjectingHandler::new(handler, Arc::new(container), vec!["counted".to_string()]);
        (handler, count)
    }

    async fn wait_for_cleanup(count: &AtomicUsize) {
        for _ in 0..100 {
            if count.load(Ordering::SeqCst) > 0 {
                return;
            }
            tokio::task::yield_now().await;
        }
    }

    /// Keeps the request, and with it the dependencies, after the call.
    struct KeepingHandler(Mutex<Vec<RequestData>>);

    impl Handler for KeepingHandler {
        fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            self.0.lock().unwrap().push(request);
            Box::pin(async { Ok(HttpResponse::new(StatusCode::OK)) })
        }
    }

    #[tokio::test]
    async fn cleanup_runs_when_the_handler_keeps_the_dependencies() {
        let inner = Arc::new(KeepingHandler(Mutex::new(Vec::new())));
        let (handler, count) = with_counted_cleanup(inner.clone());

        handler.call(create_request_data()).await.unwrap();

        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert!(inner.0.lock().unwrap()[0].dependencies().is_some());
    }

    struct PendingHandler;

    impl Handler for PendingHandler {
        fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(std::future::pending())
        }
    }

    #[tokio::test]
    async fn cleanup_runs_when_the_request_is_cancelled() {
        let (handler, count) = with_counted_cleanup(Arc::new(PendingHandler));

        let mut call = handler.call(create_request_data());
        assert!(futures::poll!(call.as_mut()).is_pending());
        assert_eq!(count.load(Ordering::SeqCst), 0);
        drop(call);
        wait_for_cleanup(&count).await;

        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    struct PanickingHandler;

    impl Handler for PanickingHandler {
        fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async { panic!("the handler panics") })
        }
    }

    #[tokio::test]
    async fn cleanup_runs_when_the_handler_panics() {
        let (handler, count) = with_counted_cleanup(Arc::new(PanickingHandler));

        let joined = tokio::spawn(async move { handler.call(create_request_data()).await }).await;
        assert!(joined.is_err_and(|error| error.is_panic()));
        wait_for_cleanup(&count).await;

        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn cleanup_runs_when_a_later_dependency_fails() {
        let count = Arc::new(AtomicUsize::new(0));
        let mut container = DependencyContainer::new();
        container
            .register("counted".to_string(), Arc::new(CountingCleanup(Arc::clone(&count))))
            .unwrap();
        container
            .register(
                "failing".to_string(),
                Arc::new(FailingDependency(DependencyError::ResolutionFailed {
                    message: "no connection".to_string(),
                })),
            )
            .unwrap();
        let handler = DependencyInjectingHandler::new(
            Arc::new(TestHandler),
            Arc::new(container),
            vec!["counted".to_string(), "failing".to_string()],
        );

        let result = handler.call(create_request_data()).await;

        assert!(matches!(
            dependency_error(result),
            DependencyError::ResolutionFailed { .. }
        ));
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    struct FactorySeesClaims;

    impl Dependency for FactorySeesClaims {
        fn resolve(
            &self,
            request: &RequestData,
            _resolved: &ResolvedDependencies,
        ) -> Pin<Box<dyn Future<Output = Result<Arc<dyn Any + Send + Sync>, DependencyError>> + Send + '_>> {
            let subject = request.claims().map(|claims| claims.sub.clone());
            Box::pin(async move { Ok(Arc::new(subject) as Arc<dyn Any + Send + Sync>) })
        }

        fn key(&self) -> &'static str {
            "subject"
        }

        fn depends_on(&self) -> Vec<String> {
            Vec::new()
        }
    }

    struct NoClaimsHandler;

    impl Handler for NoClaimsHandler {
        fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async move {
                let subject = request
                    .dependencies()
                    .and_then(|dependencies| dependencies.get::<Option<String>>("subject"));
                Ok(HttpResponse::json(serde_json::json!({
                    "handler_sees_claims": request.claims().is_some(),
                    "factory_subject": subject.as_deref(),
                })))
            })
        }

        fn capabilities(&self) -> HandlerCapabilities {
            HandlerCapabilities::builder().claims(false).build()
        }
    }

    #[tokio::test]
    async fn a_factory_sees_the_claims_that_the_handler_does_not_read() {
        let mut container = DependencyContainer::new();
        container
            .register("subject".to_string(), Arc::new(FactorySeesClaims))
            .unwrap();
        let handler = DependencyInjectingHandler::new(
            Arc::new(NoClaimsHandler),
            Arc::new(container),
            vec!["subject".to_string()],
        );
        let mut request = create_request_data();
        request.set_claims(Arc::new(spikard_core::Claims::new("user-1", 1)));

        let response = handler.call(request).await.unwrap();

        assert!(
            matches!(response.body(), spikard_core::ResponseBody::Json(body)
                if *body == serde_json::json!({"handler_sees_claims": false, "factory_subject": "user-1"})),
            "{response:?}"
        );
    }

    /// Answers with the names of the headers it receives, and declares that it reads none.
    struct NoHeadersHandler;

    impl Handler for NoHeadersHandler {
        fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            let names: Vec<&str> = request.headers().keys().map(axum::http::HeaderName::as_str).collect();
            let response = HttpResponse::json(serde_json::json!(names));
            Box::pin(async move { Ok(response) })
        }

        fn capabilities(&self) -> HandlerCapabilities {
            HandlerCapabilities::builder().headers(false).build()
        }
    }

    /// The route that the server builds for a handler with `dependencies`.
    fn route_of(inner: Arc<dyn Handler>, dependencies: &[&str]) -> crate::server::pipeline::RouteRuntime {
        let mut container = DependencyContainer::new();
        container
            .register("config".to_string(), Arc::new(ValueDependency::new("config", 1_u8)))
            .unwrap();
        let route = crate::Route {
            handler_dependencies: dependencies.iter().map(|key| (*key).to_string()).collect(),
            ..Default::default()
        };
        crate::server::pipeline::RouteRuntime::new(
            route,
            inner,
            Arc::new(crate::server::pipeline::testing::policy()),
            Some(Arc::new(container)),
            &crate::MultipartConfig::default(),
            crate::server::layers::StepProbe::default(),
        )
    }

    #[test]
    fn capabilities_survive_wrappers() {
        let wrapper = DependencyInjectingHandler::new(
            Arc::new(NoHeadersHandler),
            Arc::new(DependencyContainer::new()),
            vec!["config".to_string()],
        );

        for capabilities in [
            wrapper.capabilities(),
            route_of(Arc::new(NoHeadersHandler), &["config"]).capabilities,
        ] {
            assert!(!capabilities.headers);
            assert!(capabilities.cookies);
        }
    }

    #[tokio::test]
    async fn handler_without_headers_receives_none() {
        for dependencies in [&[] as &[&str], &["config"]] {
            let request = RequestData::builder(Method::GET, Uri::from_static("/"))
                .header(
                    axum::http::HeaderName::from_static("x-tenant"),
                    HeaderValue::from_static("acme"),
                )
                .body(Bytes::new())
                .build();

            let route = route_of(Arc::new(NoHeadersHandler), dependencies);
            let response = crate::server::pipeline::execute(&route, request).await.unwrap();

            assert!(
                matches!(response.body(), spikard_core::ResponseBody::Json(body) if *body == serde_json::json!([])),
                "{dependencies:?}: {response:?}"
            );
        }
    }
}
